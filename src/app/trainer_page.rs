//! Chord trainer page: level overview, background card, exercise with hints and feedback,
//! result with a bridge to the jam session.

use std::time::{Duration, Instant};

use slint::{Model, SharedString, Timer};

use super::{App, model, with_app};
use crate::i18n::tr;
use crate::jam::{self, PROGRESSIONS};
use crate::trainer::{self, Chord, LEVELS, Phase, Round};
use crate::{AppState, Page, TrainerLevel, TrainerNote};

/// Views of the page (must match `TrainerPage` in ui/app.slint).
const VIEW_LEVELS: i32 = 0;
const VIEW_INTRO: i32 = 1;
const VIEW_EXERCISE: i32 = 2;
const VIEW_RESULT: i32 = 3;

/// How long the praise stays before the next chord.
const SUCCESS_PAUSE: Duration = Duration::from_millis(1500);
/// Automatic hint after this long without success (if enabled).
const AUTO_HINT: Duration = Duration::from_secs(6);
/// How long "listen" holds the chord.
const LISTEN: Duration = Duration::from_millis(1400);

const PRAISE_DE: [&str; 8] = ["Prima!", "Super!", "Klasse!", "Genau so!", "Weiter so!", "Spitze!", "Toll!", "Sehr gut!"];
const PRAISE_EN: [&str; 8] = ["Great!", "Super!", "Nice!", "Exactly!", "Keep going!", "Awesome!", "Well done!", "Perfect!"];

pub struct TrainerSession {
    view: i32,
    level: usize,
    round: Option<Round>,
    /// When the current chord was shown.
    shown_at: Instant,
    success_at: Option<Instant>,
    hint: bool,
    hint_used: bool,
    praise: usize,
    seed: u64,
}

impl Default for TrainerSession {
    fn default() -> Self {
        TrainerSession {
            view: VIEW_LEVELS,
            level: 0,
            round: None,
            shown_at: Instant::now(),
            success_at: None,
            hint: false,
            hint_used: false,
            praise: 0,
            seed: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_trainer_open_level, |i| |app: &mut App| app.trainer_open_level(i as usize));
    cb!(on_trainer_start, |p| |app: &mut App| app.trainer_start(match p {
        0 => Phase::Learn,
        1 => Phase::Practice,
        _ => Phase::Final,
    }));
    cb!(on_trainer_toggle_hint, | | |app: &mut App| app.trainer_toggle_hint());
    cb!(on_trainer_listen, | | |app: &mut App| app.trainer_listen());
    cb!(on_trainer_skip, | | |app: &mut App| app.trainer_skip());
    cb!(on_trainer_continue, | | |app: &mut App| app.trainer_continue());
    cb!(on_trainer_show_levels, | | |app: &mut App| app.trainer_show_levels());
    cb!(on_trainer_show_intro, | | |app: &mut App| app.trainer_open_level(app.trainer.level));
    cb!(on_trainer_next_level, | | |app: &mut App| app.trainer_open_level(app.trainer.level + 1));
    cb!(on_trainer_jam, | | |app: &mut App| app.trainer_jam());
    cb!(on_trainer_toggle_fingering, | | |app: &mut App| app.trainer_set(|t| t.fingering = !t.fingering));
    cb!(on_trainer_toggle_auto_hint, | | |app: &mut App| app.trainer_set(|t| t.auto_hint = !t.auto_hint));
}

fn pick<'a>(pair: (&'a str, &'a str), german: bool) -> &'a str {
    if german { pair.1 } else { pair.0 }
}

fn seconds(ms: u32, german: bool) -> String {
    let s = format!("{:.1} s", ms as f32 / 1000.0);
    if german { s.replace('.', ",") } else { s }
}

impl App {
    pub(super) fn level_stars(&self, level: usize) -> u8 {
        self.store.state.trainer.stars.get(&(level + 1).to_string()).copied().unwrap_or(0)
    }

    /// The on-screen keyboard is only there in the background card and the exercise.
    pub(super) fn trainer_keyboard_shown(&self) -> bool {
        matches!(self.trainer.view, VIEW_INTRO | VIEW_EXERCISE)
    }

