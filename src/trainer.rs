//! Chord trainer: levels from the chords everybody needs to rarer ones, chord spelling,
//! checking what is played, hint voicings with fingering and the round logic.

use Quality::*;

/// Chord types used by the trainer: (semitones, letter steps) from the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Major,
    Minor,
    Dom7,
    Maj7,
    Min7,
    Sus4,
    Sus2,
    Add9,
    Six,
    Dim,
    Aug,
    HalfDim,
    Dim7,
}

impl Quality {
    fn tones(self) -> &'static [(u8, u8)] {
        match self {
            Major => &[(0, 0), (4, 2), (7, 4)],
            Minor => &[(0, 0), (3, 2), (7, 4)],
            Dom7 => &[(0, 0), (4, 2), (7, 4), (10, 6)],
            Maj7 => &[(0, 0), (4, 2), (7, 4), (11, 6)],
            Min7 => &[(0, 0), (3, 2), (7, 4), (10, 6)],
            Sus4 => &[(0, 0), (5, 3), (7, 4)],
            Sus2 => &[(0, 0), (2, 1), (7, 4)],
            Add9 => &[(0, 0), (2, 1), (4, 2), (7, 4)],
            Six => &[(0, 0), (4, 2), (7, 4), (9, 5)],
            Dim => &[(0, 0), (3, 2), (6, 4)],
            Aug => &[(0, 0), (4, 2), (8, 4)],
            HalfDim => &[(0, 0), (3, 2), (6, 4), (10, 6)],
            Dim7 => &[(0, 0), (3, 2), (6, 4), (9, 6)],
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Major => "",
            Minor => "m",
            Dom7 => "7",
            Maj7 => "maj7",
            Min7 => "m7",
            Sus4 => "sus4",
            Sus2 => "sus2",
            Add9 => "add9",
            Six => "6",
            Dim => "dim",
            Aug => "aug",
            HalfDim => "m7♭5",
            Dim7 => "dim7",
        }
    }

    /// Spoken name of the chord type: (English, German).
    fn description(self) -> (&'static str, &'static str) {
        match self {
            Major => ("major", "Dur"),
            Minor => ("minor", "Moll"),
            Dom7 => ("dominant seventh", "Septakkord"),
            Maj7 => ("major seventh", "großer Septakkord"),
            Min7 => ("minor seventh", "Moll-Septakkord"),
            Sus4 => ("suspended fourth", "Quartvorhalt"),
            Sus2 => ("suspended second", "Sekundvorhalt"),
            Add9 => ("added ninth", "mit None"),
            Six => ("sixth", "Sextakkord"),
            Dim => ("diminished", "vermindert"),
            Aug => ("augmented", "übermäßig"),
            HalfDim => ("half-diminished", "halbvermindert"),
            Dim7 => ("diminished seventh", "verminderter Septakkord"),
        }
    }
}

const LETTERS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
const NATURAL: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];

/// A spelled note: letter index (C = 0) and accidental (-1 = flat, +1 = sharp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spelled {
    pub letter: u8,
    pub accidental: i8,
}

impl Spelled {
    pub fn pitch_class(self) -> u8 {
        (NATURAL[self.letter as usize] as i8 + self.accidental).rem_euclid(12) as u8
    }

    /// Note name; German uses H for B and B for B♭.
    pub fn name(self, german: bool) -> String {
        let letter = LETTERS[self.letter as usize];
        if german && self.letter == 6 {
            return match self.accidental {
                0 => "H".into(),
                -1 => "B".into(),
                a => format!("H{}", accidental(a)),
            };
        }
        format!("{letter}{}", accidental(self.accidental))
    }
}

fn accidental(a: i8) -> &'static str {
    match a {
        -2 => "𝄫",
        -1 => "♭",
        1 => "♯",
        2 => "𝄪",
        _ => "",
    }
}

/// A chord to play: root, type and inversion (0 = root position).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub root: Spelled,
    pub quality: Quality,
    pub inversion: u8,
}

