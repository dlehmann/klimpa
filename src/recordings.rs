//! The recordings folder: every MIDI and WAV file Klimpa exports (play page, jam session,
//! loop station) ends up in `recordings/`. Lists, renames and deletes the files and reads
//! MIDI files back for playback.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

use crate::recorder::{ProgramSel, Take, TimedEv};
use crate::seq::{DRUM_CH, Kind};

/// Folder of the exported recordings below the media root.
pub fn dir(root: &Path) -> PathBuf {
    root.join("recordings")
}

/// Older versions exported into `exports/`: moves those files into the recordings folder
/// (keeping files that already exist there) and removes the folder when it is empty.
pub fn migrate_exports(root: &Path) {
    let old = root.join("exports");
    let Ok(entries) = fs::read_dir(&old) else { return };
    let new = dir(root);
    let _ = fs::create_dir_all(&new);
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name();
        if !path.is_file() || name == ".gitkeep" {
            continue;
        }
        let target = new.join(&name);
        if !target.exists() {
            if let Err(err) = fs::rename(&path, &target) {
                eprintln!("could not move {} to {}: {err}", path.display(), target.display());
            }
        }
    }
    // Only succeeds when the folder is empty (it is kept in the repository with a .gitkeep).
    let _ = fs::remove_dir(&old);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Wav,
    Midi,
}

impl FileKind {
    pub fn ext(self) -> &'static str {
        match self {
            FileKind::Wav => "wav",
            FileKind::Midi => "mid",
        }
    }

    fn of(path: &Path) -> Option<FileKind> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "wav" => Some(FileKind::Wav),
            "mid" | "midi" => Some(FileKind::Midi),
            _ => None,
        }
    }
}

/// A file in the recordings folder.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// File name without extension.
    pub name: String,
    pub kind: FileKind,
    pub size: u64,
    pub modified: SystemTime,
    /// Length in seconds, if it could be read.
    pub duration: Option<f64>,
}

/// All WAV and MIDI files of the recordings folder, newest first.
pub fn list(root: &Path) -> Vec<Entry> {
    let Ok(entries) = fs::read_dir(dir(root)) else { return Vec::new() };
    let mut v: Vec<Entry> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let kind = FileKind::of(&path)?;
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            let duration = match kind {
                FileKind::Wav => wav_duration(&path),
                FileKind::Midi => fs::read(&path).ok().and_then(|b| parse_midi(&b).ok()).map(|m| m.duration),
            };
            Some(Entry {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                kind,
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                duration,
                path,
            })
        })
        .collect();
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v
}

/// File name (without extension) that is safe on all file systems.
pub fn clean_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')' | ',' | '+') { c } else { '-' })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| c == '.' || c == ' ').chars().take(100).collect()
}

/// Where a recording with this name and kind is saved.
pub fn path_for(root: &Path, name: &str, kind: FileKind) -> PathBuf {
    dir(root).join(format!("{}.{}", clean_name(name), kind.ext()))
}

/// Renames a recording (keeping its extension); fails if the new name is taken.
pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let target = path.with_file_name(format!("{}.{ext}", clean_name(new_name)));
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        bail!("{} exists", target.display());
    }
    fs::rename(path, &target).with_context(|| format!("rename {}", path.display()))?;
    Ok(target)
}

/// Length of a PCM WAV file from its header.
pub fn wav_duration(path: &Path) -> Option<f64> {
    use std::io::Read;
    let mut head = vec![0u8; 4096];
    let n = fs::File::open(path).ok()?.read(&mut head).ok()?;
    head.truncate(n);
    if head.get(0..4)? != b"RIFF" || head.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut pos, mut byte_rate) = (12usize, 0u32);
    while pos + 8 <= head.len() {
        let id = &head[pos..pos + 4];
        let len = u32::from_le_bytes(head[pos + 4..pos + 8].try_into().ok()?);
        if id == b"fmt " {
            byte_rate = u32::from_le_bytes(head.get(pos + 16..pos + 20)?.try_into().ok()?);
        } else if id == b"data" {
            return (byte_rate > 0).then(|| len as f64 / byte_rate as f64);
        }
        pos += 8 + len as usize + (len as usize & 1);
    }
    None
}

// ---------------------------------------------------------------- reading MIDI files

/// A channel event of a MIDI file at an absolute tick.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MidiEv {
    On(u8, u8, u8),
    Off(u8, u8),
    Cc(u8, u8, u8),
    Program(u8, u8),
}