    pub(super) fn trainer_opened(&mut self) {
        if self.trainer.view == VIEW_EXERCISE && self.trainer.round.is_none() {
            self.trainer.view = VIEW_LEVELS;
        }
        self.refresh_trainer_levels();
        self.trainer_render();
        // Keys were cleared when the page was left: show them again.
        match self.trainer.view {
            VIEW_INTRO => self.trainer_show_hint_keys(&LEVELS[self.trainer.level].chords[0]),
            VIEW_EXERCISE => {
                self.trainer.shown_at = Instant::now();
                self.trainer_evaluate();
            }
            _ => {}
        }
    }

    pub(super) fn trainer_left(&mut self) {
        self.trainer.success_at = None;
        self.trainer_set_keys(&[], &[]);
    }

    fn trainer_set(&mut self, f: impl FnOnce(&mut crate::state::TrainerSettings)) {
        f(&mut self.store.state.trainer);
        self.dirty = true;
        let t = &self.store.state.trainer;
        let (fingering, auto_hint) = (t.fingering, t.auto_hint);
        self.with_state(|s| {
            s.set_trainer_fingering(fingering);
            s.set_trainer_auto_hint(auto_hint);
        });
        self.trainer_render();
    }

    pub(super) fn refresh_trainer_levels(&mut self) {
        let german = self.store.state.german_note_names;
        let de = crate::i18n::is_german();
        let levels: Vec<TrainerLevel> = LEVELS
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut chords: Vec<String> = l.chords.iter().take(4).map(|c| c.symbol(german)).collect();
                if l.chords.len() > 4 {
                    chords.push("…".into());
                }
                TrainerLevel {
                    id: i as i32,
                    title: pick(l.title, de).into(),
                    subtitle: pick(l.description, de).into(),
                    chords: model(chords.into_iter().map(SharedString::from).collect()),
                    stars: self.level_stars(i) as i32,
                    locked: i > 0 && self.level_stars(i - 1) == 0,
                    current: i == self.trainer.level,
                    color: [0, 2, 1, 3, 4, 6, 5, 7][i % 8],
                }
            })
            .collect();
        let total: u32 = (0..LEVELS.len()).map(|i| self.level_stars(i) as u32).sum();
        let stars = format!("★ {total} / {}", LEVELS.len() * 3);
        let t = &self.store.state.trainer;
        let (fingering, auto_hint) = (t.fingering, t.auto_hint);
        self.with_state(|s| {
            s.set_trainer_levels(model(levels));
            s.set_trainer_stars_total(stars.into());
            s.set_trainer_fingering(fingering);
            s.set_trainer_auto_hint(auto_hint);
        });
    }

    fn trainer_show_levels(&mut self) {
        self.trainer.round = None;
        self.trainer.success_at = None;
        self.trainer.view = VIEW_LEVELS;
        self.trainer_set_keys(&[], &[]);
        self.refresh_trainer_levels();
        self.trainer_render();
    }

    pub(super) fn trainer_open_level(&mut self, level: usize) {
        if level >= LEVELS.len() {
            self.trainer_show_levels();
            return;
        }
        if level > 0 && self.level_stars(level - 1) == 0 {
            self.show_message(format!(
                "{} {} {}",
                tr("Tip: level", "Tipp: Mit Level"),
                level,
                tr("first makes this one easier", "vorher fällt dieses leichter")
            ));
        }
        self.release_screen_keys();
        self.trainer.level = level;
        self.trainer.round = None;
        self.trainer.success_at = None;
        self.trainer.view = VIEW_INTRO;
        let de = crate::i18n::is_german();
        let l = &LEVELS[level];
        let title = format!("{} {} · {}", tr("Level", "Level"), level + 1, pick(l.title, de));
        let paragraphs: Vec<SharedString> = l.theory.iter().map(|p| pick(*p, de).into()).collect();
        let rules: Vec<SharedString> = l.rules.iter().map(|r| pick(*r, de).into()).collect();
        let heading = pick(l.theory_title, de).to_string();
        let why = pick(l.why, de).to_string();
        self.with_state(|s| {
            s.set_trainer_level_title(title.into());
            s.set_trainer_intro_heading(heading.into());
            s.set_trainer_intro_paragraphs(model(paragraphs));
            s.set_trainer_intro_rules(model(rules));
            s.set_trainer_intro_why(why.into());
        });
        // Show the first chord of the level on the keyboard as an example.
        let example = l.chords[0];
        self.trainer_show_hint_keys(&example);
        self.refresh_trainer_levels();
        self.trainer_render();
    }

    fn trainer_start(&mut self, phase: Phase) {
        self.trainer.seed = self.trainer.seed.wrapping_mul(6364136223846793005).wrapping_add(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64),
        );
        self.trainer.round = Some(Round::new(self.trainer.level, phase, self.trainer.seed));
        self.trainer.view = VIEW_EXERCISE;
        self.trainer_present();
    }

    /// Shows the current chord of the round.
    fn trainer_present(&mut self) {
        let Some(round) = &self.trainer.round else { return };
        self.trainer.hint = round.phase == Phase::Learn;
        self.trainer.hint_used = self.trainer.hint;
        self.trainer.success_at = None;
        self.trainer.shown_at = Instant::now();
        self.trainer_evaluate();
    }

    /// Checks what is held right now and updates notes, keys and feedback.
    fn trainer_evaluate(&mut self) {
        let held = self
            .midi
            .as_ref()
            .map(|m| m.keys.lock().unwrap().sounding())
            .unwrap_or_default();
        self.trainer_keys_changed(&held);
    }

    /// Called whenever the held keys change.
    pub(super) fn trainer_keys_changed(&mut self, held: &[u8]) {
        if self.trainer.view != VIEW_EXERCISE || self.trainer.success_at.is_some() {
            return;
        }
        let Some(round) = &self.trainer.round else { return };
        let chord = round.chord();
        let result = trainer::check(&chord, held);
        if result.correct {
            self.trainer_success(held);
            return;
        }
        let german = self.store.state.german_note_names;
        let tones = chord.tones();
        let notes: Vec<TrainerNote> = tones
            .iter()
            .enumerate()
            .map(|(i, t)| TrainerNote {
                name: t.name(german).into(),
                root: i == 0,
                state: if result.hit.contains(&i) { 1 } else if held.is_empty() { 0 } else { 2 },
            })
            .collect();
        let played = held.iter().map(|&n| crate::chord::note_name(n % 12, german)).collect::<Vec<_>>().join(" · ");
        let missing = tones.len() - result.hit.len();
        let feedback = if held.is_empty() {
            String::new()
        } else if result.wrong_bass {
            let bass = chord.bass().map(|b| b.name(german)).unwrap_or_default();
            format!("{} {bass} {}", tr("Right notes – but", "Richtige Töne – aber"), tr("must be the lowest", "muss der tiefste sein"))
        } else if !result.extra.is_empty() {
            tr("Almost! One note too many", "Fast! Ein Ton ist zu viel")
        } else if missing == 1 {
            tr("One note is missing", "Es fehlt noch ein Ton")
        } else {
            format!("{} {missing} {}", tr("Still missing:", "Es fehlen noch"), tr("notes", "Töne"))
        };
        // Wrong extra notes turn red.
        let marks: Vec<(u8, i32)> = held.iter().filter(|n| result.extra.contains(&(*n % 12))).map(|&n| (n, 2)).collect();
        self.trainer_update_keys(&chord, &marks);
        self.with_state(|s| {
            s.set_trainer_notes(model(notes));
            s.set_trainer_played(played.into());
            s.set_trainer_feedback(feedback.into());
        });
        self.trainer_render();
    }

    fn trainer_success(&mut self, held: &[u8]) {
        let german = self.store.state.german_note_names;
        let ms = self.trainer.shown_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let Some(round) = &self.trainer.round else { return };
        let chord = round.chord();
        let symbol = chord.symbol(false);
        let clean = !self.trainer.hint_used;
        let best = self.store.state.trainer.best_ms.get(&symbol).copied();
        let detail = match best {
            Some(b) if ms < b && clean => tr("New best time!", "Neue Bestzeit!"),
            Some(b) => format!("{} {}", tr("Best time:", "Bestzeit:"), seconds(b, german)),
            None if clean => tr("First time without a hint", "Zum ersten Mal ohne Tipp"),
            None => tr("Next time try it without a hint", "Nächstes Mal ohne Tipp versuchen"),
        };
        if clean && best.is_none_or(|b| ms < b) {
            self.store.state.trainer.best_ms.insert(symbol, ms);
            self.dirty = true;
        }
        self.trainer.success_at = Some(Instant::now());
        self.trainer.praise = (self.trainer.praise + 1 + (ms as usize % 5)) % PRAISE_DE.len();
        let praise = if crate::i18n::is_german() { PRAISE_DE } else { PRAISE_EN }[self.trainer.praise];
        let notes: Vec<TrainerNote> = chord
            .tones()
            .iter()
            .enumerate()
            .map(|(i, t)| TrainerNote { name: t.name(german).into(), root: i == 0, state: 1 })
            .collect();
        let marks: Vec<(u8, i32)> = held.iter().map(|&n| (n, 1)).collect();
        self.trainer_set_keys(&[], &marks);
        let streak = round.streak + clean as u32;
        let time = seconds(ms, german);
        self.with_state(|s| {
            s.set_trainer_notes(model(notes));
            s.set_trainer_praise(praise.into());
            s.set_trainer_time_text(time.into());
            s.set_trainer_time_detail(detail.into());
            s.set_trainer_feedback(SharedString::new());
            s.set_trainer_streak(streak as i32);
            s.set_trainer_success(true);
        });
    }

    /// Timer: next chord after the praise, automatic hint.
    pub(super) fn tick_trainer(&mut self) {
        if self.current_page() != Page::Trainer || self.trainer.view != VIEW_EXERCISE {
            return;
        }
        if let Some(t) = self.trainer.success_at {
            if t.elapsed() >= SUCCESS_PAUSE {
                self.trainer_advance(true);
            }
            return;
        }
        let final_round = self.trainer.round.as_ref().is_some_and(|r| r.phase == Phase::Final);
        if self.store.state.trainer.auto_hint && !self.trainer.hint && !final_round && self.trainer.shown_at.elapsed() >= AUTO_HINT {
            self.trainer_toggle_hint();
        }
    }

    fn trainer_continue(&mut self) {
        if self.trainer.success_at.is_some() {
            self.trainer_advance(true);
        }
    }

    fn trainer_skip(&mut self) {
        if self.trainer.success_at.is_none() {
            self.trainer_advance(false);
        }
    }

    /// Records the current chord and shows the next one (or the next phase / the result).
    fn trainer_advance(&mut self, solved: bool) {
        let ms = self.trainer.shown_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let clean = solved && !self.trainer.hint_used;
        let Some(round) = &mut self.trainer.round else { return };
        let more = round.record(ms, clean);
        let phase = round.phase;
        self.with_state(|s| s.set_trainer_success(false));
        if more {
            self.trainer_present();
            return;
        }
        match phase {
            Phase::Learn => {
                self.show_message(tr("Now practice: random order, hints on demand", "Jetzt üben: zufällige Reihenfolge, Tipps auf Wunsch"));
                self.trainer_start(Phase::Practice);
            }
            Phase::Practice => {
                self.show_message(tr("Final round: no hints – this one counts for the stars", "Abschlussrunde: ohne Tipps – sie zählt für die Sterne"));
                self.trainer_start(Phase::Final);
            }
            Phase::Final => self.trainer_finish(),
        }
    }

    fn trainer_finish(&mut self) {
        let Some(round) = self.trainer.round.take() else { return };
        let german = self.store.state.german_note_names;
        let de = crate::i18n::is_german();
        let level = self.trainer.level;
        let stars = round.stars();
        let key = (level + 1).to_string();
        let entry = self.store.state.trainer.stars.entry(key).or_insert(0);
        if stars > *entry {
            *entry = stars;
        }
        self.dirty = true;
        let clean = round.attempts.iter().filter(|a| a.clean).count();
        let total_ms: u64 = round.attempts.iter().map(|a| a.ms as u64).sum();
        let slowest = round
            .attempts
            .iter()
            .max_by_key(|a| a.ms)
            .map(|a| LEVELS[level].chords[a.chord].symbol(german))
            .unwrap_or_default();
        let title = match stars {
            3 => tr("Great job!", "Super gemacht!"),
            2 => tr("Well done!", "Gut gemacht!"),
            1 => tr("Done!", "Geschafft!"),
            _ => tr("Keep practising!", "Weiter üben!"),
        };
        let secs = total_ms / 1000;
        let time = format!("{}:{:02}", secs / 60, secs % 60);
        let (jam_chords, has_jam) = match LEVELS[level].jam {
            Some((p, k)) => {
                let chords: Vec<SharedString> = PROGRESSIONS[p].chords.iter().map(|c| jam::chord_name(k, c, german).into()).collect();
                (chords, true)
            }
            None => (Vec::new(), false),
        };
        let has_next = level + 1 < LEVELS.len();
        let label = format!("{} {} · {}", tr("LEVEL", "LEVEL"), level + 1, pick(LEVELS[level].title, de).to_uppercase());
        self.trainer.view = VIEW_RESULT;
        self.trainer_set_keys(&[], &[]);
        self.refresh_trainer_levels();
        self.with_state(|s| {
            s.set_trainer_result_stars(stars as i32);
            s.set_trainer_result_title(title.into());
            s.set_trainer_result_label(label.into());
            s.set_trainer_result_correct(format!("{clean} / {}", round.attempts.len()).into());
            s.set_trainer_result_time(time.into());
            s.set_trainer_result_slowest(slowest.into());
            s.set_trainer_jam_chords(model(jam_chords));
            s.set_trainer_has_jam(has_jam);
            s.set_trainer_has_next(has_next);
        });
        self.trainer_render();
    }

    fn trainer_toggle_hint(&mut self) {
        let Some(round) = &self.trainer.round else { return };
        if round.phase == Phase::Final || self.trainer.success_at.is_some() {
            return;
        }
        self.trainer.hint = !self.trainer.hint;
        if self.trainer.hint {
            self.trainer.hint_used = true;
        }
        self.trainer_evaluate();
    }

    /// Plays the current (or example) chord on the live sound.
    fn trainer_listen(&mut self) {
        let chord = match &self.trainer.round {
            Some(r) => r.chord(),
            None => LEVELS[self.trainer.level].chords[0],
        };
        let Some(synth) = self.synth.clone() else { return };
        let notes = chord.voicing();
        for &n in &notes {
            synth.note_on(n, 90);
        }
        Timer::single_shot(LISTEN, move || {
            for &n in &notes {
                synth.note_off(n);
            }
        });
    }

    fn trainer_jam(&mut self) {
        let Some((p, k)) = LEVELS[self.trainer.level].jam else { return };
        self.store.state.jam.progression = p;
        self.store.state.jam.key = k;
        self.dirty = true;
        self.navigate(Page::Jam, true);
        if self.seq_mode != super::SeqMode::Jam {
            self.jam_toggle();
        }
    }

    /// Keys for the current chord: hint (grey, names, fingers) if shown, plus marks.
    fn trainer_update_keys(&self, chord: &Chord, marks: &[(u8, i32)]) {
        if self.trainer.hint {
            let hints = self.hint_keys(chord);
            self.trainer_set_keys(&hints, marks);
        } else {
            self.trainer_set_keys(&[], marks);
        }
    }

    fn trainer_show_hint_keys(&self, chord: &Chord) {
        let hints = self.hint_keys(chord);
        self.trainer_set_keys(&hints, &[]);
    }

    /// (note, hint level, name, finger) for the hint voicing of a chord.
    fn hint_keys(&self, chord: &Chord) -> Vec<(u8, i32, String, i32)> {
        let german = self.store.state.german_note_names;
        let fingering = self.store.state.trainer.fingering;
        let root = chord.root.pitch_class();
        let names: Vec<String> = chord.voiced_tones().iter().map(|t| t.name(german)).collect();
        chord
            .voicing()
            .into_iter()
            .zip(chord.fingering())
            .zip(names)
            .map(|((n, f), name)| (n, if n % 12 == root { 2 } else { 1 }, name, if fingering { f as i32 } else { 0 }))
            .collect()
    }

    /// Sets hint, label, finger and mark of every key (everything else is cleared).
    pub(super) fn trainer_set_keys(&self, hints: &[(u8, i32, String, i32)], marks: &[(u8, i32)]) {
        for row in 0..self.keys_model.row_count() {
            let Some(mut key) = self.keys_model.row_data(row) else { continue };
            let note = key.note as u8;
            let (hint, label, finger) = hints
                .iter()
                .find(|h| h.0 == note)
                .map(|h| (h.1, SharedString::from(h.2.as_str()), h.3))
                .unwrap_or((0, SharedString::new(), 0));
            let mark = marks.iter().find(|m| m.0 == note).map_or(0, |m| m.1);
            if key.hint != hint || key.label != label || key.finger != finger || key.mark != mark {
                key.hint = hint;
                key.label = label;
                key.finger = finger;
                key.mark = mark;
                self.keys_model.set_row_data(row, key);
            }
        }
    }

    /// Pushes the exercise state (chord, progress, hint) to the UI.
    fn trainer_render(&mut self) {
        let german = self.store.state.german_note_names;
        let de = crate::i18n::is_german();
        let view = self.trainer.view;
        let mut chord_text = String::new();
        let mut long = String::new();
        let mut phase_text = String::new();
        let mut count = String::new();
        let mut progress = 0.0;
        let mut hint_text = String::new();
        let mut hint_allowed = false;
        let mut streak = 0;
        let mut phase = 0;
        if let Some(r) = &self.trainer.round {
            let c = r.chord();
            chord_text = c.symbol(german);
            long = c.long_name(german);
            phase = match r.phase {
                Phase::Learn => 0,
                Phase::Practice => 1,
                Phase::Final => 2,
            };
            phase_text = match r.phase {
                Phase::Learn => tr("Getting to know", "Kennenlernen"),
                Phase::Practice => tr("Practice", "Üben"),
                Phase::Final => tr("Final round", "Abschlussrunde"),
            };
            count = format!("{} / {}", (r.position + 1).min(r.len()), r.len());
            progress = r.position as f32 / r.len().max(1) as f32;
            hint_allowed = r.phase != Phase::Final;
            streak = r.streak as i32;
            let tones = c.voiced_tones();
            let names: Vec<String> = tones.iter().map(|t| t.name(german)).collect();
            hint_text = hint_for(&c, &names, de);
        }
        let hint = self.trainer.hint;
        self.with_state(|s| {
            s.set_trainer_view(view);
            s.set_trainer_chord(chord_text.into());
            s.set_trainer_chord_long(long.into());
            s.set_trainer_phase(phase);
            s.set_trainer_phase_text(phase_text.into());
            s.set_trainer_count_text(count.into());
            s.set_trainer_progress(progress);
            s.set_trainer_hint(hint);
            s.set_trainer_hint_allowed(hint_allowed);
            s.set_trainer_hint_text(hint_text.into());
            if !s.get_trainer_success() {
                s.set_trainer_streak(streak);
            }
        });
    }
}