const fn ch(letter: u8, accidental: i8, quality: Quality) -> Chord {
    Chord { root: Spelled { letter, accidental }, quality, inversion: 0 }
}

const fn inv(letter: u8, accidental: i8, quality: Quality, inversion: u8) -> Chord {
    Chord { root: Spelled { letter, accidental }, quality, inversion }
}

impl Chord {
    /// Chord tones in root position order, spelled.
    pub fn tones(&self) -> Vec<Spelled> {
        let root_pc = self.root.pitch_class();
        self.quality
            .tones()
            .iter()
            .map(|&(semis, steps)| {
                let letter = (self.root.letter + steps) % 7;
                let target = (root_pc + semis) % 12;
                let diff = (target as i8 - NATURAL[letter as usize] as i8).rem_euclid(12);
                let accidental = if diff > 6 { diff - 12 } else { diff };
                Spelled { letter, accidental }
            })
            .collect()
    }

    /// Tones in the order they are played from bottom to top (inversion applied).
    pub fn voiced_tones(&self) -> Vec<Spelled> {
        let mut t = self.tones();
        let k = (self.inversion as usize).min(t.len().saturating_sub(1));
        t.rotate_left(k);
        t
    }

    pub fn pitch_classes(&self) -> Vec<u8> {
        self.tones().iter().map(|t| t.pitch_class()).collect()
    }

    /// The tone that must be lowest (only for inversions).
    pub fn bass(&self) -> Option<Spelled> {
        (self.inversion > 0).then(|| self.voiced_tones()[0])
    }

    /// Symbol, e.g. "Am", "G7", "C/E".
    pub fn symbol(&self, german: bool) -> String {
        let base = format!("{}{}", self.root.name(german), self.quality.suffix());
        match self.bass() {
            Some(b) => format!("{base}/{}", b.name(german)),
            None => base,
        }
    }

    /// Spelled-out name, e.g. "a-Moll" / "A minor", "C-Dur, 1. Umkehrung".
    pub fn long_name(&self, german: bool) -> String {
        let root = self.root.name(german);
        let (en, de) = self.quality.description();
        let base = match (german, self.quality) {
            (true, Major) => format!("{root}-Dur"),
            (true, Minor) => format!("{}-Moll", root.to_lowercase()),
            (true, _) => format!("{root} – {de}"),
            (false, _) => format!("{root} {en}"),
        };
        match (self.inversion, german) {
            (0, _) => base,
            (k, true) => format!("{base}, {k}. Umkehrung"),
            (1, false) => format!("{base}, first inversion"),
            (_, false) => format!("{base}, second inversion"),
        }
    }

    /// Hint voicing near middle C: MIDI notes from bottom to top.
    pub fn voicing(&self) -> Vec<u8> {
        let mut notes = Vec::new();
        for (i, t) in self.voiced_tones().iter().enumerate() {
            let pc = t.pitch_class();
            let note = if i == 0 {
                // Lowest tone between G3 and F♯4.
                (55..67).find(|n| n % 12 == pc).unwrap_or(60)
            } else {
                let prev = *notes.last().unwrap();
                (prev + 1..prev + 13).find(|n| n % 12 == pc).unwrap_or(prev + 1)
            };
            notes.push(note);
        }
        notes
    }

    /// Right-hand fingering for the hint voicing (1 = thumb … 5 = little finger).
    pub fn fingering(&self) -> Vec<u8> {
        match (self.voicing().len(), self.inversion) {
            (3, 1) => vec![1, 2, 5],
            (3, _) => vec![1, 3, 5],
            (4, _) => vec![1, 2, 3, 5],
            (n, _) => (1..=n as u8).collect(),
        }
    }
}

/// What the played notes mean for the wanted chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub correct: bool,
    /// Chord tones (index into `tones()`) that are held.
    pub hit: Vec<usize>,
    /// Held pitch classes that do not belong to the chord.
    pub extra: Vec<u8>,
    /// All chord tones are held but the wrong one is lowest.
    pub wrong_bass: bool,
}

