//! Jam session: common chord progressions and accompaniment styles, rendered into a
//! sequencer pattern (chords, bass and drums).

use crate::chord;
use crate::seq::{DRUM_CH, Ev, PPQ, Pattern};

pub const CHORD_CH: u8 = 1;
pub const BASS_CH: u8 = 2;
const BEATS_PER_BAR: u32 = 4;
const BAR: u32 = PPQ * BEATS_PER_BAR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Major,
    Minor,
    Dom7,
    Maj7,
    Min7,
    HalfDim7,
}

impl Quality {
    fn intervals(self) -> &'static [u8] {
        match self {
            Quality::Major => &[0, 4, 7],
            Quality::Minor => &[0, 3, 7],
            Quality::Dom7 => &[0, 4, 7, 10],
            Quality::Maj7 => &[0, 4, 7, 11],
            Quality::Min7 => &[0, 3, 7, 10],
            Quality::HalfDim7 => &[0, 3, 6, 10],
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Quality::Major => "",
            Quality::Minor => "m",
            Quality::Dom7 => "7",
            Quality::Maj7 => "maj7",
            Quality::Min7 => "m7",
            Quality::HalfDim7 => "m7♭5",
        }
    }

    fn third(self) -> u8 {
        if matches!(self, Quality::Major | Quality::Dom7 | Quality::Maj7) { 4 } else { 3 }
    }

    fn fifth(self) -> u8 {
        if self == Quality::HalfDim7 { 6 } else { 7 }
    }
}

use Quality::*;

/// A chord of a progression: semitones above the key root, quality and length in beats.
pub type Step = (u8, Quality, u32);

pub struct Progression {
    pub name: &'static str,
    /// Roman numerals, shown as subtitle.
    pub numerals: &'static str,
    pub minor: bool,
    pub chords: &'static [Step],
}

pub const PROGRESSIONS: &[Progression] = &[
    Progression { name: "Pop", numerals: "I – V – vi – IV", minor: false, chords: &[(0, Major, 4), (7, Major, 4), (9, Minor, 4), (5, Major, 4)] },
    Progression { name: "50s", numerals: "I – vi – IV – V", minor: false, chords: &[(0, Major, 4), (9, Minor, 4), (5, Major, 4), (7, Major, 4)] },
    Progression { name: "Emotional", numerals: "vi – IV – I – V", minor: false, chords: &[(9, Minor, 4), (5, Major, 4), (0, Major, 4), (7, Major, 4)] },
    Progression { name: "Rock", numerals: "I – IV – V – IV", minor: false, chords: &[(0, Major, 4), (5, Major, 4), (7, Major, 4), (5, Major, 4)] },
    Progression { name: "Canon", numerals: "I – V – vi – iii – IV – I – IV – V", minor: false, chords: &[(0, Major, 4), (7, Major, 4), (9, Minor, 4), (4, Minor, 4), (5, Major, 4), (0, Major, 4), (5, Major, 4), (7, Major, 4)] },
    Progression { name: "12-Bar Blues", numerals: "I7 ×4 – IV7 ×2 – I7 ×2 – V7 – IV7 – I7 – V7", minor: false, chords: &[(0, Dom7, 16), (5, Dom7, 8), (0, Dom7, 8), (7, Dom7, 4), (5, Dom7, 4), (0, Dom7, 4), (7, Dom7, 4)] },
    Progression { name: "Jazz ii–V–I", numerals: "ii7 – V7 – Imaj7", minor: false, chords: &[(2, Min7, 4), (7, Dom7, 4), (0, Maj7, 8)] },
    Progression { name: "Turnaround", numerals: "Imaj7 – vi7 – ii7 – V7", minor: false, chords: &[(0, Maj7, 4), (9, Min7, 4), (2, Min7, 4), (7, Dom7, 4)] },
    Progression { name: "Andalusian", numerals: "i – ♭VII – ♭VI – V", minor: true, chords: &[(0, Minor, 4), (10, Major, 4), (8, Major, 4), (7, Major, 4)] },
    Progression { name: "Minor Ballad", numerals: "i – ♭VI – ♭III – ♭VII", minor: true, chords: &[(0, Minor, 4), (8, Major, 4), (3, Major, 4), (10, Major, 4)] },
    Progression { name: "Minor Pop", numerals: "i – iv – ♭VII – ♭III", minor: true, chords: &[(0, Minor, 4), (5, Minor, 4), (10, Major, 4), (3, Major, 4)] },
    Progression { name: "Minor ii–V–i", numerals: "iiø7 – V7 – i", minor: true, chords: &[(2, HalfDim7, 4), (7, Dom7, 4), (0, Minor, 8)] },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BassNote {
    Root,
    Third,
    Fifth,
    Sixth,
    Seventh,
    Octave,
    /// Chromatic approach to the next chord's root.
    Approach,
}

use BassNote::*;

pub struct Style {
    pub name_en: &'static str,
    pub name_de: &'static str,
    /// Grid steps per bar: 16 (straight sixteenths) or 12 (triplets, swing feel).
    steps: u32,
    /// GM drum kit program (bank 128).
    pub kit: u16,
    pub bpm: u32,
    /// (drum key, steps, velocity)
    drums: &'static [(u8, &'static [u32], u8)],
    /// Chord hits (step, length in steps). Ignored for sustained instruments.
    comp: &'static [(u32, u32)],
    /// Arpeggiate the chord on the comp steps instead of striking it.
    arpeggio: bool,
    bass: &'static [(u32, BassNote, u32)],
}

