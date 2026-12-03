//! Scale trainer page: choose a scale and a hand, play it up and down one octave with the
//! fingering shown on the keyboard, then see how even and how fast it was.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use slint::SharedString;

use super::{App, model, with_app};
use crate::i18n::{self, tr};
use crate::looper::{TapEvent, TapKind};
use crate::scales::{self, RunResult, SCALES};
use crate::{AppState, Page, ScaleBar, ScaleCard, ScaleStep};

/// Views of the page (must match `ScalesPage` in ui/app.slint).
const VIEW_OVERVIEW: i32 = 0;
const VIEW_EXERCISE: i32 = 1;
const VIEW_RESULT: i32 = 2;

/// Time between the notes when Klimpa plays the scale.
const LISTEN_STEP: Duration = Duration::from_millis(330);

#[derive(Default)]
pub struct ScalesSession {
    view: i32,
    scale: usize,
    /// Index of the next note of the run.
    step: usize,
    /// Times of the correctly played notes.
    onsets: Vec<Instant>,
    mistakes: u32,
    /// Wrong keys that are still held (shown red).
    wrong: Vec<u8>,
    /// The note just played correctly (shown green).
    last_ok: Option<u8>,
    tap: Option<Receiver<TapEvent>>,
    result: Option<RunResult>,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_scales_open, |i| |app: &mut App| app.scales_open(i as usize));
    cb!(on_scales_set_hand, |right| |app: &mut App| app.scales_set_hand(right));
    cb!(on_scales_toggle_fingering, | | |app: &mut App| app.scales_toggle_fingering());
    cb!(on_scales_restart, | | |app: &mut App| app.scales_restart());
    cb!(on_scales_listen, | | |app: &mut App| app.scales_listen());
    cb!(on_scales_back, | | |app: &mut App| app.scales_show_overview());
}

fn star_text(stars: u8) -> String {
    (0..3).map(|i| if i < stars { '★' } else { '☆' }).collect()
}

impl App {
    fn scale_key(&self, scale: usize, right: bool) -> String {
        format!("{}/{}", SCALES[scale].id, if right { "R" } else { "L" })
    }

    pub(super) fn scale_stars(&self, scale: usize, right: bool) -> u8 {
        self.store.state.scales.stars.get(&self.scale_key(scale, right)).copied().unwrap_or(0)
    }

    pub(super) fn scales_stars_total(&self) -> String {
        let total: u32 = self.store.state.scales.stars.values().map(|&s| s as u32).sum();
        format!("★ {total} / {}", SCALES.len() * 2 * 3)
    }

    pub(super) fn scales_opened(&mut self) {
        if self.scales.view == VIEW_EXERCISE {
            // Start the run again: the page was left in the middle of it.
            self.scales_restart();
        } else {
            self.scales_render();
        }
    }

    pub(super) fn scales_left(&mut self) {
        self.scales_stop_listening();
        self.trainer_set_keys(&[], &[]);
    }

    fn scales_show_overview(&mut self) {
        self.scales.view = VIEW_OVERVIEW;
        self.scales_stop_listening();
        self.trainer_set_keys(&[], &[]);
        self.scales_render();
    }

    pub(super) fn scales_open(&mut self, scale: usize) {
        if scale >= SCALES.len() {
            return;
        }
        self.scales.scale = scale;
        self.scales_restart();
    }

    fn scales_set_hand(&mut self, right: bool) {
        self.store.state.scales.right_hand = right;
        self.dirty = true;
        if self.scales.view == VIEW_OVERVIEW {
            self.scales_render();
        } else {
            self.scales_restart();
        }
    }

    fn scales_toggle_fingering(&mut self) {
        let s = &mut self.store.state.scales;
        s.fingering = !s.fingering;
        self.dirty = true;
        self.scales_render();
    }

    /// Starts (or restarts) the run of the chosen scale.
    fn scales_restart(&mut self) {
        let sc = &mut self.scales;
        sc.view = VIEW_EXERCISE;
        sc.step = 0;
        sc.onsets.clear();
        sc.mistakes = 0;
        sc.wrong.clear();
        sc.last_ok = None;
        sc.result = None;
        self.scales_listen_keys();
        self.scales_render();
    }

    /// Receives the played notes with their exact time while the exercise is shown.
    fn scales_listen_keys(&mut self) {
        let Some(midi) = &self.midi else { return };
        let (tx, rx) = channel();
        *midi.tap.lock().unwrap() = Some(tx);
        self.scales.tap = Some(rx);
    }

    fn scales_stop_listening(&mut self) {
        if self.scales.tap.take().is_some() {
            if let Some(midi) = &self.midi {
                *midi.tap.lock().unwrap() = None;
            }
        }
    }

