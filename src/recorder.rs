//! Free recording of what is played (play page and jam session, including the
//! accompaniment), played back on the live synth and exported as MIDI or WAV.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::looper::{RenderMix, write_wav};
use crate::seq::{DRUM_CH, Kind};
use crate::synth::Synth;

const CC_SUSTAIN: u8 = 64;
/// Ticks per quarter note of exported MIDI files.
const MIDI_PPQ: u32 = 480;
/// Rendered after the last event of a WAV export (release and reverb tails).
const WAV_TAIL_S: f64 = 2.5;

/// A note or controller event, `secs` after the start of the take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedEv {
    pub secs: f64,
    pub ch: u8,
    pub kind: Kind,
    pub key: u8,
    pub val: u8,
}

/// The sound of a channel from `secs` on.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramSel {
    pub secs: f64,
    pub ch: u8,
    pub soundfont: PathBuf,
    pub bank: u16,
    pub program: u16,
    /// Instrument name (MIDI track name).
    pub name: String,
}

/// A finished recording.
#[derive(Debug, Clone, Default)]
pub struct Take {
    /// Sorted by time (note-offs first at the same time).
    pub events: Vec<TimedEv>,
    /// Sorted by time.
    pub programs: Vec<ProgramSel>,
    /// Tempo changes (secs, beats per minute), the first one at 0.
    pub tempos: Vec<(f64, f64)>,
    pub beats_per_bar: u32,
    /// Note value of a beat: 4 (quarter) or 8 (eighth).
    pub beat_unit: u32,
    pub duration: f64,
}

impl Take {
    pub fn note_count(&self) -> usize {
        self.events.iter().filter(|e| e.kind == Kind::On).count()
    }

    pub fn is_empty(&self) -> bool {
        self.note_count() == 0
    }

    /// MIDI ticks at `secs`, following the tempo map.
    fn midi_tick(&self, secs: f64) -> u64 {
        let quarters_per_beat = 4.0 / self.beat_unit.max(1) as f64;
        let mut ticks = 0.0;
        for (i, &(start, bpm)) in self.tempos.iter().enumerate() {
            if secs <= start {
                break;
            }
            let end = self.tempos.get(i + 1).map_or(secs, |t| t.0.min(secs));
            ticks += (end - start) * bpm / 60.0 * quarters_per_beat * MIDI_PPQ as f64;
        }
        ticks.round().max(0.0) as u64
    }
}

/// A running recording. Events are fed in as they happen.
pub struct Recorder {
    t0: Instant,
    take: Take,
    /// Notes sounding right now (channel, key).
    open: Vec<(u8, u8)>,
    /// Channels with the sustain pedal down.
    sustain: u16,
}

impl Recorder {
    /// Starts a take at `t0` (may lie a little in the past, e.g. at the last bar line).
    pub fn new(t0: Instant, bpm: f64, beats_per_bar: u32, beat_unit: u32) -> Recorder {
        Recorder {
            t0,
            take: Take { tempos: vec![(0.0, bpm)], beats_per_bar, beat_unit, ..Default::default() },
            open: Vec::new(),
            sustain: 0,
        }
    }

    pub fn elapsed(&self, now: Instant) -> f64 {
        self.secs(now)
    }

    fn secs(&self, at: Instant) -> f64 {
        if at >= self.t0 { (at - self.t0).as_secs_f64() } else { 0.0 }
    }

    fn push(&mut self, secs: f64, ch: u8, kind: Kind, key: u8, val: u8) {
        self.take.events.push(TimedEv { secs, ch, kind, key, val });
    }

    pub fn event(&mut self, at: Instant, ch: u8, kind: Kind, key: u8, val: u8) {
        let secs = self.secs(at);
        match kind {
            Kind::On => {
                if self.open.contains(&(ch, key)) {
                    self.push(secs, ch, Kind::Off, key, 0);
                } else {
                    self.open.push((ch, key));
                }
                self.push(secs, ch, kind, key, val);
            }
            Kind::Off => {
                // Notes that started before the recording are not part of it.
                if let Some(i) = self.open.iter().position(|&o| o == (ch, key)) {
                    self.open.swap_remove(i);
                    self.push(secs, ch, kind, key, 0);
                }
            }
            Kind::Cc => {
                if key == CC_SUSTAIN {
                    let down = val >= 64;
                    if down == (self.sustain & (1 << ch) != 0) {
                        return;
                    }
                    self.sustain ^= 1 << ch;
                }
                self.push(secs, ch, kind, key, val);
            }
        }
    }