// GM drum keys
const KICK: u8 = 36;
const SIDE: u8 = 37;
const SNARE: u8 = 38;
const HAT: u8 = 42;
const PEDAL: u8 = 44;
const OPEN: u8 = 46;
const RIDE: u8 = 51;
const SHAKER: u8 = 70;

pub const STYLES: &[Style] = &[
    Style {
        name_en: "Pop", name_de: "Pop", steps: 16, kit: 0, bpm: 100,
        drums: &[(KICK, &[0, 6, 8], 105), (SNARE, &[4, 12], 100), (HAT, &[0, 2, 4, 6, 8, 10, 12], 70), (OPEN, &[14], 70)],
        comp: &[(0, 6), (6, 2), (8, 6), (14, 2)], arpeggio: false,
        bass: &[(0, Root, 6), (6, Root, 2), (8, Fifth, 6), (14, Octave, 2)],
    },
    Style {
        name_en: "Rock", name_de: "Rock", steps: 16, kit: 16, bpm: 120,
        drums: &[(KICK, &[0, 8, 10], 115), (SNARE, &[4, 12], 115), (HAT, &[0, 2, 4, 6, 8, 10, 12, 14], 85)],
        comp: &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 2), (10, 2), (12, 2), (14, 2)], arpeggio: false,
        bass: &[(0, Root, 2), (2, Root, 2), (4, Root, 2), (6, Root, 2), (8, Root, 2), (10, Root, 2), (12, Root, 2), (14, Root, 2)],
    },
    Style {
        name_en: "Ballad", name_de: "Ballade", steps: 16, kit: 8, bpm: 72,
        drums: &[(KICK, &[0, 10], 85), (SIDE, &[4, 12], 75), (HAT, &[0, 2, 4, 6, 8, 10, 12, 14], 50)],
        comp: &[(0, 2), (2, 2), (4, 2), (6, 2), (8, 2), (10, 2), (12, 2), (14, 2)], arpeggio: true,
        bass: &[(0, Root, 8), (8, Fifth, 8)],
    },
    Style {
        name_en: "Funk", name_de: "Funk", steps: 16, kit: 0, bpm: 105,
        drums: &[
            (KICK, &[0, 3, 10], 110), (SNARE, &[4, 12], 110), (SNARE, &[7, 9, 15], 45),
            (HAT, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], 60),
        ],
        comp: &[(3, 1), (6, 1), (10, 1), (14, 1)], arpeggio: false,
        bass: &[(0, Root, 2), (3, Octave, 1), (6, Root, 1), (8, Root, 2), (10, Fifth, 1), (11, Seventh, 1), (14, Octave, 2)],
    },
    Style {
        name_en: "Disco", name_de: "Disco", steps: 16, kit: 0, bpm: 118,
        drums: &[(KICK, &[0, 4, 8, 12], 110), (SNARE, &[4, 12], 100), (HAT, &[0, 4, 8, 12], 60), (OPEN, &[2, 6, 10, 14], 75)],
        comp: &[(2, 2), (6, 2), (10, 2), (14, 2)], arpeggio: false,
        bass: &[(0, Root, 2), (2, Octave, 2), (4, Root, 2), (6, Octave, 2), (8, Root, 2), (10, Octave, 2), (12, Root, 2), (14, Octave, 2)],
    },
    Style {
        name_en: "Bossa Nova", name_de: "Bossa Nova", steps: 16, kit: 40, bpm: 130,
        drums: &[(KICK, &[0, 3, 4, 7, 8, 11, 12, 15], 75), (SIDE, &[0, 3, 6, 10, 13], 80), (SHAKER, &[0, 2, 4, 6, 8, 10, 12, 14], 55)],
        comp: &[(0, 2), (3, 3), (6, 2), (10, 2), (13, 3)], arpeggio: false,
        bass: &[(0, Root, 6), (6, Fifth, 2), (8, Root, 6), (14, Fifth, 2)],
    },
    Style {
        name_en: "Reggae", name_de: "Reggae", steps: 16, kit: 0, bpm: 76,
        drums: &[(KICK, &[8], 100), (SIDE, &[8], 90), (HAT, &[2, 6, 10, 14], 65)],
        comp: &[(4, 1), (12, 1)], arpeggio: false,
        bass: &[(0, Root, 3), (3, Root, 1), (6, Fifth, 2), (10, Third, 2), (12, Fifth, 2)],
    },
    Style {
        name_en: "Swing", name_de: "Swing", steps: 12, kit: 32, bpm: 140,
        drums: &[(RIDE, &[0, 3, 5, 6, 9, 11], 80), (PEDAL, &[3, 9], 70), (KICK, &[0, 6], 40)],
        comp: &[(0, 2), (5, 1)], arpeggio: false,
        bass: &[(0, Root, 3), (3, Third, 3), (6, Fifth, 3), (9, Approach, 3)],
    },
    Style {
        name_en: "Blues Shuffle", name_de: "Blues-Shuffle", steps: 12, kit: 0, bpm: 96,
        drums: &[(KICK, &[0, 6], 100), (SNARE, &[3, 9], 100), (HAT, &[0, 2, 3, 5, 6, 8, 9, 11], 70)],
        comp: &[(0, 2), (3, 2), (6, 2), (9, 2)], arpeggio: false,
        bass: &[(0, Root, 2), (2, Root, 1), (3, Third, 2), (5, Third, 1), (6, Fifth, 2), (8, Fifth, 1), (9, Sixth, 2), (11, Seventh, 1)],
    },
];

