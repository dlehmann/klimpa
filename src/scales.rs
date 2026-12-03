//! Scale trainer: scales with their standard fingering for both hands, the sequence of a
//! run up and down one octave and the evaluation of evenness and tempo.

/// A scale with its standard one-octave fingering.
pub struct Scale {
    /// Stable key in the saved state.
    pub id: &'static str,
    /// Note names (English spelling, e.g. "F#", "Bb"), starting with the tonic.
    pub notes: [&'static str; 7],
    pub minor: bool,
    /// Fingers of the right hand for the eight notes going up (1 = thumb).
    pub rh: [u8; 8],
    /// Fingers of the left hand for the eight notes going up.
    pub lh: [u8; 8],
    /// 0 = first steps, 1 = sharp keys, 2 = flat keys.
    pub group: u8,
}

const RH_C: [u8; 8] = [1, 2, 3, 1, 2, 3, 4, 5];
const LH_C: [u8; 8] = [5, 4, 3, 2, 1, 3, 2, 1];
const LH_FLAT: [u8; 8] = [3, 2, 1, 4, 3, 2, 1, 3];

pub const SCALES: &[Scale] = &[
    Scale { id: "C", notes: ["C", "D", "E", "F", "G", "A", "B"], minor: false, rh: RH_C, lh: LH_C, group: 0 },
    Scale { id: "G", notes: ["G", "A", "B", "C", "D", "E", "F#"], minor: false, rh: RH_C, lh: LH_C, group: 0 },
    Scale { id: "F", notes: ["F", "G", "A", "Bb", "C", "D", "E"], minor: false, rh: [1, 2, 3, 4, 1, 2, 3, 4], lh: LH_C, group: 0 },
    Scale { id: "a", notes: ["A", "B", "C", "D", "E", "F", "G"], minor: true, rh: RH_C, lh: LH_C, group: 0 },
    Scale { id: "e", notes: ["E", "F#", "G", "A", "B", "C", "D"], minor: true, rh: RH_C, lh: LH_C, group: 0 },
    Scale { id: "d", notes: ["D", "E", "F", "G", "A", "Bb", "C"], minor: true, rh: RH_C, lh: LH_C, group: 0 },
    Scale { id: "D", notes: ["D", "E", "F#", "G", "A", "B", "C#"], minor: false, rh: RH_C, lh: LH_C, group: 1 },
    Scale { id: "A", notes: ["A", "B", "C#", "D", "E", "F#", "G#"], minor: false, rh: RH_C, lh: LH_C, group: 1 },
    Scale { id: "E", notes: ["E", "F#", "G#", "A", "B", "C#", "D#"], minor: false, rh: RH_C, lh: LH_C, group: 1 },
    Scale { id: "B", notes: ["B", "C#", "D#", "E", "F#", "G#", "A#"], minor: false, rh: RH_C, lh: [4, 3, 2, 1, 4, 3, 2, 1], group: 1 },
    Scale { id: "F#", notes: ["F#", "G#", "A#", "B", "C#", "D#", "E#"], minor: false, rh: [2, 3, 4, 1, 2, 3, 1, 2], lh: [4, 3, 2, 1, 3, 2, 1, 4], group: 1 },
    Scale { id: "Bb", notes: ["Bb", "C", "D", "Eb", "F", "G", "A"], minor: false, rh: [2, 1, 2, 3, 1, 2, 3, 4], lh: LH_FLAT, group: 2 },
    Scale { id: "Eb", notes: ["Eb", "F", "G", "Ab", "Bb", "C", "D"], minor: false, rh: [3, 1, 2, 3, 4, 1, 2, 3], lh: LH_FLAT, group: 2 },
    Scale { id: "Ab", notes: ["Ab", "Bb", "C", "Db", "Eb", "F", "G"], minor: false, rh: [3, 4, 1, 2, 3, 1, 2, 3], lh: LH_FLAT, group: 2 },
    Scale { id: "Db", notes: ["Db", "Eb", "F", "Gb", "Ab", "Bb", "C"], minor: false, rh: [2, 3, 1, 2, 3, 4, 1, 2], lh: LH_FLAT, group: 2 },
];

/// Pitch class of a note name like "C", "F#" or "Bb" (also "E#", "Cb").
pub fn pitch_class(name: &str) -> u8 {
    let mut chars = name.chars();
    let base: i32 = match chars.next() {
        Some('C') => 0,
        Some('D') => 2,
        Some('E') => 4,
        Some('F') => 5,
        Some('G') => 7,
        Some('A') => 9,
        Some('B') => 11,
        _ => 0,
    };
    let shift: i32 = chars.map(|c| if c == '#' { 1 } else if c == 'b' { -1 } else { 0 }).sum();
    (base + shift).rem_euclid(12) as u8
}

/// Note name in the chosen spelling: German uses H/B and -is/-es ("Fis", "Es", "As").
pub fn note_label(name: &str, german: bool) -> String {
    if !german {
        return name.replace('#', "♯").replace('b', "♭");
    }
    match name {
        "B" => "H".into(),
        "Bb" => "B".into(),
        "Eb" => "Es".into(),
        "Ab" => "As".into(),
        _ => {
            let letter = &name[..1];
            if let Some(rest) = name.strip_prefix(letter) {
                match rest {
                    "#" => format!("{letter}is"),
                    "b" => format!("{letter}es"),
                    _ => letter.to_string(),
                }
            } else {
                name.to_string()
            }
        }
    }
}

impl Scale {
    /// Name of the first note; lowercase for minor scales in German.
    pub fn tonic(&self, german: bool) -> String {
        let tonic = note_label(self.notes[0], german);
        if german && self.minor { tonic.to_lowercase() } else { tonic }
    }

