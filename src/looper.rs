//! Loop station: loops made of recorded tracks, saved as JSON and exported as WAV.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::seq::{Ev, Kind, PPQ, Pattern};
use crate::state::SoundRef;
use crate::synth::Synth;

pub const BEATS_PER_BAR: u32 = 4;
/// Channels for loop tracks (0 = live sound, 1/2 = jam, 9 = drums/metronome).
pub const TRACK_CHANNELS: [u8; 12] = [3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15];
pub const MAX_TRACKS: usize = TRACK_CHANNELS.len();
pub const BAR_CHOICES: [u32; 4] = [1, 2, 4, 8];
/// Quantization grid in steps per beat (0 = off).
pub const QUANTIZE_CHOICES: [u32; 3] = [0, 2, 4];
const CC_SUSTAIN: u8 = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub name: String,
    pub sound: SoundRef,
    #[serde(default)]
    pub muted: bool,
    /// Channel volume 0-100.
    #[serde(default = "default_volume")]
    pub volume: f32,
    /// Events with `ch` = 0; the playing channel is assigned when the loop is played.
    pub events: Vec<Ev>,
}

fn default_volume() -> f32 {
    DEFAULT_VOLUME
}

pub const DEFAULT_VOLUME: f32 = 80.0;
pub const CC_VOLUME: u8 = 7;

/// MIDI channel volume (CC 7) for a volume of 0-100.
pub fn volume_cc(volume: f32) -> u8 {
    (volume.clamp(0.0, 100.0) * 1.27).round() as u8
}