/// Accompaniment instruments: (English, German, GM program, sustained).
pub const ACCOMP: &[(&str, &str, u16, bool)] = &[
    ("Piano", "Klavier", 0, false),
    ("E-Piano", "E-Piano", 4, false),
    ("Organ", "Orgel", 16, false),
    ("Guitar", "Gitarre", 27, false),
    ("Strings", "Streicher", 48, true),
    ("Pad", "Pad", 89, true),
];

/// GM program of the bass (fingered bass, acoustic bass for swing).
pub fn bass_program(style: &Style) -> u16 {
    if style.steps == 12 && style.kit == 32 { 32 } else { 33 }
}

#[derive(Debug, Clone)]
pub struct JamOptions {
    pub progression: usize,
    pub key: u8,
    pub style: usize,
    pub accomp: usize,
    /// Play the accompaniment chords at all.
    pub chords: bool,
    pub bass: bool,
    pub drums: bool,
}

/// Scales to improvise with over the accompaniment (index 0 = off): English and German
/// name and description.
pub const IMPRO_SCALES: [(&str, &str, &str, &str); 4] = [
    ("Off", "Aus", "", ""),
    (
        "Pentatonic",
        "Pentatonik",
        "Five notes that always fit – the easiest way to start.",
        "Fünf Töne, die immer passen – der leichteste Einstieg.",
    ),
    (
        "Blues",
        "Blues",
        "Pentatonic plus the \"blue note\" – sounds like blues and rock.",
        "Pentatonik plus „Blue Note“ – klingt nach Blues und Rock.",
    ),
    (
        "Full scale",
        "Tonleiter",
        "All seven notes of the key – more colours, but also more tension.",
        "Alle sieben Töne der Tonart – mehr Farben, aber auch Reibungen.",
    ),
];