    /// Display name, e.g. "Fis-Dur", "a-Moll", "F♯ major".
    pub fn name(&self, german: bool) -> String {
        let tonic = self.tonic(german);
        match (german, self.minor) {
            (true, true) => format!("{tonic}-Moll"),
            (true, false) => format!("{tonic}-Dur"),
            (false, true) => format!("{tonic} minor"),
            (false, false) => format!("{tonic} major"),
        }
    }

    /// The run up and down one octave: (MIDI note, note name, finger) for 15 notes. The
    /// right hand starts in the octave above middle C, the left hand an octave lower.
    pub fn run(&self, right: bool) -> Vec<(u8, &'static str, u8)> {
        let tonic = pitch_class(self.notes[0]);
        let start = if right { 60 } else { 48 } + tonic;
        let fingers = if right { self.rh } else { self.lh };
        let up: Vec<(u8, &'static str, u8)> = (0..8)
            .map(|d| {
                let name = self.notes[d % 7];
                let offset = if d == 7 { 12 } else { (pitch_class(name) + 12 - tonic) % 12 };
                (start + offset, name, fingers[d])
            })
            .collect();
        up.iter().chain(up.iter().rev().skip(1)).copied().collect()
    }
}

/// For each step from one note of the run to the next: does the hand pass the thumb under
/// (or a finger over the thumb)? Without a crossing the fingers move on in the direction of
/// the run.
pub fn crossings(run: &[(u8, &str, u8)], right: bool) -> Vec<bool> {
    run.windows(2)
        .map(|w| {
            let up = w[1].0 > w[0].0;
            // Fingers count up in the playing direction for the right hand going up and the
            // left hand going down.
            let natural: i32 = if up == right { 1 } else { -1 };
            (w[1].2 as i32 - w[0].2 as i32) * natural < 0
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunResult {
    pub mistakes: u32,
    /// Time from the first to the last note.
    pub seconds: f64,
    pub notes_per_minute: f64,
    /// 1 = perfectly even; 1 minus the coefficient of variation of the note distances.
    pub evenness: f64,
    /// Distance of each note to the next, relative to the mean distance.
    pub ratios: Vec<f64>,
    /// Steps with a thumb crossing took clearly longer than the others.
    pub slow_crossings: bool,
    pub stars: u8,
}

/// Evaluates a run from the times (seconds) of the correctly played notes.
pub fn evaluate(onsets: &[f64], crossing: &[bool], mistakes: u32) -> RunResult {
    let gaps: Vec<f64> = onsets.windows(2).map(|w| (w[1] - w[0]).max(0.0)).collect();
    let mean = if gaps.is_empty() { 0.0 } else { gaps.iter().sum::<f64>() / gaps.len() as f64 };
    let evenness = if mean > 0.0 {
        let var = gaps.iter().map(|g| (g - mean).powi(2)).sum::<f64>() / gaps.len() as f64;
        (1.0 - var.sqrt() / mean).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let avg = |want: bool| {
        let v: Vec<f64> = gaps.iter().zip(crossing).filter(|(_, c)| **c == want).map(|(g, _)| *g).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    let slow_crossings = matches!((avg(true), avg(false)), (Some(c), Some(o)) if c > o * 1.25);
    let seconds = match (onsets.first(), onsets.last()) {
        (Some(a), Some(b)) => b - a,
        _ => 0.0,
    };
    let stars = if mistakes == 0 && evenness >= 0.85 {
        3
    } else if mistakes <= 2 && evenness >= 0.7 {
        2
    } else {
        1
    };
    RunResult {
        mistakes,
        seconds,
        notes_per_minute: if mean > 0.0 { 60.0 / mean } else { 0.0 },
        evenness,
        ratios: gaps.iter().map(|g| if mean > 0.0 { g / mean } else { 1.0 }).collect(),
        slow_crossings,
        stars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_complete_and_spelled_right() {
        for s in SCALES {
            // Seven different letters, one per degree.
            let mut letters: Vec<char> = s.notes.iter().map(|n| n.chars().next().unwrap()).collect();
            letters.sort_unstable();
            letters.dedup();
            assert_eq!(letters.len(), 7, "{}", s.id);
            // Major: W W H W W W H, natural minor: W H W W H W W.
            let steps: Vec<u8> = (0..7).map(|i| (pitch_class(s.notes[(i + 1) % 7]) + 12 - pitch_class(s.notes[i])) % 12).collect();
            let want: [u8; 7] = if s.minor { [2, 1, 2, 2, 1, 2, 2] } else { [2, 2, 1, 2, 2, 2, 1] };
            assert_eq!(steps, want, "{}", s.id);
            // Every fingering uses the thumb.
            assert!(s.rh.contains(&1) && s.lh.contains(&1), "{}", s.id);
        }
    }

    #[test]
    fn run_and_crossings() {
        let c = &SCALES[0];
        let run = c.run(true);
        assert_eq!(run.len(), 15);
        let notes: Vec<u8> = run.iter().map(|r| r.0).collect();
        assert_eq!(notes, [60, 62, 64, 65, 67, 69, 71, 72, 71, 69, 67, 65, 64, 62, 60]);
        // Right hand in C: thumb under after E going up, third finger over going down.
        let cross = crossings(&run, true);
        let at: Vec<usize> = cross.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
        assert_eq!(at, [2, 11]);
        // Left hand in C: third finger over after G going up, thumb under going down.
        let run = c.run(false);
        assert_eq!(run[0].0, 48);
        let cross = crossings(&run, false);
        let at: Vec<usize> = cross.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| i).collect();
        assert_eq!(at, [4, 9]);
    }

    #[test]
    fn evenness() {
        let even: Vec<f64> = (0..15).map(|i| i as f64 * 0.4).collect();
        let cross = vec![false; 14];
        let r = evaluate(&even, &cross, 0);
        assert!(r.evenness > 0.99);
        assert_eq!(r.stars, 3);
        assert!((r.notes_per_minute - 150.0).abs() < 0.01);
        // A long pause at the crossing.
        let mut uneven = even.clone();
        for t in uneven.iter_mut().skip(3) {
            *t += 0.4;
        }
        let mut cross = vec![false; 14];
        cross[2] = true;
        let r = evaluate(&uneven, &cross, 1);
        assert!(r.slow_crossings);
        assert!(r.evenness < 0.85);
    }

    #[test]
    fn labels() {
        assert_eq!(note_label("F#", true), "Fis");
        assert_eq!(note_label("Bb", true), "B");
        assert_eq!(note_label("B", true), "H");
        assert_eq!(note_label("Eb", true), "Es");
        assert_eq!(note_label("E#", true), "Eis");
        assert_eq!(SCALES.iter().find(|s| s.id == "F#").unwrap().name(true), "Fis-Dur");
        assert_eq!(SCALES[3].name(true), "a-Moll");
    }
}
