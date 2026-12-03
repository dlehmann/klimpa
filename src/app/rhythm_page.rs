//! Rhythm trainer page: choose a rhythm, listen to it, then play it on any key along with
//! the metronome; every note is judged by how early or late it came.

use std::sync::mpsc::{Receiver, channel};

use super::{App, SeqMode, model, with_app};
use crate::i18n::tr;
use crate::looper::{TapEvent, TapKind, volume_cc};
use crate::rhythm::{self, GOOD_MS, Hit, PERFECT_MS, RHYTHMS, Rhythm, RhythmResult};
use crate::seq::{DRUM_CH, Ev, PPQ, Pattern, SwapAt};
use crate::{AppState, Page, RhythmBlock, RhythmMark, TrainerLevel};

/// Views of the page (must match `RhythmPage` in ui/app.slint).
const VIEW_OVERVIEW: i32 = 0;
const VIEW_EXERCISE: i32 = 1;
const VIEW_RESULT: i32 = 2;

/// Hand clap of the General MIDI drum kit: the sound of the rhythm when Klimpa plays it
/// (clearly different from the wood block clicks of the metronome).
const CLAP: u8 = 39;
const MIN_BPM: u32 = 50;
const MAX_BPM: u32 = 140;
/// Bars played in an exercise (and when listening).
const EXERCISE_BARS: u32 = 4;
const LISTEN_BARS: u32 = 2;
const CC_VOLUME: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    Listening,
    Playing,
}

#[derive(Default)]
pub struct RhythmSession {
    view: i32,
    rhythm: usize,
    phase: Phase,
    /// Repetitions of the rhythm in the running pass.
    passes: u32,
    /// Played notes in absolute sequencer ticks (0 = start of the first pass).
    played: Vec<f64>,
    tap: Option<Receiver<TapEvent>>,
    result: Option<RhythmResult>,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_rhythm_open, |i| |app: &mut App| app.rhythm_open(i as usize));
    cb!(on_rhythm_listen, | | |app: &mut App| app.rhythm_run(Phase::Listening));
    cb!(on_rhythm_start, | | |app: &mut App| app.rhythm_run(Phase::Playing));
    cb!(on_rhythm_stop, | | |app: &mut App| app.rhythm_stop());
    cb!(on_rhythm_change_bpm, |d| |app: &mut App| app.rhythm_change_bpm(d));
    cb!(on_rhythm_toggle_guide, | | |app: &mut App| app.rhythm_toggle_guide());
    cb!(on_rhythm_back, | | |app: &mut App| app.rhythm_show(VIEW_OVERVIEW));
    cb!(on_rhythm_again, | | |app: &mut App| app.rhythm_show(VIEW_EXERCISE));
    cb!(on_rhythm_next, | | |app: &mut App| app.rhythm_open((app.rhythm.rhythm + 1) % RHYTHMS.len()));
}

/// 0 = on time, 1 = good, 2 = off or missed.
fn grade(hit: Hit) -> i32 {
    match hit {
        Hit::Played(ms) if ms.abs() <= PERFECT_MS => 0,
        Hit::Played(ms) if ms.abs() <= GOOD_MS => 1,
        _ => 2,
    }
}