/// Note bars of a track for a small preview: (start, length, height) all in 0..1,
/// height 0 = highest note of the track. At most `max` notes.
pub fn note_bars(track: &Track, len: u32, max: usize) -> Vec<(f32, f32, f32)> {
    let mut notes: Vec<(u32, u32, u8)> = Vec::new();
    let mut open: Vec<(u8, u32)> = Vec::new();
    for e in &track.events {
        match e.kind {
            Kind::On => open.push((e.key, e.tick)),
            Kind::Off => {
                if let Some(i) = open.iter().position(|o| o.0 == e.key) {
                    let (key, on) = open.swap_remove(i);
                    notes.push((on, e.tick.max(on + 1), key));
                }
            }
            Kind::Cc => {}
        }
    }
    notes.extend(open.into_iter().map(|(key, on)| (on, len, key)));
    notes.sort_by_key(|n| n.0);
    notes.truncate(max);
    let (lo, hi) = notes.iter().fold((u8::MAX, 0u8), |(lo, hi), n| (lo.min(n.2), hi.max(n.2)));
    let span = hi.saturating_sub(lo).max(1) as f32;
    let lenf = len.max(1) as f32;
    notes
        .iter()
        .map(|&(on, off, key)| {
            let y = if hi == lo { 0.5 } else { (hi - key) as f32 / span };
            (on as f32 / lenf, ((off - on) as f32 / lenf).max(0.012), y)
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Loop {
    pub name: String,
    pub bpm: u32,
    pub bars: u32,
    pub quantize: u32,
    pub tracks: Vec<Track>,
}

impl Default for Loop {
    fn default() -> Self {
        Loop { name: String::new(), bpm: 100, bars: 2, quantize: 4, tracks: Vec::new() }
    }
}

impl Loop {
    pub fn len_ticks(&self) -> u32 {
        self.bars.max(1) * BEATS_PER_BAR * PPQ
    }

    /// All tracks on their channels as one pattern.
    pub fn pattern(&self) -> Pattern {
        let events = self
            .tracks
            .iter()
            .zip(TRACK_CHANNELS)
            .flat_map(|(t, ch)| t.events.iter().map(move |e| Ev { ch, ..*e }))
            .collect();
        Pattern::new(self.len_ticks(), events)
    }

    /// Channel and CC 7 value of every track.
    pub fn channel_volumes(&self) -> Vec<(u8, u8)> {
        self.tracks.iter().zip(TRACK_CHANNELS).map(|(t, ch)| (ch, volume_cc(t.volume))).collect()
    }

    /// Bit mask of the channels of muted tracks.
    pub fn muted_mask(&self) -> u16 {
        self.tracks
            .iter()
            .zip(TRACK_CHANNELS)
            .filter(|(t, _)| t.muted)
            .fold(0, |m, (_, ch)| m | 1 << ch)
    }
}

/// A note or pedal event captured while recording.
#[derive(Debug, Clone, Copy)]
pub enum TapKind {
    On(u8, u8),
    Off(u8),
    Sustain(bool),
}

#[derive(Debug, Clone, Copy)]
pub struct TapEvent {
    pub at: Instant,
    pub kind: TapKind,
}

/// Turns events captured in [start, start + len) (absolute ticks) into track events.
/// Notes started a little early are moved to the beginning; held notes end with the loop.
pub fn take_recording(events: &[(f64, TapKind)], start: f64, len: u32, quantize: u32) -> Vec<Ev> {
    let early = PPQ as f64 / 8.0;
    let lenf = len as f64;
    let grid = if quantize > 0 { PPQ / quantize } else { 0 };
    let snap = |t: u32| -> u32 {
        if grid == 0 {
            t
        } else {
            (((t + grid / 2) / grid) * grid) % len
        }
    };
    let mut held: Vec<(u8, u32, u8)> = Vec::new();
    let mut out = Vec::new();
    let mut sustain = false;
    for &(abs, kind) in events {
        let local = abs - start;
        if local < -early || local >= lenf {
            continue;
        }
        let tick = local.max(0.0) as u32;
        match kind {
            TapKind::On(key, vel) => {
                if !held.iter().any(|h| h.0 == key) {
                    held.push((key, tick, vel));
                }
            }
            TapKind::Off(key) => {
                if let Some(i) = held.iter().position(|h| h.0 == key) {
                    let (key, on, vel) = held.swap_remove(i);
                    push_note(&mut out, key, on, tick, vel, len, &snap);
                }
            }
            TapKind::Sustain(on) => {
                if local >= 0.0 && on != sustain {
                    sustain = on;
                    out.push(Ev { tick, ch: 0, kind: Kind::Cc, key: CC_SUSTAIN, val: if on { 127 } else { 0 } });
                }
            }
        }
    }
    for (key, on, vel) in held {
        push_note(&mut out, key, on, len - 1, vel, len, &snap);
    }
    if sustain {
        out.push(Ev { tick: len - 1, ch: 0, kind: Kind::Cc, key: CC_SUSTAIN, val: 0 });
    }
    out.sort_by_key(|e| (e.tick, e.kind != Kind::Off));
    out
}

fn push_note(out: &mut Vec<Ev>, key: u8, on: u32, off: u32, vel: u8, len: u32, snap: &dyn Fn(u32) -> u32) {
    let dur = off.saturating_sub(on).max(PPQ / 16);
    let on = snap(on);
    let off = (on + dur).min(len - 1).max(on + 1).min(len - 1);
    if off <= on {
        return;
    }
    out.push(Ev::on(on, 0, key, vel));
    out.push(Ev::off(off, 0, key));
}

pub fn has_notes(events: &[Ev]) -> bool {
    events.iter().any(|e| e.kind == Kind::On)
}

// ---------------------------------------------------------------- files

pub fn loops_dir(root: &Path) -> PathBuf {
    root.join("loops")
}

/// File name that is safe on all file systems.
pub fn file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '-' })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "loop".into() } else { s }
}

/// File of a loop with this name.
pub fn loop_path(root: &Path, name: &str) -> PathBuf {
    loops_dir(root).join(format!("{}.json", file_stem(name)))
}

pub fn save(root: &Path, lp: &Loop) -> Result<PathBuf> {
    let dir = loops_dir(root);
    fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let path = loop_path(root, &lp.name);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(lp)?)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn load(path: &Path) -> Result<Loop> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

/// Saved loops, newest first.
/// A saved loop file.
#[derive(Debug, Clone)]
pub struct SavedLoop {
    pub path: PathBuf,
    pub lp: Loop,
    pub modified: std::time::SystemTime,
}

/// Saved loops, newest first.
pub fn list(root: &Path) -> Vec<SavedLoop> {
    let mut v: Vec<(std::time::SystemTime, PathBuf, Loop)> = fs::read_dir(loops_dir(root))
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| {
                    let modified = fs::metadata(&p).and_then(|m| m.modified()).ok()?;
                    let lp = load(&p).map_err(|e| eprintln!("skipping {}: {e:#}", p.display())).ok()?;
                    Some((modified, p, lp))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(modified, path, lp)| SavedLoop { path, lp, modified }).collect()
}

// ---------------------------------------------------------------- WAV export

pub struct RenderTrack {
    pub soundfont: PathBuf,
    pub bank: u16,
    pub program: u16,
}