impl App {
    /// Development aid for the snapshot tour: 0 = levels, 1 = background card,
    /// 2 = exercise with hint, 3 = chord played right, 4 = result.
    pub(super) fn trainer_demo(&mut self, step: u32) {
        match step {
            0 => self.navigate(Page::Trainer, true),
            1 => self.trainer_open_level(1),
            2 => self.trainer_start(Phase::Learn),
            3 => {
                let Some(r) = &self.trainer.round else { return };
                let notes = r.chord().voicing();
                self.trainer_success(&notes);
                // Keep the praise on screen until the snapshot is taken.
                self.trainer.success_at = Some(Instant::now() + Duration::from_secs(10));
            }
            _ => {
                self.trainer_start(Phase::Final);
                if let Some(r) = &mut self.trainer.round {
                    let mut ms = 1800;
                    while r.record(ms, ms != 4100) {
                        ms += 400;
                    }
                }
                self.trainer_finish();
            }
        }
    }
}

/// Spoken hint: the tones from bottom to top with the half steps between them.
fn hint_for(chord: &Chord, names: &[String], german: bool) -> String {
    let notes = chord.voicing();
    let mut text = names.first().cloned().unwrap_or_default();
    for (i, w) in notes.windows(2).enumerate() {
        let steps = w[1] - w[0];
        text.push_str(&format!(
            " → {steps} {} → {}",
            if german { "Schritte" } else { "steps" },
            names.get(i + 1).cloned().unwrap_or_default()
        ));
    }
    if chord.inversion > 0 {
        text.push_str(if german { "\nDer erste Ton muss der tiefste sein." } else { "\nThe first note must be the lowest." });
    }
    text
}