/// Semitones (from the key root) of an improvisation scale for a progression. Minor
/// progressions and the blues use the minor pentatonic and blues scale (the typical blues
/// sound), major ones the major pentatonic and major blues scale.
pub fn impro_intervals(prog: &Progression, scale: usize) -> &'static [u8] {
    let blues = prog.name.contains("Blues");
    match (scale, prog.minor || blues) {
        (1, false) => &[0, 2, 4, 7, 9],
        (1, true) => &[0, 3, 5, 7, 10],
        (2, false) => &[0, 2, 3, 4, 7, 9],
        (2, true) => &[0, 3, 5, 6, 7, 10],
        (3, _) if blues => &[0, 2, 4, 5, 7, 9, 10],
        (3, false) => &[0, 2, 4, 5, 7, 9, 11],
        (3, true) => &[0, 2, 3, 5, 7, 8, 10],
        _ => &[],
    }
}

/// Pitch classes of the improvisation scale; the key root comes first.
pub fn impro_pitch_classes(key: u8, prog: &Progression, scale: usize) -> Vec<u8> {
    impro_intervals(prog, scale).iter().map(|i| (key + i) % 12).collect()
}

/// Pitch classes of one chord of the progression; the root comes first.
pub fn chord_pitch_classes(key: u8, step: &Step) -> Vec<u8> {
    let root = (key + step.0) % 12;
    step.1.intervals().iter().map(|i| (root + i) % 12).collect()
}

/// Name of one chord of the progression, e.g. "Am".
pub fn chord_name(key: u8, step: &Step, german: bool) -> String {
    format!("{}{}", chord::note_name((key + step.0) % 12, german), step.1.suffix())
}

/// Key name, e.g. "A minor" / "a-Moll".
pub fn key_name(key: u8, minor: bool, german: bool) -> String {
    let n = chord::note_name(key, german);
    match (german, minor) {
        (true, true) => format!("{}-Moll", n.to_lowercase()),
        (true, false) => format!("{n}-Dur"),
        (false, true) => format!("{n} minor"),
        (false, false) => format!("{n} major"),
    }
}

/// Start tick of every chord of the progression.
pub fn chord_starts(prog: &Progression) -> Vec<u32> {
    let mut t = 0;
    prog.chords
        .iter()
        .map(|c| {
            let start = t;
            t += c.2 * PPQ;
            start
        })
        .collect()
}

pub fn length(prog: &Progression) -> u32 {
    let beats: u32 = prog.chords.iter().map(|c| c.2).sum();
    // Whole bars only.
    beats.div_ceil(BEATS_PER_BAR) * BAR
}