/// Compares held MIDI notes with the chord: octave and doubling do not matter; for
/// inversions the lowest note must be the bass tone.
pub fn check(chord: &Chord, held: &[u8]) -> Check {
    let pcs = chord.pitch_classes();
    let mut held_pcs: Vec<u8> = held.iter().map(|n| n % 12).collect();
    held_pcs.sort_unstable();
    held_pcs.dedup();
    let hit: Vec<usize> = pcs.iter().enumerate().filter(|(_, pc)| held_pcs.contains(pc)).map(|(i, _)| i).collect();
    let extra: Vec<u8> = held_pcs.iter().copied().filter(|pc| !pcs.contains(pc)).collect();
    let complete = hit.len() == pcs.len() && extra.is_empty();
    let bass_ok = match chord.bass() {
        Some(b) => held.iter().min().is_some_and(|n| n % 12 == b.pitch_class()),
        None => true,
    };
    Check { correct: complete && bass_ok, hit, extra, wrong_bass: complete && !bass_ok }
}

/// A level: its chords, the background knowledge shown before it and a jam progression
/// that uses the learned chords (progression index and key in `jam::PROGRESSIONS`).
pub struct Level {
    pub title: (&'static str, &'static str),
    pub description: (&'static str, &'static str),
    pub chords: &'static [Chord],
    pub theory_title: (&'static str, &'static str),
    pub theory: &'static [(&'static str, &'static str)],
    pub rules: &'static [(&'static str, &'static str)],
    pub why: (&'static str, &'static str),
    pub jam: Option<(usize, u8)>,
}