impl App {
    fn rhythm_def(&self) -> &'static Rhythm {
        &RHYTHMS[self.rhythm.rhythm.min(RHYTHMS.len() - 1)]
    }

    fn rhythm_stars(&self, i: usize) -> u8 {
        self.store.state.rhythm.stars.get(RHYTHMS[i].id).copied().unwrap_or(0)
    }

    pub(super) fn rhythm_stars_total(&self) -> String {
        let total: u32 = self.store.state.rhythm.stars.values().map(|&s| s as u32).sum();
        format!("★ {total} / {}", RHYTHMS.len() * 3)
    }

    pub(super) fn rhythm_opened(&mut self) {
        self.rhythm_render();
    }

    pub(super) fn rhythm_left(&mut self) {
        self.rhythm_stop();
    }

    fn rhythm_open(&mut self, i: usize) {
        self.rhythm_stop();
        self.rhythm.rhythm = i.min(RHYTHMS.len() - 1);
        self.rhythm.result = None;
        self.rhythm.played.clear();
        self.rhythm.view = VIEW_EXERCISE;
        self.rhythm_render();
    }

    fn rhythm_show(&mut self, view: i32) {
        self.rhythm_stop();
        self.rhythm.view = view;
        self.rhythm.played.clear();
        self.rhythm.result = None;
        self.rhythm_render();
    }

    fn rhythm_change_bpm(&mut self, delta: i32) {
        let bpm = (self.store.state.rhythm.bpm as i32 + delta).clamp(MIN_BPM as i32, MAX_BPM as i32) as u32;
        self.store.state.rhythm.bpm = bpm;
        self.dirty = true;
        if self.seq_mode == SeqMode::Rhythm {
            // A new tempo needs a new attempt.
            self.rhythm_stop();
        }
        self.rhythm_render();
    }

    fn rhythm_toggle_guide(&mut self) {
        let r = &mut self.store.state.rhythm;
        r.guide = !r.guide;
        self.dirty = true;
        // Takes effect right away in a running attempt (listening always has the claps).
        if self.seq_mode == SeqMode::Rhythm && self.rhythm.phase == Phase::Playing {
            let pattern = self.rhythm_pattern(self.store.state.rhythm.guide);
            if let Some(seq) = &self.seq {
                seq.set_pattern(pattern, SwapAt::Now, &[]);
            }
        }
        self.rhythm_render();
    }

    /// The rhythm as hand claps, one pass long.
    fn rhythm_pattern(&self, with_claps: bool) -> Pattern {
        let r = self.rhythm_def();
        let events = if with_claps {
            r.onsets().into_iter().flat_map(|t| [Ev::on(t, DRUM_CH, CLAP, 127), Ev::off(t + PPQ / 4, DRUM_CH, CLAP)]).collect()
        } else {
            Vec::new()
        };
        Pattern::new(r.len(), events)
    }

    /// Plays the rhythm (listening) or starts an attempt, both after a one-bar count-in.
    fn rhythm_run(&mut self, phase: Phase) {
        self.rhythm_stop();
        if self.seq.is_none() {
            self.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
            return;
        }
        let Some(b) = self.backing_font() else {
            self.show_message(tr(
                "The rhythm trainer needs a General MIDI SoundFont with drum kits",
                "Für den Rhythmus-Trainer fehlt eine General-MIDI-Soundfont mit Schlagzeug",
            ));
            return;
        };
        let path = self.lib.soundfonts[b].path.clone();
        self.load_fonts_then(vec![path.clone()], move |app| {
            let (Some(synth), Some(seq)) = (&app.synth, &app.seq) else { return };
            if let Err(e) = synth.select_on(DRUM_CH, &path, 128, 0) {
                eprintln!("rhythm: {e:#}");
            }
            synth.cc_ch(DRUM_CH, CC_VOLUME, volume_cc(80.0));
            let r = app.rhythm_def();
            let bars = if phase == Phase::Listening { LISTEN_BARS } else { EXERCISE_BARS };
            let passes = (bars / r.bars()).max(1);
            let claps = phase == Phase::Listening || app.store.state.rhythm.guide;
            let pattern = app.rhythm_pattern(claps);
            seq.set_muted(0);
            seq.set_beats_per_bar(4);
            seq.set_bpm(app.store.state.rhythm.bpm as f64);
            seq.set_metronome(true);
            seq.set_pattern(pattern, SwapAt::Now, &[]);
            seq.start(1);
            app.seq_mode = SeqMode::Rhythm;
            app.rhythm.phase = phase;
            app.rhythm.passes = passes;
            app.rhythm.played.clear();
            app.rhythm.result = None;
            if phase == Phase::Playing {
                if let Some(midi) = &app.midi {
                    let (tx, rx) = channel();
                    *midi.tap.lock().unwrap() = Some(tx);
                    app.rhythm.tap = Some(rx);
                }
            }
            app.rhythm_render();
        });
    }

    pub(super) fn rhythm_stop(&mut self) {
        if self.rhythm.tap.take().is_some() {
            if let Some(midi) = &self.midi {
                *midi.tap.lock().unwrap() = None;
            }
        }
        if self.seq_mode == SeqMode::Rhythm {
            if let Some(seq) = &self.seq {
                seq.stop();
                seq.set_metronome(false);
            }
            if let Some(synth) = &self.synth {
                synth.cc_ch(DRUM_CH, CC_VOLUME, 100);
            }
            self.seq_mode = SeqMode::Idle;
        }
        self.rhythm.phase = Phase::Idle;
        self.rhythm_render();
    }

    /// Collects played notes, moves the playhead and ends the pass (transport timer).
    pub(super) fn rhythm_tick(&mut self) {
        let Some(seq) = &self.seq else { return };
        let Some(pos) = seq.position() else { return };
        if let Some(rx) = &self.rhythm.tap {
            for ev in rx.try_iter() {
                if let TapKind::On(..) = ev.kind {
                    self.rhythm.played.push(seq.tick_at(ev.at));
                }
            }
        }
        let r = self.rhythm_def();
        let total = (self.rhythm.passes * r.len()) as f64;
        // A little extra time for a late last note.
        if pos.abs >= total + PPQ as f64 / 2.0 {
            let finished = self.rhythm.phase == Phase::Playing;
            self.rhythm_stop();
            if finished {
                self.rhythm_finish();
            }
            return;
        }
        let count_in = if pos.abs < 0.0 { (-(pos.abs / PPQ as f64).floor()) as i32 } else { 0 };
        let pass = if pos.abs < 0.0 { 0 } else { (pos.abs / r.len() as f64) as u32 + 1 };
        let head = if pos.abs < 0.0 { -1.0 } else { (pos.abs.rem_euclid(r.len() as f64) / r.len() as f64) as f32 };
        let marks = self.rhythm_marks();
        let status = if count_in > 0 {
            format!("{} {count_in}", tr("Count-in", "Einzählen"))
        } else if self.rhythm.phase == Phase::Listening {
            tr("Listen …", "Hör zu …")
        } else {
            format!("{} {pass} / {}", tr("Pass", "Durchgang"), self.rhythm.passes)
        };
        self.with_state(|s| {
            s.set_rhythm_head(head);
            s.set_rhythm_marks(model(marks));
            s.set_rhythm_status(status.into());
            s.set_rhythm_beat(if pos.abs < 0.0 { -1 } else { ((pos.abs / PPQ as f64) as i32).rem_euclid(4) });
        });
    }

    /// Played notes folded onto one pass, graded against the nearest expected note.
    fn rhythm_marks(&self) -> Vec<RhythmMark> {
        let r = self.rhythm_def();
        let len = r.len() as f64;
        let onsets = r.onsets();
        let ms_per_tick = 60_000.0 / (self.store.state.rhythm.bpm as f64 * PPQ as f64);
        self.rhythm
            .played
            .iter()
            .filter(|&&t| t > -(PPQ as f64) / 2.0)
            .map(|&t| {
                let local = t.rem_euclid(len);
                let dist = onsets
                    .iter()
                    .flat_map(|&o| [o as f64, o as f64 + len])
                    .map(|o| (local - o).abs().min((local + len - o).abs()))
                    .fold(f64::MAX, f64::min);
                RhythmMark { x: (local / len) as f32, state: grade(Hit::Played(dist * ms_per_tick)) }
            })
            .collect()
    }

    fn rhythm_finish(&mut self) {
        let r = self.rhythm_def();
        let result = rhythm::evaluate(r, self.rhythm.passes, &self.rhythm.played, self.store.state.rhythm.bpm as f64);
        let best = self.store.state.rhythm.stars.entry(r.id.to_string()).or_insert(0);
        *best = (*best).max(result.stars);
        self.dirty = true;
        self.rhythm.result = Some(result);
        self.rhythm.view = VIEW_RESULT;
        self.rhythm_render();
    }

    fn rhythm_render(&mut self) {
        let de = crate::i18n::is_german();
        let r = self.rhythm_def();
        let levels: Vec<TrainerLevel> = RHYTHMS
            .iter()
            .enumerate()
            .map(|(i, rh)| TrainerLevel {
                id: i as i32,
                title: (if de { rh.name_de } else { rh.name_en }).into(),
                subtitle: (if de { rh.info_de } else { rh.info_en }).into(),
                chords: model(vec![(if de { rh.count_de } else { rh.count_en }).into()]),
                stars: self.rhythm_stars(i) as i32,
                locked: false,
                current: i == self.rhythm.rhythm,
                color: [4, 1, 3, 6, 2, 5, 0, 7, 4][i % 9],
            })
            .collect();
        // Note blocks; after an attempt coloured by how well each note was hit on average.
        let len = r.len() as f32;
        let notes = r.onsets().len();
        let mut t = 0u32;
        let mut note = 0usize;
        let mut blocks = Vec::new();
        for &(dur, rest) in r.values {
            let grade = match (&self.rhythm.result, rest) {
                (Some(res), false) => {
                    let grades: Vec<i32> = res.hits.iter().skip(note).step_by(notes.max(1)).map(|&h| grade(h)).collect();
                    let avg = grades.iter().sum::<i32>() as f32 / grades.len().max(1) as f32;
                    if avg < 0.5 { 0 } else if avg < 1.3 { 1 } else { 2 }
                }
                _ => -1,
            };
            blocks.push(RhythmBlock { x: t as f32 / len, w: dur as f32 / len, rest, grade });
            if !rest {
                note += 1;
            }
            t += dur;
        }
        let (values, tip, stars) = match &self.rhythm.result {
            Some(res) => {
                let missed = res.hits.iter().filter(|h| **h == Hit::Missed).count();
                let tendency = if res.bias_ms < -25.0 {
                    tr("rather early", "eher zu früh")
                } else if res.bias_ms > 25.0 {
                    tr("rather late", "eher zu spät")
                } else {
                    tr("right on the beat", "genau im Takt")
                };
                let values = vec![
                    format!("{:.0} %", res.score * 100.0).into(),
                    format!("{:.0} ms", res.mean_ms).into(),
                    tendency.into(),
                    format!("{}", missed + res.extra).into(),
                ];
                let tip = if missed + res.extra > res.hits.len() / 3 {
                    tr(
                        "Listen to the rhythm first and count along out loud, then play it slower.",
                        "Hör dir den Rhythmus zuerst an und zähl laut mit, dann spiel ihn langsamer.",
                    )
                } else if res.bias_ms < -25.0 {
                    tr("You are rushing: wait for the click and stay relaxed.", "Du eilst: warte auf den Klick und bleib locker.")
                } else if res.bias_ms > 25.0 {
                    tr(
                        "You come a little late: feel the beat and play with the click, not after it.",
                        "Du kommst etwas zu spät: spür den Schlag und spiel mit dem Klick, nicht danach.",
                    )
                } else if res.stars == 3 {
                    tr("Exactly on time – try a faster tempo or the next rhythm.", "Ganz genau im Takt – probier ein schnelleres Tempo oder den nächsten Rhythmus.")
                } else {
                    tr("Good! Repeat it until all blocks are green.", "Gut! Wiederhole ihn, bis alle Blöcke grün sind.")
                };
                (values, tip, res.stars as i32)
            }
            None => (Vec::new(), String::new(), 0),
        };
        let st = &self.store.state.rhythm;
        let (bpm, guide) = (st.bpm as i32, st.guide);
        let running = self.seq_mode == SeqMode::Rhythm;
        let listening = running && self.rhythm.phase == Phase::Listening;
        let title = if de { r.name_de } else { r.name_en };
        let info = if de { r.info_de } else { r.info_en };
        let count = if de { r.count_de } else { r.count_en };
        let marks = self.rhythm_marks();
        let total = self.rhythm_stars_total();
        let (view, beats) = (self.rhythm.view, (r.bars() * 4) as i32);
        self.with_state(|s| {
            s.set_rhythm_view(view);
            s.set_rhythm_levels(model(levels));
            s.set_rhythm_title(title.into());
            s.set_rhythm_info(info.into());
            s.set_rhythm_count(count.into());
            s.set_rhythm_blocks(model(blocks));
            s.set_rhythm_beats(beats);
            s.set_rhythm_marks(model(marks));
            s.set_rhythm_bpm(bpm);
            s.set_rhythm_guide(guide);
            s.set_rhythm_running(running);
            s.set_rhythm_listening(listening);
            s.set_rhythm_result_values(model(values));
            s.set_rhythm_result_tip(tip.into());
            s.set_rhythm_result_stars(stars);
            s.set_rhythm_stars_total(total.into());
            if !running {
                s.set_rhythm_head(-1.0);
                s.set_rhythm_beat(-1);
                s.set_rhythm_status(slint::SharedString::new());
            }
        });
    }

    /// Development aid for the snapshot tour.
    pub(super) fn rhythm_demo(&mut self, step: u32) {
        self.navigate(Page::Rhythm, true);
        match step {
            0 => self.rhythm_show(VIEW_OVERVIEW),
            1 => {
                self.rhythm_open(2);
                self.rhythm.played = vec![0.0, 50.0, 96.0, 190.0, 240.0, 290.0];
                self.rhythm_render();
            }
            _ => {
                self.rhythm_open(2);
                let r = self.rhythm_def();
                let played: Vec<f64> = (0..4)
                    .flat_map(|p| r.onsets().into_iter().map(move |o| (p * r.len() + o) as f64 + if o == 144 { 18.0 } else { 3.0 }))
                    .collect();
                self.rhythm.passes = 4;
                self.rhythm.played = played;
                self.rhythm_finish();
            }
        }
    }
}
