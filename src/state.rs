//! Persistent application state (`state.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundRef {
    pub soundfont: String,
    pub bank: u16,
    pub program: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LessonProgress {
    pub position_s: f64,
    pub duration_s: f64,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Mixer {
    pub volume: f32,
    pub reverb: f32,
    pub chorus: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Mixer { volume: 70.0, reverb: 30.0, chorus: 0.0 }
    }
}

/// Last used jam session settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JamSettings {
    pub progression: usize,
    pub key: u8,
    pub style: usize,
    pub accomp: usize,
    /// Accompaniment chords on/off.
    pub chords: bool,
    pub bass: bool,
    pub drums: bool,
    pub bpm: u32,
    /// Channel volumes (0-100) of chords, bass and drums.
    pub volumes: [f32; 3],
    /// Scale shown on the keyboard for improvising (index into `jam::IMPRO_SCALES`).
    pub scale: usize,
}

impl Default for JamSettings {
    fn default() -> Self {
        JamSettings { progression: 0, key: 0, style: 0, accomp: 0, chords: true, bass: true, drums: true, bpm: 100, volumes: [80.0; 3], scale: 0 }
    }
}

/// Metronome of the play page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MetronomeSettings {
    pub bpm: u32,
    /// Beats per bar; 6 means 6/8 (eighth-note beats).
    pub beats: u32,
    /// Click volume 0-100.
    pub volume: f32,
}

impl Default for MetronomeSettings {
    fn default() -> Self {
        MetronomeSettings { bpm: 90, beats: 4, volume: 70.0 }
    }
}

/// When the on-screen keyboard shows note names (the trainers have their own rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyNames {
    Off,
    #[default]
    Pressed,
    Always,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub last_sound: Option<SoundRef>,
    pub favorites: Vec<SoundRef>,
    pub progress: BTreeMap<String, LessonProgress>,
    pub last_lesson: Option<String>,
    pub mixer: Mixer,
    /// Use German note names (H instead of B).
    pub german_note_names: bool,
    /// Note names on the keys of the on-screen keyboard.
    pub key_names: KeyNames,
    /// UI language, e.g. "de" or "en".
    pub language: String,
    pub jam: JamSettings,
    pub loop_metronome: bool,
    pub metronome: MetronomeSettings,
    /// Practice statistics per day.
    pub practice: crate::stats::Practice,
    pub trainer: TrainerSettings,
    pub scales: ScaleSettings,
    pub rhythm: RhythmSettings,
    /// Unlocked achievements and the day ("2026-12-04") they were reached.
    pub achievements: BTreeMap<String, String>,
    /// How often a cat walked over the keys.
    pub cats: u32,
    /// Media folder chosen in the settings (None = default folder).
    pub media_root: Option<PathBuf>,
}

/// Scale trainer progress and options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScaleSettings {
    /// Best stars per scale and hand (key "C/R", "a/L", …).
    pub stars: BTreeMap<String, u8>,
    /// Practise with the right hand (otherwise the left one).
    pub right_hand: bool,
    pub fingering: bool,
}

impl Default for ScaleSettings {
    fn default() -> Self {
        ScaleSettings { stars: BTreeMap::new(), right_hand: true, fingering: true }
    }
}

/// Rhythm trainer progress and options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RhythmSettings {
    /// Best stars per rhythm (key = rhythm id).
    pub stars: BTreeMap<String, u8>,
    pub bpm: u32,
    /// Klimpa taps the rhythm along while you play.
    pub guide: bool,
}

impl Default for RhythmSettings {
    fn default() -> Self {
        RhythmSettings { stars: BTreeMap::new(), bpm: 80, guide: false }
    }
}

/// Chord trainer progress and options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrainerSettings {
    /// Best stars per level (key = level number, starting at 1).
    pub stars: BTreeMap<String, u8>,
    /// Best time per chord symbol in milliseconds.
    pub best_ms: BTreeMap<String, u32>,
    /// Show finger numbers in hints.
    pub fingering: bool,
    /// Show the hint by itself after a few seconds (not in the final round).
    pub auto_hint: bool,
}

impl Default for TrainerSettings {
    fn default() -> Self {
        TrainerSettings { stars: BTreeMap::new(), best_ms: BTreeMap::new(), fingering: true, auto_hint: false }
    }
}

impl Default for State {
    fn default() -> Self {
        State {
            last_sound: None,
            favorites: Vec::new(),
            progress: BTreeMap::new(),
            last_lesson: None,
            mixer: Mixer::default(),
            german_note_names: true,
            key_names: KeyNames::default(),
            language: "de".into(),
            jam: JamSettings::default(),
            loop_metronome: true,
            metronome: MetronomeSettings::default(),
            practice: Default::default(),
            trainer: TrainerSettings::default(),
            scales: ScaleSettings::default(),
            rhythm: RhythmSettings::default(),
            achievements: BTreeMap::new(),
            cats: 0,
            media_root: None,
        }
    }
}

pub struct Store {
    path: PathBuf,
    pub state: State,
}

impl Store {
    pub fn load(path: &Path) -> Store {
        let state = fs::read_to_string(path)
            .ok()
            .and_then(|s| match serde_json::from_str(&s) {
                Ok(state) => Some(state),
                Err(e) => {
                    eprintln!("ignoring broken {}: {e}", path.display());
                    None
                }
            })
            .unwrap_or_default();
        Store { path: path.to_path_buf(), state }
    }

    /// Writes atomically (temp file + rename) so a power cut never corrupts the file.
    pub fn save(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("json.tmp");
        let result = serde_json::to_string_pretty(&self.state)
            .map_err(std::io::Error::other)
            .and_then(|json| fs::write(&tmp, json))
            .and_then(|_| fs::rename(&tmp, &self.path));
        if let Err(e) = result {
            eprintln!("could not save {}: {e}", self.path.display());
        }
    }

    pub fn is_favorite(&self, sound: &SoundRef) -> bool {
        self.state.favorites.contains(sound)
    }

    pub fn toggle_favorite(&mut self, sound: SoundRef) {
        if let Some(i) = self.state.favorites.iter().position(|f| *f == sound) {
            self.state.favorites.remove(i);
        } else {
            self.state.favorites.push(sound);
        }
        self.save();
    }
}
