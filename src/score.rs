//! Writes down what is played: notes struck together form one column of the staff on the
//! play page, with the chord they make.

use std::time::{Duration, Instant};

use crate::chord;

/// Notes struck within this time belong to the same column.
const TOGETHER: Duration = Duration::from_millis(90);
/// Notes held at most this long after the next ones were struck do not count as held on.
const LEGATO: Duration = Duration::from_millis(150);
/// Columns kept besides the current one; more never fit on the screen.
const MAX_PAST: usize = 32;

struct Column {
    /// The notes struck, sorted.
    notes: Vec<u8>,
    /// Everything that sounded with them, including notes held from before.
    harmony: Vec<u8>,
    /// A cat stepped on the keys; that is no chord.
    cat: bool,
    started: Instant,
    /// Length of a quarter note if there was a tempo.
    quarter: Option<Duration>,
    /// Quarter notes since the metronome was started.
    beat: Option<f32>,
    /// When notes of this column were released.
    released: Vec<(u8, Instant)>,
}

impl Column {
    fn released(&self, note: u8) -> Option<Instant> {
        self.released.iter().find(|&&(n, _)| n == note).map(|&(_, at)| at)
    }

    fn has_staff(&self, staff: usize) -> bool {
        self.notes.iter().any(|&n| staff_of(n) == staff)
    }

    /// Symbol of the chord, if it is one.
    fn chord(&self, german: bool) -> Option<String> {
        if self.cat {
            return None;
        }
        let pitch_classes = self.harmony.iter().fold(0u16, |m, &n| m | 1 << (n % 12)).count_ones();
        // Two notes may just overlap when a melody is played legato.
        let harmony = if pitch_classes >= 3 { chord::detect(&self.harmony, german) } else { None };
        harmony.or_else(|| chord::detect(&self.notes, german))
    }

    /// The chord or the name of a single note (in any number of octaves).
    fn symbol(&self, german: bool) -> String {
        self.chord(german).unwrap_or_else(|| match self.notes.first() {
            Some(&f) if self.notes.iter().all(|n| n % 12 == f % 12) => chord::note_name(f, german).to_string(),
            _ => String::new(),
        })
    }
}

/// 0 = bass, 1 = treble (from middle C).
pub fn staff_of(note: u8) -> usize {
    usize::from(note >= 60)
}

/// Note value in sixteenths (including dotted ones) for a length in quarters.
fn note_value(quarters: f32) -> u8 {
    // The closest one by ratio: an eighth is as far from a sixteenth as from a quarter.
    let distance = |v: u8| (quarters.max(0.01) * 4.0 / v as f32).ln().abs();
    [1u8, 2, 3, 4, 6, 8, 12, 16].into_iter().min_by(|&a, &b| distance(a).total_cmp(&distance(b))).unwrap()
}

/// Shows how long a note was held when there is no tempo.
#[derive(Clone, PartialEq, Debug)]
pub struct Bar {
    pub note: u8,
    /// Seconds from the start of the column, `None` while it grows.
    pub seconds: Option<f32>,
    /// Struck in an earlier column.
    pub before: bool,
    /// Held on into the next column.
    pub through: bool,
}

/// A written column: its notes and the text above it.
#[derive(Clone, PartialEq, Debug)]
pub struct Written {
    pub notes: Vec<u8>,
    pub symbol: String,
    /// The symbol is a chord that differs from the one before.
    pub new_chord: bool,
    /// Quarter notes since the metronome was started.
    pub beat: Option<f32>,
    /// Note values in sixteenths per staff; `None` without a tempo or while notes are held.
    pub values: [Option<u8>; 2],
    pub bars: Vec<Bar>,
    /// Seconds the bars need.
    pub span: f32,
}

#[derive(Default)]
pub struct Score {
    columns: Vec<Column>,
    sounding: Vec<u8>,
    started: Option<Instant>,
}