pub const LEVELS: &[Level] = &[
    Level {
        title: ("The three main chords", "Die drei Hauptakkorde"),
        description: (
            "Major chords on white keys: enough for many children's songs.",
            "Dur-Akkorde auf weißen Tasten: damit klingt schon fast jedes Kinderlied.",
        ),
        chords: &[ch(0, 0, Major), ch(3, 0, Major), ch(4, 0, Major)],
        theory_title: ("How a chord is built", "So ist ein Akkord gebaut"),
        theory: &[
            (
                "A chord is three or more notes played together. You start at the root and count half steps: every key, black or white, is one step.",
                "Ein Akkord sind drei oder mehr Töne, die gleichzeitig klingen. Du beginnst beim Grundton und zählst Halbtonschritte: Jede Taste, auch die schwarzen, ist ein Schritt.",
            ),
            (
                "On white keys there is an easy shape: root, skip a key, key, skip a key, key. C major is C – E – G.",
                "Auf den weißen Tasten gibt es eine einfache Form: Grundton, eine Taste überspringen, Taste, eine überspringen, Taste. C-Dur ist C – E – G.",
            ),
        ],
        rules: &[("Major: root → 4 steps → third → 3 steps → fifth", "Dur: Grundton → 4 Schritte → Terz → 3 Schritte → Quinte")],
        why: (
            "C, F and G are the I, IV and V chord of C major – the backbone of countless songs.",
            "C, F und G sind die Stufen I, IV und V von C-Dur – das Grundgerüst unzähliger Lieder.",
        ),
        jam: Some((3, 0)),
    },
    Level {
        title: ("Adding minor", "Moll dazu"),
        description: (
            "The six most important chords in C – enough for countless pop songs.",
            "Die sechs wichtigsten Akkorde in C – genug für unzählige Popsongs.",
        ),
        chords: &[ch(5, 0, Minor), ch(1, 0, Minor), ch(2, 0, Minor), ch(0, 0, Major), ch(3, 0, Major), ch(4, 0, Major)],
        theory_title: ("Minor sounds softer than major", "Moll klingt weicher als Dur"),
        theory: &[
            (
                "A minor chord has the same root and fifth as the major chord, only the middle note (the third) is one key lower.",
                "Ein Moll-Akkord hat denselben Grundton und dieselbe Quinte wie der Dur-Akkord, nur der mittlere Ton (die Terz) liegt eine Taste tiefer.",
            ),
            (
                "Am, Dm and Em also use only white keys, so the shape root – skip – key – skip – key works here too.",
                "Am, Dm und Em liegen auch nur auf weißen Tasten, die Form Grundton – überspringen – Taste – überspringen – Taste passt also auch hier.",
            ),
        ],
        rules: &[
            ("Major: root → 4 steps → third → 3 steps → fifth", "Dur: Grundton → 4 Schritte → Terz → 3 Schritte → Quinte"),
            ("Minor: root → 3 steps → third → 4 steps → fifth", "Moll: Grundton → 3 Schritte → Terz → 4 Schritte → Quinte"),
        ],
        why: (
            "With C, F, G, Am, Dm and Em you can play the progression C – G – Am – F found in hundreds of pop songs.",
            "Mit C, F, G, Am, Dm und Em kannst du die Folge C – G – Am – F begleiten, die in hunderten Popsongs steckt.",
        ),
        jam: Some((0, 0)),
    },
    Level {
        title: ("New keys", "Neue Tonarten"),
        description: ("Chords with black keys for songs in G, D and F.", "Akkorde mit schwarzen Tasten für Lieder in G, D und F."),
        chords: &[ch(1, 0, Major), ch(5, 0, Major), ch(2, 0, Major), ch(6, -1, Major), ch(6, 0, Minor), ch(4, 0, Major)],
        theory_title: ("Same rule, black keys", "Gleiche Regel, schwarze Tasten"),
        theory: &[
            (
                "The rule stays the same: count 4 + 3 steps for major. Starting on D the third lands on a black key: D – F♯ – A.",
                "Die Regel bleibt gleich: 4 + 3 Schritte für Dur. Ab D landet die Terz auf einer schwarzen Taste: D – F♯ – A.",
            ),
            (
                "Many songs are in G, D or F because they are easy on guitar – these chords let you play along.",
                "Viele Lieder stehen in G, D oder F, weil sie auf der Gitarre leicht sind – mit diesen Akkorden kannst du mitspielen.",
            ),
        ],
        rules: &[
            ("D major: D → 4 steps → F♯ → 3 steps → A", "D-Dur: D → 4 Schritte → F♯ → 3 Schritte → A"),
            ("B♭ major: B♭ → 4 steps → D → 3 steps → F", "B-Dur: B → 4 Schritte → D → 3 Schritte → F"),
        ],
        why: ("With G, D, Em and C you can play the pop progression in G.", "Mit G, D, Em und C spielst du die Pop-Folge in G."),
        jam: Some((0, 7)),
    },
    Level {
        title: ("Inversions", "Umkehrungen"),
        description: ("The same chords played differently – your hand hardly has to jump.", "Dieselben Akkorde anders gegriffen – die Hand muss kaum noch springen."),
        chords: &[
            inv(0, 0, Major, 1),
            inv(0, 0, Major, 2),
            inv(3, 0, Major, 1),
            inv(3, 0, Major, 2),
            inv(4, 0, Major, 1),
            inv(4, 0, Major, 2),
            inv(5, 0, Minor, 1),
            inv(5, 0, Minor, 2),
        ],
        theory_title: ("Another note at the bottom", "Ein anderer Ton unten"),
        theory: &[
            (
                "An inversion uses the same three notes, but another one is lowest. C/E means: a C chord with E at the bottom (E – G – C).",
                "Eine Umkehrung hat dieselben drei Töne, aber ein anderer liegt unten. C/E heißt: C-Dur mit E als tiefstem Ton (E – G – C).",
            ),
            (
                "Inversions let you move from chord to chord with tiny steps: C – G/B – Am – F/A sounds smooth and your hand stays in place.",
                "Mit Umkehrungen kommst du in kleinen Schritten von Akkord zu Akkord: C – G/B – Am – F/A klingt weich und die Hand bleibt an ihrem Platz.",
            ),
            (
                "In this level the lowest note counts: the note after the slash must be the lowest one you play.",
                "In diesem Level zählt der tiefste Ton: Der Ton hinter dem Schrägstrich muss der tiefste sein, den du spielst.",
            ),
        ],
        rules: &[
            ("1st inversion: the third is at the bottom (C/E)", "1. Umkehrung: die Terz liegt unten (C/E)"),
            ("2nd inversion: the fifth is at the bottom (C/G)", "2. Umkehrung: die Quinte liegt unten (C/G)"),
        ],
        why: ("Smooth accompaniment for the 50s progression C – Am – F – G.", "Weiche Begleitung für die 50er-Folge C – Am – F – G."),
        jam: Some((1, 0)),
    },
    Level {
        title: ("Seventh chords", "Septakkorde"),
        description: ("The sound of blues and jazz: tension that wants to resolve.", "Der Klang von Blues und Jazz: Spannung, die sich auflösen will."),
        chords: &[
            ch(4, 0, Dom7),
            ch(0, 0, Dom7),
            ch(1, 0, Dom7),
            ch(2, 0, Dom7),
            ch(5, 0, Min7),
            ch(1, 0, Min7),
            ch(0, 0, Maj7),
            ch(3, 0, Maj7),
        ],
        theory_title: ("A fourth note on top", "Ein vierter Ton obendrauf"),
        theory: &[
            (
                "A seventh chord adds a fourth note, the seventh, three or four steps above the fifth.",
                "Ein Septakkord bekommt einen vierten Ton, die Septime, drei oder vier Schritte über der Quinte.",
            ),
            (
                "G7 pulls strongly towards C – that is why it appears before the end of so many songs. Cmaj7 and Am7 sound soft and jazzy.",
                "G7 zieht stark nach C – deshalb steht er in so vielen Liedern kurz vor dem Schluss. Cmaj7 und Am7 klingen weich und jazzig.",
            ),
        ],
        rules: &[
            ("7: major chord + 3 steps (G – B – D – F)", "7: Dur-Akkord + 3 Schritte (G – H – D – F)"),
            ("maj7: major chord + 4 steps (C – E – G – B)", "maj7: Dur-Akkord + 4 Schritte (C – E – G – H)"),
            ("m7: minor chord + 3 steps (A – C – E – G)", "m7: Moll-Akkord + 3 Schritte (A – C – E – G)"),
        ],
        why: ("Seventh chords are all you need for the jazz progression ii – V – I.", "Mit Septakkorden spielst du die Jazz-Folge ii – V – I."),
        jam: Some((6, 0)),
    },
    Level {
        title: ("All major and minor", "Alle Dur & Moll"),
        description: ("All 24 basic chords – including those with many black keys.", "Alle 24 Grundakkorde – auch die mit vielen schwarzen Tasten."),
        chords: &[
            ch(0, 0, Major),
            ch(0, 1, Major),
            ch(1, 0, Major),
            ch(2, -1, Major),
            ch(2, 0, Major),
            ch(3, 0, Major),
            ch(3, 1, Major),
            ch(4, 0, Major),
            ch(5, -1, Major),
            ch(5, 0, Major),
            ch(6, -1, Major),
            ch(6, 0, Major),
            ch(0, 0, Minor),
            ch(0, 1, Minor),
            ch(1, 0, Minor),
            ch(2, -1, Minor),
            ch(2, 0, Minor),
            ch(3, 0, Minor),
            ch(3, 1, Minor),
            ch(4, 0, Minor),
            ch(4, 1, Minor),
            ch(5, 0, Minor),
            ch(6, -1, Minor),
            ch(6, 0, Minor),
        ],
        theory_title: ("Counting always works", "Zählen klappt immer"),
        theory: &[
            (
                "Shapes on white keys stop working here – counting half steps always does. Major: 4 + 3, minor: 3 + 4.",
                "Formen auf weißen Tasten helfen hier nicht mehr – Halbtöne zählen klappt immer. Dur: 4 + 3, Moll: 3 + 4.",
            ),
            (
                "Tip: chords on a black root (D♭, E♭, F♯, A♭, B♭) often have white keys in the middle – look at the pattern, not the colours.",
                "Tipp: Akkorde auf einem schwarzen Grundton (D♭, E♭, F♯, A♭, B) haben oft weiße Tasten in der Mitte – achte auf das Muster, nicht auf die Farben.",
            ),
        ],
        rules: &[
            ("Major: root → 4 steps → 3 steps", "Dur: Grundton → 4 Schritte → 3 Schritte"),
            ("Minor: root → 3 steps → 4 steps", "Moll: Grundton → 3 Schritte → 4 Schritte"),
        ],
        why: ("Now you can accompany songs in any key.", "Jetzt kannst du Lieder in jeder Tonart begleiten."),
        jam: Some((2, 4)),
    },
    Level {
        title: ("Colours", "Farben"),
        description: ("sus, add9 and 6: floating, modern sounds.", "sus, add9 und 6: schwebende, moderne Klänge."),
        chords: &[
            ch(0, 0, Sus4),
            ch(4, 0, Sus4),
            ch(1, 0, Sus2),
            ch(5, 0, Sus2),
            ch(3, 0, Add9),
            ch(0, 0, Add9),
            ch(0, 0, Six),
            ch(3, 0, Six),
        ],
        theory_title: ("Changing the third", "Die Terz verändern"),
        theory: &[
            (
                "sus chords replace the third: sus4 lifts it by one step, sus2 lowers it by two. They sound open and want to return to the major chord.",
                "sus-Akkorde ersetzen die Terz: sus4 hebt sie um einen Schritt, sus2 senkt sie um zwei. Sie klingen offen und wollen zurück zum Dur-Akkord.",
            ),
            (
                "add9 and 6 keep the major chord and add a colour note: the ninth (here played next to the root) or the sixth.",
                "add9 und 6 behalten den Dur-Akkord und fügen einen Farbton hinzu: die None (hier direkt neben dem Grundton) oder die Sexte.",
            ),
        ],
        rules: &[
            ("sus4: root → 5 steps → 2 steps (C – F – G)", "sus4: Grundton → 5 Schritte → 2 Schritte (C – F – G)"),
            ("sus2: root → 2 steps → 5 steps (D – E – A)", "sus2: Grundton → 2 Schritte → 5 Schritte (D – E – A)"),
            ("6: major chord + the sixth (C – E – G – A)", "6: Dur-Akkord + Sexte (C – E – G – A)"),
        ],
        why: ("These colours make simple progressions sound modern.", "Diese Farben lassen einfache Folgen modern klingen."),
        jam: None,
    },
    Level {
        title: ("For pros", "Für Profis"),
        description: ("Diminished, augmented and half-diminished.", "Vermindert, übermäßig und halbvermindert."),
        chords: &[
            ch(6, 0, Dim),
            ch(3, 1, Dim),
            ch(0, 0, Aug),
            ch(2, 0, Aug),
            ch(6, 0, HalfDim),
            ch(2, 0, HalfDim),
            ch(6, 0, Dim7),
            ch(0, 1, Dim7),
        ],
        theory_title: ("Stacks of small and large thirds", "Kleine und große Terzen gestapelt"),
        theory: &[
            (
                "Every chord is a stack of thirds: small ones (3 steps) and large ones (4 steps). Major is large + small, minor small + large.",
                "Jeder Akkord ist ein Stapel aus Terzen: kleinen (3 Schritte) und großen (4 Schritte). Dur ist groß + klein, Moll klein + groß.",
            ),
            (
                "Diminished stacks two small thirds, augmented two large ones. Both sound unstable and lead on to the next chord.",
                "Vermindert stapelt zwei kleine Terzen, übermäßig zwei große. Beide klingen instabil und führen weiter zum nächsten Akkord.",
            ),
        ],
        rules: &[
            ("dim: 3 + 3 steps (B – D – F)", "dim: 3 + 3 Schritte (H – D – F)"),
            ("aug: 4 + 4 steps (C – E – G♯)", "aug: 4 + 4 Schritte (C – E – G♯)"),
            ("m7♭5: 3 + 3 + 4 steps, dim7: 3 + 3 + 3 steps", "m7♭5: 3 + 3 + 4 Schritte, dim7: 3 + 3 + 3 Schritte"),
        ],
        why: ("You need these in the minor ii – V – i of jazz standards.", "Diese brauchst du für das Moll-ii – V – i in Jazzstandards."),
        jam: Some((11, 9)),
    },
];