    pub fn program(&mut self, at: Instant, ch: u8, soundfont: PathBuf, bank: u16, program: u16, name: String) {
        let secs = self.secs(at);
        let same = self.take.programs.iter().rev().find(|p| p.ch == ch).is_some_and(|p| {
            p.soundfont == soundfont && p.bank == bank && p.program == program
        });
        if !same {
            self.take.programs.push(ProgramSel { secs, ch, soundfont, bank, program, name });
        }
    }

    pub fn tempo(&mut self, at: Instant, bpm: f64) {
        let secs = self.secs(at);
        if self.take.tempos.last().is_some_and(|t| t.1 == bpm) {
            return;
        }
        if self.take.tempos.last().is_some_and(|t| t.0 >= secs) {
            self.take.tempos.pop();
        }
        self.take.tempos.push((secs, bpm));
        if self.take.tempos[0].0 > 0.0 {
            self.take.tempos[0].0 = 0.0;
        }
    }

    /// Ends the take at `at`: held notes and pedals are released.
    pub fn finish(mut self, at: Instant) -> Take {
        let end = self.secs(at);
        for (ch, key) in std::mem::take(&mut self.open) {
            self.push(end, ch, Kind::Off, key, 0);
        }
        for ch in 0..16u8 {
            if self.sustain & (1 << ch) != 0 {
                self.push(end, ch, Kind::Cc, CC_SUSTAIN, 0);
            }
        }
        let mut take = self.take;
        take.events.sort_by(|a, b| a.secs.total_cmp(&b.secs).then((a.kind != Kind::Off).cmp(&(b.kind != Kind::Off))));
        take.programs.sort_by(|a, b| a.secs.total_cmp(&b.secs));
        take.duration = end;
        take
    }
}

// ---------------------------------------------------------------- playback and rendering

