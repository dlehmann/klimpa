//! Chord recognition from a set of MIDI notes.

use crate::i18n::tr;

const ENGLISH: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
const GERMAN: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B", "H"];

/// (intervals from root, symbol suffix). Order = preference when several match.
const TEMPLATES: &[(&[u8], &str)] = &[
    (&[0, 4, 7], ""),
    (&[0, 3, 7], "m"),
    (&[0, 4, 7, 10], "7"),
    (&[0, 4, 7, 11], "maj7"),
    (&[0, 3, 7, 10], "m7"),
    (&[0, 5, 7], "sus4"),
    (&[0, 2, 7], "sus2"),
    (&[0, 3, 6], "dim"),
    (&[0, 4, 8], "aug"),
    (&[0, 4, 7, 9], "6"),
    (&[0, 3, 7, 9], "m6"),
    (&[0, 3, 6, 10], "m7♭5"),
    (&[0, 3, 6, 9], "dim7"),
    (&[0, 3, 7, 11], "m(maj7)"),
    (&[0, 5, 7, 10], "7sus4"),
    (&[0, 4, 8, 10], "7♯5"),
    (&[0, 2, 4, 7], "add9"),
    (&[0, 2, 3, 7], "m(add9)"),
    (&[0, 2, 4, 7, 10], "9"),
    (&[0, 2, 4, 7, 11], "maj9"),
    (&[0, 2, 3, 7, 10], "m9"),
    (&[0, 2, 4, 7, 9], "6/9"),
    (&[0, 1, 4, 7, 10], "7♭9"),
    (&[0, 3, 4, 7, 10], "7♯9"),
    (&[0, 2, 4, 5, 7, 10], "11"),
    (&[0, 2, 3, 5, 7, 10], "m11"),
    (&[0, 2, 4, 7, 9, 10], "13"),
    (&[0, 7], "5"),
];

pub fn note_name(pitch_class: u8, german: bool) -> &'static str {
    let names = if german { &GERMAN } else { &ENGLISH };
    names[(pitch_class % 12) as usize]
}

fn mask(intervals: &[u8]) -> u16 {
    intervals.iter().fold(0, |m, &i| m | 1 << i)
}

/// Returns the chord symbol, e.g. "Cmaj7" or "Am/C", or `None` if nothing matches.
pub fn detect(notes: &[u8], german: bool) -> Option<String> {
    let bass = *notes.iter().min()? % 12;
    let pcs: u16 = notes.iter().fold(0, |m, &n| m | 1 << (n % 12));
    if pcs.count_ones() < 2 {
        return None;
    }

    // (score, root, suffix)
    let mut best: Option<(i32, u8, &str)> = None;
    for root in 0..12u8 {
        if pcs & (1 << root) == 0 {
            continue;
        }
        // Rotate so that the root becomes interval 0.
        let rel = ((pcs >> root) | (pcs << (12 - root))) & 0xfff;
        for (prio, (intervals, suffix)) in TEMPLATES.iter().enumerate() {
            let full = mask(intervals);
            // Allow the fifth to be omitted in chords with four or more notes.
            let no_fifth = full & !(1 << 7);
            let (matched, omitted) = if rel == full {
                (true, false)
            } else if intervals.len() >= 4 && intervals.contains(&7) && rel == no_fifth {
                (true, true)
            } else {
                (false, false)
            };
            if !matched {
                continue;
            }
            let score = 100 - prio as i32 + if root == bass { 50 } else { 0 } - if omitted { 20 } else { 0 };
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, root, suffix));
            }
        }
    }

    best.map(|(_, root, suffix)| {
        let mut name = format!("{}{}", note_name(root, german), suffix);
        if root != bass {
            name.push('/');
            name.push_str(note_name(bass, german));
        }
        name
    })
}

/// Keys next to each other that only a cat presses at once.
const CAT_KEYS: usize = 5;

/// The middle of a cluster of neighbouring keys (sorted notes) if it looks like a cat on the keyboard.
pub fn detect_cat(notes: &[u8]) -> Option<u8> {
    notes.chunk_by(|a, b| b - a <= 2).find(|run| run.len() >= CAT_KEYS).map(|run| run[run.len() / 2])
}

/// Shown instead of a chord symbol.
pub fn cat_name() -> String {
    tr("Cat", "Katze")
}

/// Splits a chord symbol into its root and the rest: "F♯m7/A" -> ("F♯", "m7/A").
pub fn split_symbol(symbol: &str) -> (&str, &str) {
    if symbol == cat_name() {
        return (symbol, "");
    }
    let accidental = |c: char| c == '♯' || c == '♭';
    let end = symbol.char_indices().skip(1).find(|&(_, c)| !accidental(c)).map_or(symbol.len(), |(i, _)| i);
    symbol.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_parts() {
        assert_eq!(split_symbol("F♯m7♭5/A"), ("F♯", "m7♭5/A"));
        assert_eq!(split_symbol("Cmaj7"), ("C", "maj7"));
        assert_eq!(split_symbol("E♭"), ("E♭", ""));
        assert_eq!(split_symbol(""), ("", ""));
    }

    #[test]
    fn cats() {
        assert_eq!(detect_cat(&[60, 62, 64, 65, 67]), Some(64));
        assert_eq!(detect_cat(&[36, 60, 61, 62, 63, 64, 65]), Some(63));
        // Four neighbours and ordinary chords are played by people.
        assert_eq!(detect_cat(&[60, 62, 64, 65]), None);
        assert_eq!(detect_cat(&[36, 48, 60, 62, 64, 67, 70]), None);
        assert_eq!(detect_cat(&[]), None);
        let name = cat_name();
        assert_eq!(split_symbol(&name), (name.as_str(), ""));
    }

    #[test]
    fn basic_chords() {
        assert_eq!(detect(&[60, 64, 67], false).as_deref(), Some("C"));
        assert_eq!(detect(&[57, 60, 64], false).as_deref(), Some("Am"));
        assert_eq!(detect(&[60, 64, 67, 71], false).as_deref(), Some("Cmaj7"));
        assert_eq!(detect(&[55, 59, 62, 65], false).as_deref(), Some("G7"));
        assert_eq!(detect(&[62, 65, 69, 72], false).as_deref(), Some("Dm7"));
    }

    #[test]
    fn inversions_and_names() {
        assert_eq!(detect(&[64, 67, 72], false).as_deref(), Some("C/E"));
        assert_eq!(detect(&[59, 62, 66], true).as_deref(), Some("Hm"));
        assert_eq!(detect(&[58, 62, 65], true).as_deref(), Some("B"));
        assert_eq!(detect(&[60], false), None);
    }

    #[test]
    fn rootless_fifth() {
        // C E B♭ (no G) is still C7.
        assert_eq!(detect(&[48, 64, 70], false).as_deref(), Some("C7"));
    }
}