    /// Handles played notes (called from the transport timer).
    pub(super) fn tick_scales(&mut self) {
        let Some(rx) = &self.scales.tap else { return };
        let events: Vec<TapEvent> = rx.try_iter().collect();
        if events.is_empty() || self.scales.view != VIEW_EXERCISE {
            return;
        }
        let right = self.store.state.scales.right_hand;
        let run = SCALES[self.scales.scale].run(right);
        let mut changed = false;
        for ev in events {
            match ev.kind {
                TapKind::On(pitch, _) => {
                    let Some(&(want, _, _)) = run.get(self.scales.step) else { break };
                    changed = true;
                    // Any octave counts: what matters here is the order and the evenness.
                    if pitch % 12 == want % 12 {
                        self.scales.onsets.push(ev.at);
                        self.scales.step += 1;
                        self.scales.last_ok = Some(pitch);
                    } else if !self.scales.wrong.contains(&pitch) {
                        self.scales.mistakes += 1;
                        self.scales.wrong.push(pitch);
                    }
                }
                TapKind::Off(pitch) => {
                    if let Some(i) = self.scales.wrong.iter().position(|&p| p == pitch) {
                        self.scales.wrong.remove(i);
                        changed = true;
                    }
                }
                TapKind::Sustain(_) => {}
            }
        }
        if self.scales.step >= run.len() {
            self.scales_finish();
        } else if changed {
            self.scales_render();
        }
    }

    fn scales_finish(&mut self) {
        let right = self.store.state.scales.right_hand;
        let run = SCALES[self.scales.scale].run(right);
        let t0 = self.scales.onsets.first().copied().unwrap_or_else(Instant::now);
        let onsets: Vec<f64> = self.scales.onsets.iter().map(|t| (*t - t0).as_secs_f64()).collect();
        let result = scales::evaluate(&onsets, &scales::crossings(&run, right), self.scales.mistakes);
        let key = self.scale_key(self.scales.scale, right);
        let best = self.store.state.scales.stars.entry(key).or_insert(0);
        *best = (*best).max(result.stars);
        self.dirty = true;
        self.scales.result = Some(result);
        self.scales.view = VIEW_RESULT;
        self.scales.wrong.clear();
        self.trainer_set_keys(&[], &[]);
        self.scales_render();
    }

    /// Plays the run evenly on the live sound.
    fn scales_listen(&mut self) {
        let Some(synth) = self.synth.clone() else { return };
        let run = SCALES[self.scales.scale].run(self.store.state.scales.right_hand);
        std::thread::spawn(move || {
            for (note, _, _) in run {
                synth.note_on(note, 85);
                std::thread::sleep(LISTEN_STEP);
                synth.note_off(note);
            }
        });
    }