/// The contents of a MIDI file that Klimpa can play.
#[derive(Debug, Default)]
pub struct MidiData {
    /// (seconds, event), sorted by time.
    events: Vec<(f64, MidiEv)>,
    pub duration: f64,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        let b = *self.data.get(self.pos).context("unexpected end of MIDI data")?;
        self.pos += 1;
        Ok(b)
    }

    fn vlq(&mut self) -> Result<u32> {
        let mut v = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            v = (v << 7) | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        bail!("bad variable-length quantity")
    }

    fn skip(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).context("unexpected end of MIDI data")?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
}

/// Parses a Standard MIDI File (format 0 or 1, ticks per quarter note).
pub fn parse_midi(bytes: &[u8]) -> Result<MidiData> {
    let mut r = Reader { data: bytes, pos: 0 };
    if r.skip(4)? != b"MThd" {
        bail!("not a MIDI file");
    }
    let header_len = u32::from_be_bytes(r.skip(4)?.try_into()?) as usize;
    let header = r.skip(header_len)?;
    if header.len() < 6 {
        bail!("short MIDI header");
    }
    let tracks = u16::from_be_bytes([header[2], header[3]]);
    let division = u16::from_be_bytes([header[4], header[5]]);
    if division & 0x8000 != 0 || division == 0 {
        bail!("SMPTE time code is not supported");
    }
    // (tick, order, event); tempo changes as (tick, microseconds per quarter).
    let mut events: Vec<(u64, usize, MidiEv)> = Vec::new();
    let mut tempos: Vec<(u64, u32)> = Vec::new();
    let mut end_tick = 0u64;
    for _ in 0..tracks {
        if r.pos + 8 > bytes.len() {
            break;
        }
        let id = r.skip(4)?.to_vec();
        let len = u32::from_be_bytes(r.skip(4)?.try_into()?) as usize;
        let chunk = r.skip(len)?;
        if id != b"MTrk" {
            continue;
        }
        let mut t = Reader { data: chunk, pos: 0 };
        let (mut tick, mut status) = (0u64, 0u8);
        while t.pos < chunk.len() {
            tick += t.vlq()? as u64;
            let mut b = t.byte()?;
            if b < 0x80 {
                // Running status: the byte is the first data byte.
                if status == 0 {
                    bail!("running status without status byte");
                }
                t.pos -= 1;
                b = status;
            }
            match b {
                0xff => {
                    let kind = t.byte()?;
                    let len = t.vlq()? as usize;
                    let payload = t.skip(len)?;
                    if kind == 0x51 && payload.len() == 3 {
                        tempos.push((tick, u32::from_be_bytes([0, payload[0], payload[1], payload[2]])));
                    }
                    if kind == 0x2f {
                        break;
                    }
                }
                0xf0 | 0xf7 => {
                    let len = t.vlq()? as usize;
                    t.skip(len)?;
                }
                _ => {
                    status = b;
                    let ch = b & 0x0f;
                    let ev = match b & 0xf0 {
                        0x80 => {
                            let key = t.byte()?;
                            t.byte()?;
                            Some(MidiEv::Off(ch, key))
                        }
                        0x90 => {
                            let (key, vel) = (t.byte()?, t.byte()?);
                            Some(if vel == 0 { MidiEv::Off(ch, key) } else { MidiEv::On(ch, key, vel) })
                        }
                        0xb0 => Some(MidiEv::Cc(ch, t.byte()?, t.byte()?)),
                        0xc0 => Some(MidiEv::Program(ch, t.byte()?)),
                        0xd0 => {
                            t.byte()?;
                            None
                        }
                        _ => {
                            // Polyphonic aftertouch and pitch bend: two data bytes.
                            t.byte()?;
                            t.byte()?;
                            None
                        }
                    };
                    if let Some(ev) = ev {
                        events.push((tick, events.len(), ev));
                    }
                }
            }
            end_tick = end_tick.max(tick);
        }
    }
    tempos.sort_by_key(|t| t.0);
    let ppq = division as f64;
    // Seconds at a tick, following the tempo map (120 BPM until the first change).
    let secs_at = |tick: u64| {
        let (mut secs, mut last_tick, mut us) = (0.0, 0u64, 500_000u32);
        for &(t, tempo) in tempos.iter().take_while(|t| t.0 <= tick) {
            secs += (t - last_tick) as f64 / ppq * us as f64 / 1e6;
            last_tick = t;
            us = tempo;
        }
        secs + (tick - last_tick) as f64 / ppq * us as f64 / 1e6
    };
    // Note-offs before note-ons at the same tick, otherwise in file order.
    events.sort_by_key(|&(tick, order, ev)| (tick, !matches!(ev, MidiEv::Off(..)), order));
    Ok(MidiData {
        events: events.iter().map(|&(tick, _, ev)| (secs_at(tick), ev)).collect(),
        duration: secs_at(end_tick),
    })
}

