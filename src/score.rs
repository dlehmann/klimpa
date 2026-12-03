//! Writes down what is played: notes struck together form one column of the staff on the
//! play page, with the chord they make.

use std::time::{Duration, Instant};

use crate::chord;

/// Notes struck within this time belong to the same column.
const TOGETHER: Duration = Duration::from_millis(90);
/// Columns kept besides the current one; more never fit on the screen.
const MAX_PAST: usize = 24;

struct Column {
    /// The notes struck, sorted.
    notes: Vec<u8>,
    /// Everything that sounded with them, including notes held from before.
    harmony: Vec<u8>,
}

impl Column {
    /// Symbol of the chord, if it is one.
    fn chord(&self, german: bool) -> Option<String> {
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

/// A written column: its notes and the text above it.
pub struct Written<'a> {
    pub notes: &'a [u8],
    pub symbol: String,
}

#[derive(Default)]
pub struct Score {
    columns: Vec<Column>,
    sounding: Vec<u8>,
    started: Option<Instant>,
}

impl Score {
    /// Takes the notes held now; returns true if a new column was started.
    pub fn update(&mut self, sounding: &[u8], now: Instant) -> bool {
        let struck: Vec<u8> = sounding.iter().copied().filter(|n| !self.sounding.contains(n)).collect();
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
                self.columns.push(Column { notes: Vec::new(), harmony: Vec::new() });
                self.columns.last_mut().unwrap()
            }
        };
        let new = column.notes.is_empty();
        column.notes.extend(struck);
        column.notes.sort_unstable();
        column.harmony = column.notes.iter().chain(sounding).copied().collect();
        column.harmony.sort_unstable();
        column.harmony.dedup();
        new
    }

    /// Follows the held notes without writing them down (other pages).
    pub fn skip(&mut self, sounding: &[u8]) {
        self.sounding = sounding.to_vec();
        self.started = None;
    }

    /// The column played last.
    pub fn current(&self, german: bool) -> Option<Written<'_>> {
        self.columns.last().map(|c| Written { notes: &c.notes, symbol: c.symbol(german) })
    }

    /// The columns before it, oldest first. A chord is only named where it changes.
    pub fn past(&self, german: bool) -> Vec<Written<'_>> {
        let mut last = None;
        self.columns[..self.columns.len().saturating_sub(1)]
            .iter()
            .map(|c| {
                let chord = c.chord(german);
                let symbol = if chord == last { String::new() } else { chord.clone().unwrap_or_default() };
                if chord.is_some() {
                    last = chord;
                }
                Written { notes: &c.notes, symbol }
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
            score.update(notes, start + Duration::from_millis(*ms));
        }
    }

    fn past(score: &Score) -> Vec<(Vec<u8>, String)> {
        score.past(false).into_iter().map(|w| (w.notes.to_vec(), w.symbol)).collect()
    }

    #[test]
    fn chord_struck_unevenly_is_one_column_and_stays_after_release() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (20, &[60, 67]), (40, &[60, 64, 67]), (500, &[60, 67]), (520, &[])]);
        assert!(s.past(false).is_empty());
        let now = s.current(false).unwrap();
        assert_eq!((now.notes, now.symbol.as_str()), (&[60u8, 64, 67][..], "C"));
    }

    #[test]
    fn legato_melody_is_written_note_by_note() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (300, &[60, 67]), (330, &[67]), (600, &[67, 69])]);
        assert_eq!(past(&s), [(vec![60], String::new()), (vec![67], String::new())]);
        assert_eq!(s.current(false).unwrap().symbol, "A");
    }

    #[test]
    fn repeated_chord_is_named_once() {
        let mut s = Score::default();
        let c: &[u8] = &[60, 64, 67];
        play(&mut s, &[(0, c), (200, &[]), (400, c), (600, &[]), (800, &[62, 65, 69])]);
        let names: Vec<String> = past(&s).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["C", ""]);
        assert_eq!(s.current(false).unwrap().symbol, "Dm");
    }

    #[test]
    fn held_arpeggio_gets_its_chord_and_length_is_limited() {
        let mut s = Score::default();
        play(&mut s, &[(0, &[60]), (200, &[60, 64]), (400, &[60, 64, 67])]);
        let now = s.current(false).unwrap();
        assert_eq!((now.notes, now.symbol.as_str()), (&[67u8][..], "C"));
        for i in 0..100u64 {
            play(&mut s, &[(1000 + i * 400, &[]), (1200 + i * 400, &[60])]);
        }
        assert_eq!(s.past(false).len(), MAX_PAST);
    }
}
