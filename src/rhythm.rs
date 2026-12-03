//! Rhythm trainer: rhythms in 4/4 made of notes and rests, and the evaluation of when they
//! were played compared to when they should have been.

use crate::seq::PPQ;

const Q: u32 = PPQ; // quarter
const H: u32 = 2 * PPQ; // half
const E: u32 = PPQ / 2; // eighth
const S: u32 = PPQ / 4; // sixteenth
const T: u32 = PPQ / 3; // eighth triplet
const DQ: u32 = PPQ * 3 / 2; // dotted quarter

/// One note (`rest = false`) or rest of a rhythm and its length in ticks.
pub type Value = (u32, bool);

pub struct Rhythm {
    /// Stable key in the saved state.
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_de: &'static str,
    pub info_en: &'static str,
    pub info_de: &'static str,
    /// How to count it, one syllable per grid step (shown under the rhythm).
    pub count_en: &'static str,
    pub count_de: &'static str,
    pub values: &'static [Value],
}

const fn n(len: u32) -> Value {
    (len, false)
}

const fn r(len: u32) -> Value {
    (len, true)
}

pub const RHYTHMS: &[Rhythm] = &[
    Rhythm {
        id: "quarters",
        name_en: "Quarter notes",
        name_de: "Viertel",
        info_en: "One note on every beat – exactly with the click.",
        info_de: "Ein Ton auf jeden Schlag – genau mit dem Klick.",
        count_en: "1 2 3 4",
        count_de: "1 2 3 4",
        values: &[n(Q), n(Q), n(Q), n(Q)],
    },
    Rhythm {
        id: "halves",
        name_en: "Halves and quarters",
        name_de: "Halbe und Viertel",
        info_en: "The half note lasts two beats: play on 1, wait through 2.",
        info_de: "Die Halbe dauert zwei Schläge: auf 1 spielen, die 2 abwarten.",
        count_en: "1 (2) 3 4",
        count_de: "1 (2) 3 4",
        values: &[n(H), n(Q), n(Q)],
    },
    Rhythm {
        id: "eighths",
        name_en: "Eighth notes",
        name_de: "Achtel",
        info_en: "Two notes per beat: count \"1 and 2 and\".",
        info_de: "Zwei Töne pro Schlag: zähle „1 und 2 und“.",
        count_en: "1 + 2 3 + 4",
        count_de: "1 + 2 3 + 4",
        values: &[n(E), n(E), n(Q), n(E), n(E), n(Q)],
    },
    Rhythm {
        id: "dotted",
        name_en: "Dotted quarter",
        name_de: "Punktierte Viertel",
        info_en: "The dot adds half the value: the second note comes on \"2 and\".",
        info_de: "Der Punkt verlängert um die Hälfte: der zweite Ton kommt auf „2 und“.",
        count_en: "1 (2) + 3 4",
        count_de: "1 (2) + 3 4",
        values: &[n(DQ), n(E), n(Q), n(Q)],
    },
    Rhythm {
        id: "syncopation",
        name_en: "Syncopation",
        name_de: "Synkope",
        info_en: "The accent moves off the beat: the long note starts on \"1 and\".",
        info_de: "Der Schwerpunkt rutscht neben den Schlag: der lange Ton beginnt auf „1 und“.",
        count_en: "1 + (2) + 3 4",
        count_de: "1 + (2) + 3 4",
        values: &[n(E), n(Q), n(E), n(Q), n(Q)],
    },
    Rhythm {
        id: "offbeats",
        name_en: "Offbeats",
        name_de: "Offbeats",
        info_en: "Only on the \"and\": rest on the beat, play in between – like reggae.",
        info_de: "Nur auf dem „und“: auf dem Schlag Pause, dazwischen spielen – wie im Reggae.",
        count_en: "(1) + (2) + (3) + (4) +",
        count_de: "(1) + (2) + (3) + (4) +",
        values: &[r(E), n(E), r(E), n(E), r(E), n(E), r(E), n(E)],
    },
    Rhythm {
        id: "sixteenths",
        name_en: "Sixteenth notes",
        name_de: "Sechzehntel",
        info_en: "Four notes per beat: \"1 e and a\". Keep them really even.",
        info_de: "Vier Töne pro Schlag: „1 e und e“. Ganz gleichmäßig bleiben.",
        count_en: "1 e + a 2 + 3 4",
        count_de: "1 e + e 2 + 3 4",
        values: &[n(S), n(S), n(S), n(S), n(E), n(E), n(Q), n(Q)],
    },
    Rhythm {
        id: "triplets",
        name_en: "Triplets",
        name_de: "Triolen",
        info_en: "Three notes per beat instead of two: \"1 trip let 2 trip let\".",
        info_de: "Drei Töne pro Schlag statt zwei: „1 Tri-o-le 2 Tri-o-le“.",
        count_en: "1 trip let 2 trip let 3 (4)",
        count_de: "1 tri o 2 tri o 3 (4)",
        values: &[n(T), n(T), n(T), n(T), n(T), n(T), n(H)],
    },
    Rhythm {
        id: "clave",
        name_en: "Son clave 3-2",
        name_de: "Clave 3-2",
        info_en: "The Latin key rhythm over two bars: three notes, then two.",
        info_de: "Der Schlüsselrhythmus der Latin-Musik über zwei Takte: drei Töne, dann zwei.",
        count_en: "1 (2) + (3) 4 | (1) 2 3 (4)",
        count_de: "1 (2) + (3) 4 | (1) 2 3 (4)",
        values: &[n(DQ), n(DQ), n(Q), r(Q), n(Q), n(Q), r(Q)],
    },
];