    /// Pushes the state of the page to the UI.
    fn scales_render(&mut self) {
        let german = self.store.state.german_note_names;
        let right = self.store.state.scales.right_hand;
        let fingering = self.store.state.scales.fingering;
        let sc = &self.scales;
        let cards: Vec<ScaleCard> = SCALES
            .iter()
            .enumerate()
            .map(|(i, s)| ScaleCard {
                id: i as i32,
                title: s.name(german).into(),
                notes: s.notes.iter().map(|n| scales::note_label(n, german)).collect::<Vec<_>>().join(" ").into(),
                stars_r: self.scale_stars(i, true) as i32,
                stars_l: self.scale_stars(i, false) as i32,
                group: s.group as i32,
                col: SCALES[..i].iter().filter(|o| o.group == s.group).count() as i32,
                color: [3, 1, 2][s.group as usize],
            })
            .collect();
        let scale = &SCALES[sc.scale];
        let run = scale.run(right);
        let cross = scales::crossings(&run, right);
        let steps: Vec<ScaleStep> = run
            .iter()
            .enumerate()
            .map(|(i, (_, name, finger))| ScaleStep {
                name: scales::note_label(name, german).into(),
                finger: *finger as i32,
                state: if i < sc.step { 1 } else if i == sc.step && sc.view == VIEW_EXERCISE { 2 } else { 0 },
                crossing: i > 0 && cross[i - 1],
            })
            .collect();
        let hand = if right { tr("right hand", "rechte Hand") } else { tr("left hand", "linke Hand") };
        let title = scale.name(german);
        let status = format!(
            "{} {} / {}  ·  {} {}",
            tr("Note", "Ton"),
            sc.step.min(run.len()),
            run.len(),
            sc.mistakes,
            if sc.mistakes == 1 { tr("mistake", "Fehler") } else { tr("mistakes", "Fehler") }
        );
        let feedback = if !sc.wrong.is_empty() {
            tr("Not this key – look for the dark one.", "Nicht diese Taste – such die dunkle.")
        } else if sc.step == 0 {
            tr(
                "Start with the dark key. Play evenly, not fast – the time starts with the first note.",
                "Beginne mit der dunklen Taste. Spiel gleichmäßig, nicht schnell – die Zeit läuft ab dem ersten Ton.",
            )
        } else if cross.get(sc.step.saturating_sub(1)).copied().unwrap_or(false) && sc.step < run.len() {
            tr("Now cross: pass the thumb under or the finger over.", "Jetzt übersetzen: Daumen unter- bzw. Finger übersetzen.")
        } else {
            tr("Keep going, nice and even.", "Weiter so, schön gleichmäßig.")
        };

        // Keys: all notes of the run (names and fingers), the next one dark.
        let mut hints: Vec<(u8, i32, String, i32)> = Vec::new();
        let mut marks: Vec<(u8, i32)> = sc.wrong.iter().map(|&p| (p, 2)).collect();
        if sc.view == VIEW_EXERCISE {
            let next = run.get(sc.step).map(|r| r.0);
            for &(note, name, finger) in &run {
                if hints.iter().any(|h| h.0 == note) {
                    continue;
                }
                // The finger at the turning point (and the start) is the one for the next pass.
                let finger = if Some(note) == next { run[sc.step].2 } else { finger };
                let level = if Some(note) == next { 2 } else { 1 };
                hints.push((note, level, scales::note_label(name, german), if fingering { finger as i32 } else { 0 }));
            }
            if let Some(ok) = sc.last_ok.filter(|&p| Some(p) != next && !sc.wrong.contains(&p)) {
                marks.push((ok, 1));
            }
        }

        let (result_values, result_tip, bars, stars) = match &sc.result {
            Some(r) => {
                let pct = format!("{:.0} %", r.evenness * 100.0);
                let secs = format!("{:.1} s", r.seconds);
                let values = vec![
                    SharedString::from(r.mistakes.to_string()),
                    SharedString::from(if i18n::is_german() { secs.replace('.', ",") } else { secs }),
                    SharedString::from(format!("{:.0}", r.notes_per_minute)),
                    SharedString::from(pct),
                ];
                let tip = if r.mistakes > 2 {
                    tr(
                        "Play slower and look at the next key – sure notes come before speed.",
                        "Spiel langsamer und schau auf die nächste Taste – Sicherheit kommt vor Tempo.",
                    )
                } else if r.slow_crossings {
                    tr(
                        "The crossings (marked bars) took longer. Practise just the thumb passing under, slowly, until it flows.",
                        "Beim Übersetzen (markierte Balken) hast du länger gebraucht. Übe nur den Daumenuntersatz langsam, bis er fließt.",
                    )
                } else if r.evenness < 0.85 {
                    tr(
                        "Try to keep the notes at the same distance – the metronome on the Play page helps.",
                        "Versuch, die Töne im gleichen Abstand zu spielen – das Metronom auf der Spielen-Seite hilft dabei.",
                    )
                } else if r.notes_per_minute < 150.0 {
                    tr(
                        "Very even! Next time you can play a little faster.",
                        "Sehr gleichmäßig! Beim nächsten Mal darfst du etwas schneller werden.",
                    )
                } else {
                    tr("Even and fluent – great! Try the other hand.", "Gleichmäßig und flüssig – klasse! Probier die andere Hand.")
                };
                let bars: Vec<ScaleBar> =
                    r.ratios.iter().zip(&cross).map(|(&v, &c)| ScaleBar { value: v.min(2.5) as f32, crossing: c }).collect();
                (values, tip, bars, r.stars as i32)
            }
            None => (Vec::new(), String::new(), Vec::new(), 0),
        };
        let total = self.scales_stars_total();
        let view = sc.view;
        let best = star_text(self.scale_stars(sc.scale, right));
        self.trainer_set_keys(&hints, &marks);
        self.with_state(|s| {
            s.set_scales_view(view);
            s.set_scales_cards(model(cards));
            s.set_scales_right_hand(right);
            s.set_scales_fingering(fingering);
            s.set_scales_title(title.into());
            s.set_scales_hand_text(hand.into());
            s.set_scales_best(best.into());
            s.set_scales_steps(model(steps));
            s.set_scales_status(status.into());
            s.set_scales_feedback(feedback.into());
            s.set_scales_result_values(model(result_values));
            s.set_scales_result_tip(result_tip.into());
            s.set_scales_result_stars(stars);
            s.set_scales_bars(model(bars));
            s.set_scales_stars_total(total.into());
        });
    }

    /// Development aid for the snapshot tour.
    pub(super) fn scales_demo(&mut self, step: u32) {
        self.navigate(Page::Scales, true);
        match step {
            0 => self.scales_show_overview(),
            1 => {
                self.scales_open(0);
                let now = Instant::now();
                self.scales.onsets = (0..4).map(|i| now + Duration::from_millis(400 * i)).collect();
                self.scales.step = 4;
                self.scales.last_ok = Some(65);
                self.scales_render();
            }
            _ => {
                let right = self.store.state.scales.right_hand;
                let run = SCALES[0].run(right);
                let t: Vec<f64> = (0..run.len()).map(|i| i as f64 * 0.4 + if i > 2 { 0.25 } else { 0.0 }).collect();
                self.scales.result = Some(scales::evaluate(&t, &scales::crossings(&run, right), 1));
                self.scales.view = VIEW_RESULT;
                self.trainer_set_keys(&[], &[]);
                self.scales_render();
            }
        }
    }
}