/// Chords per round in the practice and final phases.
pub const ROUND: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Every chord once, in order, with hint.
    Learn,
    /// Random order, hints on demand; mistakes come back more often.
    Practice,
    /// Random order, no hints; gives the stars.
    Final,
}

/// Result of one chord.
#[derive(Debug, Clone, Copy)]
pub struct Attempt {
    pub chord: usize,
    pub ms: u32,
    /// Played without hint and not skipped.
    pub clean: bool,
}

/// One phase of a level: which chord comes next and what happened so far.
pub struct Round {
    pub level: usize,
    pub phase: Phase,
    pub position: usize,
    pub current: usize,
    weights: Vec<f32>,
    rng: u64,
    pub attempts: Vec<Attempt>,
    pub streak: u32,
}

impl Round {
    pub fn new(level: usize, phase: Phase, seed: u64) -> Round {
        let n = LEVELS[level].chords.len();
        let mut r = Round {
            level,
            phase,
            position: 0,
            current: 0,
            weights: vec![1.0; n],
            rng: seed | 1,
            attempts: Vec::new(),
            streak: 0,
        };
        r.current = r.pick(None);
        r
    }

    pub fn len(&self) -> usize {
        match self.phase {
            Phase::Learn => LEVELS[self.level].chords.len(),
            _ => ROUND,
        }
    }