impl Score {
    /// Takes the notes held now and the length of a quarter note if there is a tempo; returns
    /// true if a new column was started.
    pub fn update(&mut self, sounding: &[u8], now: Instant, quarter: Option<Duration>) -> bool {
        let struck: Vec<u8> = sounding.iter().copied().filter(|n| !self.sounding.contains(n)).collect();
        for c in &mut self.columns {
            let ended = self.sounding.iter().filter(|n| !sounding.contains(n) && c.notes.contains(n));
            for &n in ended {
                if c.released.iter().all(|&(r, _)| r != n) {
                    c.released.push((n, now));
                }
            }
        }
        self.sounding = sounding.to_vec();
        if struck.is_empty() {
            return false;
        }
        let together = self.started.is_some_and(|t| now.duration_since(t) < TOGETHER);
        let column = match self.columns.last_mut() {
            Some(c) if together && struck.iter().all(|n| !c.notes.contains(n)) => c,
            _ => {
                self.started = Some(now);
                if self.columns.len() > MAX_PAST {
                    self.columns.remove(0);
                }
                self.columns.push(Column {
                    notes: Vec::new(),
                    harmony: Vec::new(),
                    cat: false,
                    started: now,
                    quarter,
                    beat: None,
                    released: Vec::new(),
                });
                self.columns.last_mut().unwrap()
            }
        };
        let new = column.notes.is_empty();
        column.notes.extend(struck);
        column.notes.sort_unstable();
        column.harmony = column.notes.iter().chain(sounding).copied().collect();
        column.harmony.sort_unstable();
        column.harmony.dedup();
        column.cat |= chord::detect_cat(sounding).is_some();
        new
    }

    /// Puts the current column at this position (in quarter notes) of the metronome.
    pub fn place(&mut self, beat: Option<f32>) {
        if let Some(c) = self.columns.last_mut() {
            c.beat = beat;
        }
    }

    /// Follows the held notes without writing them down (other pages).
    pub fn skip(&mut self, sounding: &[u8]) {
        self.sounding = sounding.to_vec();
        self.started = None;
    }

    /// Forgets everything written; notes still held are not written again.
    pub fn clear(&mut self) {
        self.columns.clear();
        self.started = None;
    }

    /// Seconds since the current column was struck.
    pub fn elapsed(&self, now: Instant) -> f32 {
        self.columns.last().map_or(0.0, |c| now.duration_since(c.started).as_secs_f32())
    }

    /// True while notes are held, so what is written may still change.
    pub fn held(&self) -> bool {
        !self.sounding.is_empty()
    }

    fn write(&self, i: usize, symbol: String, new_chord: bool, now: Instant) -> Written {
        let c = &self.columns[i];
        let next = self.columns.get(i + 1).map(|n| n.started);
        let bars = self.bars(i, next, now);
        let until_next = next.map_or(0.0, |n| n.duration_since(c.started).as_secs_f32());
        let span = bars.iter().map(|b| if b.through { until_next } else { b.seconds.unwrap_or(0.0) }).fold(0.0, f32::max);
        Written {
            notes: c.notes.clone(),
            symbol,
            new_chord,
            beat: c.beat,
            values: [self.value(i, 0), self.value(i, 1)],
            bars,
            span,
        }
    }

    /// Value of the notes of a column on one staff.
    fn value(&self, i: usize, staff: usize) -> Option<u8> {
        let c = &self.columns[i];
        let quarter = c.quarter?.as_secs_f32();
        let mut end = None;
        for &n in c.notes.iter().filter(|&&n| staff_of(n) == staff) {
            end = end.max(Some(c.released(n)?));
        }
        let held = end?.duration_since(c.started).as_secs_f32();
        // Keys are released a bit before or after the next note of the same hand is struck.
        let next = self.columns[i + 1..].iter().find(|n| n.has_staff(staff));
        let to_next = next.map(|n| n.started.duration_since(c.started).as_secs_f32());
        let length = to_next.filter(|t| (0.6..=1.4).contains(&(held / t))).unwrap_or(held);
        Some(note_value(length / quarter))
    }