impl Rhythm {
    pub fn len(&self) -> u32 {
        self.values.iter().map(|v| v.0).sum()
    }

    /// Start ticks of the notes (rests left out).
    pub fn onsets(&self) -> Vec<u32> {
        let mut t = 0;
        let mut v = Vec::new();
        for &(len, rest) in self.values {
            if !rest {
                v.push(t);
            }
            t += len;
        }
        v
    }

    /// Number of bars (4/4).
    pub fn bars(&self) -> u32 {
        self.len().div_ceil(4 * PPQ)
    }
}

/// How well one expected note was hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    /// Played, `ms` early (negative) or late (positive).
    Played(f64),
    Missed,
}

/// Within this many milliseconds a note counts as exactly on time.
pub const PERFECT_MS: f64 = 60.0;
/// Within this many milliseconds a note still counts as played.
pub const GOOD_MS: f64 = 130.0;

#[derive(Debug, Clone, PartialEq)]
pub struct RhythmResult {
    /// Per expected note (all passes in order).
    pub hits: Vec<Hit>,
    /// Played notes that belong to no expected note.
    pub extra: usize,
    /// Share of notes within `GOOD_MS` (extra notes count against it).
    pub score: f64,
    /// Mean absolute deviation of the hit notes.
    pub mean_ms: f64,
    /// Mean signed deviation: negative = early.
    pub bias_ms: f64,
    pub stars: u8,
}

/// Matches played notes (absolute ticks, 0 = start of the first pass) to the expected
/// notes of `passes` repetitions of the rhythm.
pub fn evaluate(rhythm: &Rhythm, passes: u32, played: &[f64], bpm: f64) -> RhythmResult {
    let ms_per_tick = 60_000.0 / (bpm * PPQ as f64);
    let window = GOOD_MS / ms_per_tick;
    let expected: Vec<f64> = (0..passes)
        .flat_map(|p| rhythm.onsets().into_iter().map(move |o| (p * rhythm.len() + o) as f64))
        .collect();
    let mut used = vec![false; played.len()];
    let mut hits = Vec::new();
    for &e in &expected {
        // The closest unused played note inside the window.
        let best = played
            .iter()
            .enumerate()
            .filter(|(i, t)| !used[*i] && (**t - e).abs() <= window)
            .min_by(|a, b| (a.1 - e).abs().total_cmp(&(b.1 - e).abs()));
        match best {
            Some((i, &t)) => {
                used[i] = true;
                hits.push(Hit::Played((t - e) * ms_per_tick));
            }
            None => hits.push(Hit::Missed),
        }
    }
    let extra = used.iter().filter(|u| !**u).count();
    let deviations: Vec<f64> = hits.iter().filter_map(|h| if let Hit::Played(ms) = h { Some(*ms) } else { None }).collect();
    let (mean_ms, bias_ms) = if deviations.is_empty() {
        (0.0, 0.0)
    } else {
        let n = deviations.len() as f64;
        (deviations.iter().map(|d| d.abs()).sum::<f64>() / n, deviations.iter().sum::<f64>() / n)
    };
    let score = if expected.is_empty() { 0.0 } else { (deviations.len() as f64 - extra as f64).max(0.0) / expected.len() as f64 };
    let stars = if score >= 0.9 && mean_ms <= 50.0 {
        3
    } else if score >= 0.75 {
        2
    } else if score >= 0.5 {
        1
    } else {
        0
    };
    RhythmResult { hits, extra, score, mean_ms, bias_ms, stars }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rhythms_fill_whole_bars() {
        for r in RHYTHMS {
            assert_eq!(r.len() % (4 * PPQ), 0, "{}", r.id);
            assert!(!r.onsets().is_empty(), "{}", r.id);
        }
        let clave = RHYTHMS.iter().find(|r| r.id == "clave").unwrap();
        assert_eq!(clave.bars(), 2);
        assert_eq!(clave.onsets(), [0, 144, 288, 480, 576]);
    }

    #[test]
    fn timing_is_judged() {
        let quarters = &RHYTHMS[0];
        // 120 BPM: one tick = 60000 / (120 * 96) ms ≈ 5.2 ms.
        let exact: Vec<f64> = (0..8).map(|i| (i * PPQ) as f64).collect();
        let r = evaluate(quarters, 2, &exact, 120.0);
        assert_eq!(r.stars, 3);
        assert_eq!(r.score, 1.0);
        // Everything 10 ticks (~52 ms) late, one note missing and one extra note.
        let mut late: Vec<f64> = exact.iter().map(|t| t + 10.0).collect();
        late.remove(3);
        late.push(3.5 * PPQ as f64);
        let r = evaluate(quarters, 2, &late, 120.0);
        assert_eq!(r.hits.iter().filter(|h| **h == Hit::Missed).count(), 1);
        assert_eq!(r.extra, 1);
        assert!(r.bias_ms > 50.0 && r.bias_ms < 55.0);
        assert!((r.score - 6.0 / 8.0).abs() < 1e-9);
        assert_eq!(r.stars, 2);
    }
}