pub struct RenderMix {
    pub volume: f32,
    pub reverb: f32,
    pub chorus: f32,
}

/// Renders the loop offline and writes a 16-bit stereo WAV file.
///
/// Two passes are rendered and only the second one is written: it already contains the
/// release and reverb tails of the first pass, so the file loops seamlessly.
pub fn export_wav(lp: &Loop, tracks: &[RenderTrack], mix: &RenderMix, out: &Path) -> Result<()> {
    const RATE: u32 = 48000;
    let synth = Synth::offline(RATE as f64)?;
    for ((t, rt), ch) in lp.tracks.iter().zip(tracks).zip(TRACK_CHANNELS) {
        if !t.muted {
            synth.select_on(ch, &rt.soundfont, rt.bank, rt.program)?;
        }
    }
    synth.set_mix(mix.volume, mix.reverb, mix.chorus);
    for (ch, v) in lp.channel_volumes() {
        synth.cc_ch(ch, CC_VOLUME, v);
    }

    let pattern = Pattern::new(
        lp.len_ticks(),
        lp.pattern().events.into_iter().filter(|e| lp.muted_mask() & (1 << e.ch) == 0).collect(),
    );
    let samples_per_tick = RATE as f64 * 60.0 / (lp.bpm.max(1) as f64 * PPQ as f64);
    let pass_frames = (pattern.len as f64 * samples_per_tick).round() as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity(pass_frames * 4);
    let mut rendered = 0usize;
    for pass in 0..2u32 {
        for e in &pattern.events {
            let at = ((pass * pattern.len + e.tick) as f64 * samples_per_tick).round() as usize;
            if at > rendered {
                synth.render(at - rendered, &mut pcm);
                rendered = at;
            }
            match e.kind {
                Kind::On => synth.note_on_ch(e.ch, e.key, e.val),
                Kind::Off => synth.note_off_ch(e.ch, e.key),
                Kind::Cc => synth.cc_ch(e.ch, e.key, e.val),
            }
        }
    }
    let total = pass_frames * 2;
    if total > rendered {
        synth.render(total - rendered, &mut pcm);
    }
    write_wav(out, RATE, &pcm[pass_frames * 2..total * 2])
}

pub(crate) fn write_wav(path: &Path, rate: u32, samples: &[i16]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let data_len = (samples.len() * 2) as u32;
    let mut f = std::io::BufWriter::new(fs::File::create(path).with_context(|| format!("create {}", path.display()))?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&2u16.to_le_bytes())?; // stereo
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_wraps_and_quantizes() {
        let len = PPQ * 4;
        let start = 1000.0;
        let ev = vec![
            (start - 5.0, TapKind::On(60, 100)),       // a little early -> tick 0
            (start + 40.0, TapKind::Off(60)),
            (start + 100.0, TapKind::On(64, 90)),      // quantized to 96 (1/16 grid = 24)
            (start + len as f64 - 30.0, TapKind::On(67, 80)), // still held at the end
            (start + len as f64 + 5.0, TapKind::Off(67)),
            (start - 100.0, TapKind::On(70, 80)),      // too early, ignored
        ];
        let out = take_recording(&ev, start, len, 4);
        let ons: Vec<(u32, u8)> = out.iter().filter(|e| e.kind == Kind::On).map(|e| (e.tick, e.key)).collect();
        assert_eq!(ons, [(0, 60), (96, 64), (360, 67)]);
        assert!(out.iter().all(|e| e.tick < len));
        assert_eq!(out.iter().filter(|e| e.kind == Kind::Off).count(), 3);
    }

    #[test]
    fn preview_bars() {
        let t = Track {
            name: String::new(),
            sound: SoundRef { soundfont: String::new(), bank: 0, program: 0 },
            muted: false,
            volume: DEFAULT_VOLUME,
            events: vec![Ev::on(0, 0, 60, 100), Ev::off(96, 0, 60), Ev::on(192, 0, 72, 100)],
        };
        let bars = note_bars(&t, 384, 10);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0], (0.0, 0.25, 1.0));
        assert_eq!(bars[1], (0.5, 0.5, 0.0));
    }

    #[test]
    fn stems() {
        assert_eq!(file_stem("Loop 02.12. 14:33"), "Loop 02.12. 14-33");
        assert_eq!(file_stem("///"), "---");
        assert_eq!(file_stem(".."), "loop");
    }
}