    pub fn chord(&self) -> Chord {
        LEVELS[self.level].chords[self.current]
    }

    fn next_random(&mut self) -> f32 {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f32 / (1u64 << 53) as f32
    }

    /// Next chord: in order while learning, otherwise weighted random without repeating
    /// the previous chord.
    fn pick(&mut self, previous: Option<usize>) -> usize {
        let n = self.weights.len();
        if self.phase == Phase::Learn {
            return self.position.min(n - 1);
        }
        let total: f32 = (0..n).filter(|&i| Some(i) != previous || n == 1).map(|i| self.weights[i]).sum();
        let mut x = self.next_random() * total;
        for i in 0..n {
            if Some(i) == previous && n > 1 {
                continue;
            }
            x -= self.weights[i];
            if x <= 0.0 {
                return i;
            }
        }
        (0..n).rev().find(|&i| Some(i) != previous || n == 1).unwrap_or(0)
    }

    /// Records the current chord; returns false when the phase is over.
    pub fn record(&mut self, ms: u32, clean: bool) -> bool {
        let w = &mut self.weights[self.current];
        // Mistakes and slow answers come back more often, sure ones less often.
        *w = if !clean || ms > 8000 { (*w * 2.0).min(8.0) } else { (*w * 0.7).max(0.25) };
        self.streak = if clean { self.streak + 1 } else { 0 };
        self.attempts.push(Attempt { chord: self.current, ms, clean });
        self.position += 1;
        if self.position >= self.len() {
            return false;
        }
        let prev = self.current;
        self.current = self.pick(Some(prev));
        true
    }