/// Picks the inversion of `pcs` (around middle C) that moves least from `prev`.
fn voice(root: u8, quality: Quality, prev: &[u8]) -> Vec<u8> {
    let pcs: Vec<u8> = quality.intervals().iter().map(|i| (root + i) % 12).collect();
    let mut best: Option<(i32, Vec<u8>)> = None;
    for inv in 0..pcs.len() {
        for base in [48u8, 60] {
            let mut notes = Vec::with_capacity(pcs.len());
            let mut last = 0u8;
            for k in 0..pcs.len() {
                let pc = pcs[(inv + k) % pcs.len()];
                let mut n = base + pc;
                while n <= last {
                    n += 12;
                }
                notes.push(n);
                last = n;
            }
            let (lo, hi) = (notes[0], *notes.last().unwrap());
            if !(53..=67).contains(&lo) || hi > 79 {
                continue;
            }
            let cost = if prev.is_empty() {
                (lo as i32 - 60).abs()
            } else {
                notes.iter().map(|&n| prev.iter().map(|&p| (n as i32 - p as i32).abs()).min().unwrap_or(0)).sum()
            };
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, notes));
            }
        }
    }
    best.map(|(_, n)| n).unwrap_or_else(|| pcs.iter().map(|pc| 60 + pc).collect())
}

fn bass_key(root: u8, q: Quality, note: BassNote, next_root: u8) -> u8 {
    let base = 36 + root % 12; // C2..B2
    let base = if base > 43 { base - 12 } else { base }; // keep it low: G#1..G2
    match note {
        Root => base,
        Third => base + q.third(),
        Fifth => base + q.fifth(),
        Sixth => base + if q.third() == 4 { 9 } else { 8 },
        Seventh => base + if q == Maj7 { 11 } else { 10 },
        Octave => base + 12,
        Approach => {
            let target = 36 + next_root % 12;
            let target = if target > 43 { target - 12 } else { target };
            if target > base { target - 1 } else { target + 1 }
        }
    }
}

/// Builds the accompaniment pattern for the given options.
pub fn build(opts: &JamOptions) -> Pattern {
    let prog = &PROGRESSIONS[opts.progression.min(PROGRESSIONS.len() - 1)];
    let style = &STYLES[opts.style.min(STYLES.len() - 1)];
    let sustained = ACCOMP.get(opts.accomp).is_some_and(|a| a.3);
    let len = length(prog);
    let starts = chord_starts(prog);
    let step_ticks = BAR / style.steps;
    let chord_at = |tick: u32| -> usize { starts.iter().rposition(|&s| s <= tick).unwrap_or(0) };

    let mut ev = Vec::new();

    // Chords
    let mut prev: Vec<u8> = Vec::new();
    let voicings: Vec<Vec<u8>> = prog
        .chords
        .iter()
        .map(|c| {
            let v = voice((opts.key + c.0) % 12, c.1, &prev);
            prev = v.clone();
            v
        })
        .collect();
    if sustained {
        for (i, c) in prog.chords.iter().enumerate() {
            let end = (starts[i] + c.2 * PPQ).min(len) - 1;
            for &n in &voicings[i] {
                ev.push(Ev::on(starts[i], CHORD_CH, n, 70));
                ev.push(Ev::off(end, CHORD_CH, n));
            }
        }
    } else {
        for bar in 0..len / BAR {
            for (hit, &(step, dur)) in style.comp.iter().enumerate() {
                let t = bar * BAR + step * step_ticks;
                let ci = chord_at(t);
                let chord_end = starts.get(ci + 1).copied().unwrap_or(len);
                let end = (t + dur * step_ticks).min(chord_end) - 1;
                let v = &voicings[ci];
                if style.arpeggio {
                    // Up and down through root, chord tones and octave.
                    let mut line: Vec<u8> = v.clone();
                    line.push(v[0] + 12);
                    let cycle: Vec<u8> = line.iter().chain(line.iter().rev().skip(1).take(line.len().saturating_sub(2))).copied().collect();
                    let n = cycle[hit % cycle.len()];
                    ev.push(Ev::on(t, CHORD_CH, n, 72));
                    ev.push(Ev::off(end.max(t + 1), CHORD_CH, n));
                } else {
                    let accent = step % (style.steps / 4) == 0;
                    for &n in v {
                        ev.push(Ev::on(t, CHORD_CH, n, if accent { 82 } else { 70 }));
                        ev.push(Ev::off(end.max(t + 1), CHORD_CH, n));
                    }
                }
            }
        }
    }
    if !opts.chords {
        ev.clear();
    }

    // Bass
    if opts.bass {
        for bar in 0..len / BAR {
            for &(step, note, dur) in style.bass {
                let t = bar * BAR + step * step_ticks;
                let ci = chord_at(t);
                let c = &prog.chords[ci];
                let next = &prog.chords[(ci + 1) % prog.chords.len()];
                let chord_end = starts.get(ci + 1).copied().unwrap_or(len);
                let end = (t + dur * step_ticks).min(chord_end) - 1;
                let key = bass_key(opts.key + c.0, c.1, note, opts.key + next.0);
                ev.push(Ev::on(t, BASS_CH, key, if step == 0 { 100 } else { 88 }));
                ev.push(Ev::off(end.max(t + 1), BASS_CH, key));
            }
        }
    }

    // Drums
    if opts.drums {
        ev.extend(drum_events(style, len, DRUM_CH));
        // Crash at the start of the progression.
        ev.push(Ev::on(0, DRUM_CH, 49, 90));
        ev.push(Ev::off(PPQ, DRUM_CH, 49));
    }

    Pattern::new(len, ev)
}