/// Something that happens at a point of a take.
enum Action<'a> {
    Program(&'a ProgramSel),
    Event(&'a TimedEv),
}

/// Program changes and events of a take in playing order (programs first at the same time).
fn actions(take: &Take) -> Vec<(f64, Action<'_>)> {
    let mut v: Vec<(f64, Action)> = take
        .programs
        .iter()
        .map(|p| (p.secs, Action::Program(p)))
        .chain(take.events.iter().map(|e| (e.secs, Action::Event(e))))
        .collect();
    // Stable sort keeps the programs (added first) before events at the same time.
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn apply(synth: &Synth, action: &Action) {
    match action {
        Action::Program(p) => {
            if let Err(e) = synth.select_on(p.ch, &p.soundfont, p.bank, p.program) {
                eprintln!("take: channel {}: {e:#}", p.ch);
            }
        }
        Action::Event(e) => match e.kind {
            Kind::On => synth.note_on_ch(e.ch, e.key, e.val),
            Kind::Off => synth.note_off_ch(e.ch, e.key),
            Kind::Cc => synth.cc_ch(e.ch, e.key, e.val),
        },
    }
}

fn channels(take: &Take) -> Vec<u8> {
    let mut chs: Vec<u8> = take.events.iter().map(|e| e.ch).chain(take.programs.iter().map(|p| p.ch)).collect();
    chs.sort_unstable();
    chs.dedup();
    chs
}

/// A take playing on the live synth in a background thread.
pub struct Playback {
    stop: Arc<AtomicBool>,
    pub started: Instant,
    pub duration: f64,
}

impl Playback {
    /// Plays `take`; `done` runs on the playback thread when it ended or was stopped.
    /// The channels used keep the take's sounds afterwards: the caller restores them.
    pub fn start(take: Take, synth: Arc<Synth>, done: impl FnOnce() + Send + 'static) -> Playback {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let started = Instant::now();
        let duration = take.duration;
        std::thread::spawn(move || {
            let chs = channels(&take);
            for &ch in &chs {
                synth.channel_notes_off(ch);
                synth.cc_ch(ch, CC_SUSTAIN, 0);
            }
            for (secs, action) in actions(&take) {
                let due = started + Duration::from_secs_f64(secs);
                while !flag.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if now >= due {
                        break;
                    }
                    std::thread::sleep((due - now).min(Duration::from_millis(20)));
                }
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                apply(&synth, &action);
            }
            for &ch in &chs {
                synth.channel_notes_off(ch);
                synth.cc_ch(ch, CC_SUSTAIN, 0);
            }
            done();
        });
        Playback { stop, started, duration }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn position(&self) -> f64 {
        self.started.elapsed().as_secs_f64().min(self.duration)
    }
}

/// Renders the take offline and writes a 16-bit stereo WAV file.
pub fn export_wav(take: &Take, mix: &RenderMix, out: &Path) -> Result<()> {
    const RATE: u32 = 48000;
    let synth = Synth::offline(RATE as f64)?;
    synth.set_mix(mix.volume, mix.reverb, mix.chorus);
    let frames_at = |secs: f64| (secs.max(0.0) * RATE as f64).round() as usize;
    let mut pcm: Vec<i16> = Vec::new();
    let mut rendered = 0usize;
    for (secs, action) in actions(take) {
        let at = frames_at(secs);
        if at > rendered {
            synth.render(at - rendered, &mut pcm);
            rendered = at;
        }
        apply(&synth, &action);
    }
    let total = frames_at(take.duration + WAV_TAIL_S);
    if total > rendered {
        synth.render(total - rendered, &mut pcm);
    }
    write_wav(out, RATE, &pcm)
}

// ---------------------------------------------------------------- MIDI export

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut bytes = vec![(v & 0x7f) as u8];
    v >>= 7;
    while v > 0 {
        bytes.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.extend(bytes.iter().rev());
}

/// Builds the chunk of one track from (tick, message) pairs, sorted by tick.
fn track_chunk(mut items: Vec<(u64, Vec<u8>)>) -> Vec<u8> {
    items.sort_by_key(|i| i.0);
    let mut data = Vec::new();
    let mut last = 0u64;
    for (tick, msg) in items {
        vlq(&mut data, (tick - last).min(0x0fff_ffff) as u32);
        data.extend(msg);
        last = tick;
    }
    data.extend([0x00, 0xff, 0x2f, 0x00]);
    let mut chunk = b"MTrk".to_vec();
    chunk.extend((data.len() as u32).to_be_bytes());
    chunk.extend(data);
    chunk
}

fn meta(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut m = vec![0xff, kind];
    vlq(&mut m, payload.len() as u32);
    m.extend(payload);
    m
}

/// The take as a Standard MIDI File (format 1): a tempo track plus one track per channel.
pub fn midi_bytes(take: &Take, title: &str) -> Vec<u8> {
    let quarters_per_beat = 4.0 / take.beat_unit.max(1) as f64;
    let mut conductor = vec![(0, meta(0x03, title.as_bytes()))];
    let denom = if take.beat_unit == 8 { 3 } else { 2 };
    conductor.push((0, meta(0x58, &[take.beats_per_bar.clamp(1, 32) as u8, denom, 24, 8])));
    for &(secs, bpm) in &take.tempos {
        let quarter_bpm = (bpm * quarters_per_beat).max(1.0);
        let us = (60_000_000.0 / quarter_bpm).round() as u32;
        conductor.push((take.midi_tick(secs), meta(0x51, &us.to_be_bytes()[1..])));
    }
    let mut chunks = vec![track_chunk(conductor)];
    for ch in channels(take) {
        let mut items: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut named = false;
        for p in take.programs.iter().filter(|p| p.ch == ch) {
            let tick = take.midi_tick(p.secs);
            if !named {
                items.push((tick, meta(0x03, p.name.as_bytes())));
                named = true;
            }
            if ch != DRUM_CH {
                items.push((tick, vec![0xb0 | ch, 0, p.bank.min(127) as u8]));
                items.push((tick, vec![0xb0 | ch, 32, 0]));
            }
            items.push((tick, vec![0xc0 | ch, p.program.min(127) as u8]));
        }
        for e in take.events.iter().filter(|e| e.ch == ch) {
            let msg = match e.kind {
                Kind::On => vec![0x90 | ch, e.key & 0x7f, e.val.clamp(1, 127)],
                Kind::Off => vec![0x80 | ch, e.key & 0x7f, 64],
                Kind::Cc => vec![0xb0 | ch, e.key & 0x7f, e.val & 0x7f],
            };
            items.push((take.midi_tick(e.secs), msg));
        }
        chunks.push(track_chunk(items));
    }
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes());
    out.extend(1u16.to_be_bytes());
    out.extend((chunks.len() as u16).to_be_bytes());
    out.extend((MIDI_PPQ as u16).to_be_bytes());
    for c in chunks {
        out.extend(c);
    }
    out
}

pub fn export_midi(take: &Take, title: &str, out: &Path) -> Result<()> {
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(out, midi_bytes(take, title)).with_context(|| format!("write {}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> (Instant, Recorder) {
        let t0 = Instant::now();
        (t0, Recorder::new(t0, 120.0, 4, 4))
    }

    fn at(t0: Instant, secs: f64) -> Instant {
        t0 + Duration::from_secs_f64(secs)
    }

    #[test]
    fn recorder_closes_notes_and_ignores_stray_offs() {
        let (t0, mut r) = rec();
        r.event(at(t0, 0.1), 0, Kind::Off, 50, 0); // started before the take
        r.event(at(t0, 0.5), 0, Kind::On, 60, 100);
        r.event(at(t0, 0.6), 0, Kind::Cc, CC_SUSTAIN, 127);
        r.event(at(t0, 0.7), 0, Kind::Cc, CC_SUSTAIN, 120); // still down: dropped
        r.event(at(t0, 1.0), 0, Kind::On, 60, 90); // retrigger
        let take = r.finish(at(t0, 2.0));
        assert_eq!(take.duration, 2.0);
        assert_eq!(take.note_count(), 2);
        let kinds: Vec<(Kind, u8)> = take.events.iter().map(|e| (e.kind, e.key)).collect();
        assert_eq!(
            kinds,
            [(Kind::On, 60), (Kind::Cc, CC_SUSTAIN), (Kind::Off, 60), (Kind::On, 60), (Kind::Off, 60), (Kind::Cc, CC_SUSTAIN)]
        );
        assert_eq!(take.events.last().unwrap().val, 0);
    }

    #[test]
    fn tempo_map_ticks() {
        let (t0, mut r) = rec();
        r.tempo(at(t0, 2.0), 60.0);
        let take = r.finish(at(t0, 4.0));
        // 2 s at 120 BPM = 4 quarters, then 1 s at 60 BPM = 1 quarter.
        assert_eq!(take.midi_tick(2.0), 4 * MIDI_PPQ as u64);
        assert_eq!(take.midi_tick(3.0), 5 * MIDI_PPQ as u64);
        // Eighth-note beats: 120 clicks per minute are 60 quarters per minute.
        let take = Take { tempos: vec![(0.0, 120.0)], beat_unit: 8, beats_per_bar: 6, ..Default::default() };
        assert_eq!(take.midi_tick(1.0), MIDI_PPQ as u64);
    }

    #[test]
    fn midi_file_structure() {
        let (t0, mut r) = rec();
        r.program(t0, 0, PathBuf::from("a.sf2"), 0, 4, "E-Piano".into());
        r.program(at(t0, 0.1), 0, PathBuf::from("a.sf2"), 0, 4, "E-Piano".into()); // unchanged: dropped
        r.event(at(t0, 0.5), 0, Kind::On, 60, 100);
        r.event(at(t0, 1.0), 0, Kind::Off, 60, 0);
        r.event(at(t0, 0.0), DRUM_CH, Kind::On, 36, 100);
        let take = r.finish(at(t0, 1.5));
        assert_eq!(take.programs.len(), 1);
        let bytes = midi_bytes(&take, "Take");
        assert_eq!(&bytes[0..4], b"MThd");
        assert_eq!(u16::from_be_bytes([bytes[10], bytes[11]]), 3); // tempo + 2 channels
        assert_eq!(u16::from_be_bytes([bytes[12], bytes[13]]), MIDI_PPQ as u16);
        // Walk the chunks.
        let mut pos = 14;
        let mut tracks = 0;
        while pos < bytes.len() {
            assert_eq!(&bytes[pos..pos + 4], b"MTrk");
            let len = u32::from_be_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            assert_eq!(&bytes[pos + 8 + len - 3..pos + 8 + len], &[0xff, 0x2f, 0x00]);
            pos += 8 + len;
            tracks += 1;
        }
        assert_eq!(tracks, 3);
        // Note-on of middle C at 0.5 s = 1 quarter at 120 BPM.
        let needle = [0x90u8, 60, 100];
        assert!(bytes.windows(3).any(|w| w == needle));
    }

    #[test]
    fn variable_length_quantities() {
        let enc = |v| {
            let mut o = Vec::new();
            vlq(&mut o, v);
            o
        };
        assert_eq!(enc(0), [0]);
        assert_eq!(enc(0x7f), [0x7f]);
        assert_eq!(enc(0x80), [0x81, 0x00]);
        assert_eq!(enc(0x3fff), [0xff, 0x7f]);
        assert_eq!(enc(0x20_0000), [0x81, 0x80, 0x80, 0x00]);
    }
}