    /// Stars for a finished final round: 3 = all clean and on average under 4 s.
    pub fn stars(&self) -> u8 {
        let clean = self.attempts.iter().filter(|a| a.clean).count();
        let n = self.attempts.len().max(1);
        let avg = self.attempts.iter().map(|a| a.ms as u64).sum::<u64>() / n as u64;
        match clean * 10 / n {
            10 if avg <= 4000 => 3,
            8.. => 2,
            5.. => 1,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelling() {
        let names = |c: Chord, g: bool| c.tones().iter().map(|t| t.name(g)).collect::<Vec<_>>().join(" ");
        assert_eq!(names(ch(2, 0, Major), false), "E G♯ B");
        assert_eq!(names(ch(2, 0, Major), true), "E G♯ H");
        assert_eq!(names(ch(6, -1, Major), true), "B D F");
        assert_eq!(names(ch(4, 0, Dom7), false), "G B D F");
        assert_eq!(names(ch(0, 1, Dim7), false), "C♯ E G B♭");
        assert_eq!(names(ch(0, 0, Aug), false), "C E G♯");
        assert_eq!(names(ch(2, -1, Minor), false), "E♭ G♭ B♭");
    }

    #[test]
    fn names() {
        assert_eq!(ch(5, 0, Minor).symbol(true), "Am");
        assert_eq!(ch(5, 0, Minor).long_name(true), "a-Moll");
        assert_eq!(ch(6, 0, Minor).long_name(true), "h-Moll");
        assert_eq!(inv(0, 0, Major, 1).symbol(false), "C/E");
        assert_eq!(inv(0, 0, Major, 2).long_name(true), "C-Dur, 2. Umkehrung");
        assert_eq!(ch(6, 0, HalfDim).symbol(true), "Hm7♭5");
    }

    #[test]
    fn checking() {
        let am = ch(5, 0, Minor);
        assert!(check(&am, &[57, 60, 64]).correct);
        assert!(check(&am, &[48, 64, 69, 72]).correct, "any octave, any order");
        let partial = check(&am, &[57, 60]);
        assert!(!partial.correct);
        assert_eq!(partial.hit, [0, 1]);
        let extra = check(&am, &[57, 60, 64, 65]);
        assert!(!extra.correct);
        assert_eq!(extra.extra, [5]);
        let c_e = inv(0, 0, Major, 1);
        assert!(check(&c_e, &[64, 67, 72]).correct);
        let wrong = check(&c_e, &[60, 64, 67]);
        assert!(!wrong.correct && wrong.wrong_bass);
    }

    #[test]
    fn voicing_and_fingering() {
        assert_eq!(ch(0, 0, Major).voicing(), [60, 64, 67]);
        assert_eq!(ch(5, 0, Minor).voicing(), [57, 60, 64]);
        assert_eq!(inv(0, 0, Major, 1).voicing(), [64, 67, 72]);
        assert_eq!(inv(0, 0, Major, 1).fingering(), [1, 2, 5]);
        assert_eq!(ch(4, 0, Dom7).fingering(), [1, 2, 3, 5]);
    }

    #[test]
    fn levels_are_consistent() {
        for (i, l) in LEVELS.iter().enumerate() {
            assert!(!l.chords.is_empty(), "level {i}");
            for c in l.chords {
                let mut pcs = c.pitch_classes();
                pcs.sort_unstable();
                pcs.dedup();
                assert_eq!(pcs.len(), c.tones().len(), "{} has duplicate tones", c.symbol(false));
                assert!(check(c, &c.voicing()).correct, "{} hint voicing", c.symbol(false));
            }
            if let Some((p, _)) = l.jam {
                assert!(p < crate::jam::PROGRESSIONS.len());
            }
        }
    }

    #[test]
    fn rounds() {
        let mut r = Round::new(1, Phase::Learn, 42);
        let order: Vec<usize> = std::iter::from_fn(|| {
            let c = r.current;
            r.record(1000, true).then_some(c)
        })
        .collect();
        assert_eq!(order, [0, 1, 2, 3, 4]);

        let mut r = Round::new(1, Phase::Final, 7);
        let mut prev = None;
        let mut n = 0;
        loop {
            assert_ne!(Some(r.current), prev, "no direct repeat");
            prev = Some(r.current);
            n += 1;
            if !r.record(2000, true) {
                break;
            }
        }
        assert_eq!(n, ROUND);
        assert_eq!(r.stars(), 3);
    }
}