    fn bars(&self, i: usize, next: Option<Instant>, now: Instant) -> Vec<Bar> {
        let start = self.columns[i].started;
        let mut bars = Vec::new();
        for (j, c) in self.columns[..=i].iter().enumerate().filter(|(_, c)| c.quarter.is_none()) {
            for &note in &c.notes {
                let released = c.released(note);
                let held_past = |t: Instant| released.unwrap_or(now) > t + LEGATO;
                let before = j < i;
                if before && !held_past(start) {
                    continue;
                }
                let through = next.is_some_and(held_past);
                let end = released.into_iter().chain(next).min();
                let seconds = end.map(|e| e.duration_since(start).as_secs_f32());
                bars.push(Bar { note, seconds, before, through });
            }
        }
        bars
    }

    /// The column played last.
    pub fn current(&self, german: bool, now: Instant) -> Option<Written> {
        let (c, before) = self.columns.split_last()?;
        let chord = c.chord(german);
        let new_chord = chord.is_some() && chord != before.iter().rev().find_map(|c| c.chord(german));
        Some(self.write(before.len(), c.symbol(german), new_chord, now))
    }

    /// The columns before it, oldest first. A chord is only named where it changes.
    pub fn past(&self, german: bool, now: Instant) -> Vec<Written> {
        let mut last = None;
        (0..self.columns.len().saturating_sub(1))
            .map(|i| {
                let chord = self.columns[i].chord(german);
                let new_chord = chord.is_some() && chord != last;
                let symbol = if new_chord { chord.clone().unwrap_or_default() } else { String::new() };
                if chord.is_some() {
                    last = chord;
                }
                self.write(i, symbol, new_chord, now)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(score: &mut Score, steps: &[(u64, &[u8])]) {
        let start = Instant::now();
        for (ms, notes) in steps {
            score.update(notes, start + Duration::from_millis(*ms), None);
        }
    }

    fn past(score: &Score) -> Vec<(Vec<u8>, String)> {
        score.past(false, Instant::now()).into_iter().map(|w| (w.notes, w.symbol)).collect()
    }

    #[test]
    fn chord_struck_unevenly_is_one_column_and_stays_after_release() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (20, &[60, 67]), (40, &[60, 64, 67]), (500, &[60, 67]), (520, &[])]);
        assert!(s.past(false, Instant::now()).is_empty());
        let now = s.current(false, Instant::now()).unwrap();
        assert_eq!((&now.notes[..], now.symbol.as_str()), (&[60u8, 64, 67][..], "C"));
    }

    #[test]
    fn cat_is_not_a_chord() {
        let mut s = Score::default();
        // Would be Dm11/C.
        play(&mut s, &[(0, &[60, 62, 64]), (20, &[60, 62, 64, 65, 67]), (500, &[])]);
        assert_eq!(s.current(false, Instant::now()).unwrap().symbol, "");
    }