/// The drum part of a style repeated over `len` ticks on `ch`.
pub fn drum_events(style: &Style, len: u32, ch: u8) -> Vec<Ev> {
    let step_ticks = BAR / style.steps;
    let mut ev = Vec::new();
    for bar in 0..len / BAR {
        for &(key, steps, vel) in style.drums {
            for &s in steps {
                let t = bar * BAR + s * step_ticks;
                ev.push(Ev::on(t, ch, key, vel));
                ev.push(Ev::off(t + step_ticks / 2, ch, key));
            }
        }
    }
    ev
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progressions_fill_whole_bars() {
        for p in PROGRESSIONS {
            let beats: u32 = p.chords.iter().map(|c| c.2).sum();
            assert_eq!(beats % BEATS_PER_BAR, 0, "{}", p.name);
        }
    }

    #[test]
    fn chord_names() {
        let p = &PROGRESSIONS[0];
        let names: Vec<String> = p.chords.iter().map(|c| chord_name(0, c, false)).collect();
        assert_eq!(names, ["C", "G", "Am", "F"]);
        assert_eq!(key_name(9, true, true), "a-Moll");
    }

    #[test]
    fn builds_all_combinations() {
        for progression in 0..PROGRESSIONS.len() {
            for style in 0..STYLES.len() {
                for accomp in 0..ACCOMP.len() {
                    let p = build(&JamOptions { progression, key: 7, style, accomp, chords: true, bass: true, drums: true });
                    assert!(!p.events.is_empty());
                    assert!(p.events.iter().all(|e| e.tick < p.len));
                }
            }
        }
    }

    #[test]
    fn voicing_is_close() {
        let c = voice(0, Major, &[]);
        let f = voice(5, Major, &c);
        let spread: i32 = c.iter().zip(&f).map(|(a, b)| (*a as i32 - *b as i32).abs()).sum();
        assert!(spread <= 6, "{c:?} -> {f:?}");
    }
}

#[cfg(test)]
mod impro_tests {
    use super::*;

    #[test]
    fn improvisation_scales() {
        let pop = &PROGRESSIONS[0];
        let blues = PROGRESSIONS.iter().find(|p| p.name.contains("Blues")).unwrap();
        let minor = PROGRESSIONS.iter().find(|p| p.minor).unwrap();
        // C major pentatonic, A minor pentatonic, C blues scale.
        assert_eq!(impro_pitch_classes(0, pop, 1), [0, 2, 4, 7, 9]);
        assert_eq!(impro_pitch_classes(9, minor, 1), [9, 0, 2, 4, 7]);
        assert_eq!(impro_pitch_classes(0, blues, 2), [0, 3, 5, 6, 7, 10]);
        assert!(impro_pitch_classes(0, pop, 0).is_empty());
        // Every chord tone of the pop progression lies in the full major scale.
        let scale = impro_pitch_classes(0, pop, 3);
        for step in pop.chords {
            assert!(chord_pitch_classes(0, step).iter().all(|t| scale.contains(t)));
        }
    }
}