impl MidiData {
    /// Turns the file into a take for playback. `sound(channel, program)` picks the
    /// SoundFont, bank, program and name of a General MIDI program (drums: channel 9).
    pub fn into_take(self, sound: impl Fn(u8, u8) -> (PathBuf, u16, u16, String)) -> Take {
        let mut take = Take { tempos: vec![(0.0, 120.0)], beats_per_bar: 4, beat_unit: 4, duration: self.duration, ..Default::default() };
        let program_sel = |secs: f64, ch: u8, program: u8| {
            let (soundfont, bank, program, name) = sound(ch, program);
            ProgramSel { secs, ch, soundfont, bank, program, name }
        };
        for &(secs, ev) in &self.events {
            let timed = |ch, kind, key, val| TimedEv { secs, ch, kind, key, val };
            match ev {
                MidiEv::On(ch, key, vel) => {
                    // Channels without a program change play program 0 (or the standard kit).
                    if !take.programs.iter().any(|p| p.ch == ch) {
                        take.programs.push(program_sel(0.0, ch, 0));
                    }
                    take.events.push(timed(ch, Kind::On, key, vel));
                }
                MidiEv::Off(ch, key) => take.events.push(timed(ch, Kind::Off, key, 0)),
                // Bank selects refer to SoundFonts we do not know: ignore them.
                MidiEv::Cc(_, 0 | 32, _) => {}
                MidiEv::Cc(ch, cc, val) => take.events.push(timed(ch, Kind::Cc, cc, val)),
                MidiEv::Program(ch, program) => {
                    take.programs.retain(|p| !(p.ch == ch && p.secs == secs));
                    take.programs.push(program_sel(secs, ch, program));
                }
            }
        }
        take.programs.sort_by(|a, b| a.secs.total_cmp(&b.secs));
        take
    }
}

/// Bank of a General MIDI channel: the drum channel uses the drum kits.
pub fn gm_bank(ch: u8) -> u16 {
    if ch == DRUM_CH { 128 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder;

    #[test]
    fn midi_round_trip() {
        let take = Take {
            events: vec![
                TimedEv { secs: 0.0, ch: 0, kind: Kind::On, key: 60, val: 100 },
                TimedEv { secs: 0.5, ch: 0, kind: Kind::Off, key: 60, val: 0 },
                TimedEv { secs: 0.5, ch: 9, kind: Kind::On, key: 36, val: 90 },
                TimedEv { secs: 1.0, ch: 9, kind: Kind::Off, key: 36, val: 0 },
            ],
            programs: vec![ProgramSel { secs: 0.0, ch: 0, soundfont: PathBuf::from("x.sf2"), bank: 0, program: 4, name: "EP".into() }],
            tempos: vec![(0.0, 90.0)],
            beats_per_bar: 4,
            beat_unit: 4,
            duration: 1.0,
        };
        let bytes = recorder::midi_bytes(&take, "Test");
        let data = parse_midi(&bytes).unwrap();
        let back = data.into_take(|ch, program| (PathBuf::from("gm.sf2"), gm_bank(ch), program as u16, String::new()));
        let notes: Vec<(u8, Kind, u8)> = back.events.iter().map(|e| (e.ch, e.kind, e.key)).collect();
        assert_eq!(notes, [(0, Kind::On, 60), (0, Kind::Off, 60), (9, Kind::On, 36), (9, Kind::Off, 36)]);
        for (a, b) in back.events.iter().zip(&take.events) {
            assert!((a.secs - b.secs).abs() < 0.01, "{} vs {}", a.secs, b.secs);
        }
        assert!((back.duration - 1.0).abs() < 0.01);
        let programs: Vec<(u8, u16, u16)> = back.programs.iter().map(|p| (p.ch, p.bank, p.program)).collect();
        assert_eq!(programs, [(0, 0, 4), (9, 128, 0)]);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  2026-12-03 18:42 Jam / Bossa  "), "2026-12-03 18-42 Jam - Bossa");
        assert_eq!(clean_name("..."), "");
    }
}