    #[test]
    fn legato_melody_is_written_note_by_note() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (300, &[60, 67]), (330, &[67]), (600, &[67, 69])]);
        assert_eq!(past(&s), [(vec![60], String::new()), (vec![67], String::new())]);
        assert_eq!(s.current(false, Instant::now()).unwrap().symbol, "A");
    }

    #[test]
    fn repeated_chord_is_named_once() {
        let mut s = Score::default();
        let c: &[u8] = &[60, 64, 67];
        play(&mut s, &[(0, c), (200, &[]), (400, c), (600, &[]), (800, &[62, 65, 69])]);
        let names: Vec<String> = past(&s).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["C", ""]);
        assert_eq!(s.current(false, Instant::now()).unwrap().symbol, "Dm");
    }

    #[test]
    fn current_chord_is_new_only_when_it_changes() {
        let mut s = Score::default();
        let c: &[u8] = &[60, 64, 67];
        let mut new_chord = |ms, notes: &[u8]| {
            play(&mut s, &[(ms, notes)]);
            s.place(Some(ms as f32));
            let now = s.current(false, Instant::now()).unwrap();
            assert_eq!(now.beat, Some(ms as f32));
            now.new_chord
        };
        assert!(new_chord(0, c));
        // A single note in between has a name, but is no chord.
        assert!(!new_chord(500, &[72]));
        assert!(!new_chord(1000, c));
        assert!(new_chord(1500, &[62, 65, 69]));
    }

    #[test]
    fn cleared_score_is_empty_and_ignores_held_notes() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (300, &[62])]);
        s.clear();
        play(&mut s, &[(400, &[62])]);
        assert!(s.current(false, Instant::now()).is_none() && s.past(false, Instant::now()).is_empty());
        play(&mut s, &[(500, &[62, 64])]);
        assert_eq!(s.current(false, Instant::now()).unwrap().notes, [64]);
    }

    fn written(steps: &[(u64, &[u8])], quarter_ms: Option<u64>, now_ms: u64) -> Vec<Written> {
        let (mut s, start) = (Score::default(), Instant::now());
        for (ms, notes) in steps {
            s.update(notes, start + Duration::from_millis(*ms), quarter_ms.map(Duration::from_millis));
        }
        let now = start + Duration::from_millis(now_ms);
        let mut all = s.past(false, now);
        all.extend(s.current(false, now));
        all
    }

    #[test]
    fn note_values_follow_the_tempo() {
        // Detached and overlapping quarters, two eighths and a half note above a held whole note.
        let steps: &[(u64, &[u8])] = &[
            (0, &[48, 60]), (380, &[48]), (500, &[48, 62]), (1000, &[48, 62, 64]), (1050, &[48, 64]), (1240, &[48]),
            (1250, &[48, 65]), (1480, &[48]), (1500, &[48, 67]), (1950, &[67]), (2480, &[]),
        ];
        let values: Vec<_> = written(steps, Some(500), 3000).into_iter().map(|w| w.values).collect();
        assert_eq!(values, [[Some(16), Some(4)], [None, Some(4)], [None, Some(2)], [None, Some(2)], [None, Some(8)]]);
        // Plain heads while the notes are held.
        assert_eq!(written(&steps[..1], Some(500), 300)[0].values, [None, None]);
        assert!(written(steps, Some(500), 3000).iter().all(|w| w.bars.is_empty()));
    }

    #[test]
    fn bars_of_held_notes_run_through_later_columns() {
        let bar = |note, seconds, before, through| Bar { note, seconds, before, through };
        let w = written(&[(0, &[48, 60]), (500, &[48]), (1000, &[48, 62])], None, 1500);
        assert_eq!(w[0].bars, [bar(48, Some(1.0), false, true), bar(60, Some(0.5), false, false)]);
        assert_eq!(w[1].bars, [bar(48, None, true, false), bar(62, None, false, false)]);
        // A slight overlap is just legato.
        let w = written(&[(0, &[60]), (1000, &[60, 62]), (1050, &[62])], None, 1500);
        assert_eq!(w[0].bars, [bar(60, Some(1.0), false, false)]);
        assert_eq!(w[1].bars, [bar(62, None, false, false)]);
    }

    #[test]
    fn held_arpeggio_gets_its_chord_and_length_is_limited() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (200, &[60, 64]), (400, &[60, 64, 67])]);
        let now = s.current(false, Instant::now()).unwrap();
        assert_eq!((&now.notes[..], now.symbol.as_str()), (&[67u8][..], "C"));
        for i in 0..100u64 {
            play(&mut s, &[(1000 + i * 400, &[]), (1200 + i * 400, &[60])]);
        }
        assert_eq!(s.past(false, Instant::now()).len(), MAX_PAST);
    }
}
