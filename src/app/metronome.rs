//! Metronome of the play page: clicks from the sequencer with an empty pattern.

use std::time::Duration;

use super::{App, SeqMode, with_app};
use crate::AppState;
use crate::i18n::tr;
use crate::looper::volume_cc;
use crate::seq::{DRUM_CH, PPQ, Pattern, SwapAt};

/// Beats per bar to choose from; 6 is 6/8 (eighth-note beats).
const METERS: [u32; 4] = [2, 3, 4, 6];
const MIN_BPM: u32 = 30;
const MAX_BPM: u32 = 240;
const CC_VOLUME: u8 = 7;

/// Note value of a beat for a number of beats per bar.
pub fn beat_unit(beats: u32) -> u32 {
    if beats == 6 { 8 } else { 4 }
}

/// Length of a beat in quarter notes.
fn quarters(beats: u32) -> f32 {
    4.0 / beat_unit(beats) as f32
}

fn meter_text(beats: u32) -> String {
    format!("{beats}/{}", beat_unit(beats))
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_metro_toggle, | | |app: &mut App| app.metro_toggle());
    cb!(on_metro_change_bpm, |d| |app: &mut App| app.metro_change_bpm(d));
    cb!(on_metro_cycle_meter, | | |app: &mut App| app.metro_cycle_meter());
    cb!(on_metro_set_volume, |v| |app: &mut App| app.metro_set_volume(v));
}

impl App {
    pub(super) fn metro_refresh(&self) {
        let m = self.store.state.metronome.clone();
        let on = self.seq_mode == SeqMode::Metronome;
        let quarters = quarters(m.beats);
        self.with_state(|s| {
            s.set_score_speed(if on { m.bpm as f32 / 60.0 * quarters } else { 0.0 });
            s.set_score_bar(m.beats as f32 * quarters);
            s.set_metro_on(on);
            s.set_metro_bpm(m.bpm as i32);
            s.set_metro_beats(m.beats as i32);
            s.set_metro_meter(meter_text(m.beats).into());
            s.set_metro_volume(m.volume);
            if !on {
                s.set_metro_beat(-1);
            }
        });
    }

    /// Length of a quarter note while the metronome runs.
    pub(super) fn metro_quarter(&self) -> Option<Duration> {
        let m = &self.store.state.metronome;
        let beats = beat_unit(m.beats) as f64 / 4.0;
        (self.seq_mode == SeqMode::Metronome).then(|| Duration::from_secs_f64(beats * 60.0 / m.bpm as f64))
    }

    /// Quarter notes since the metronome was started, while it runs.
    pub(super) fn metro_position(&self) -> Option<f32> {
        let position = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Metronome)?.position()?;
        Some((position.abs / PPQ as f64) as f32 * quarters(self.store.state.metronome.beats))
    }

    fn metro_toggle(&mut self) {
        if self.seq_mode == SeqMode::Metronome {
            self.metro_stop();
            return;
        }
        if self.seq.is_none() {
            self.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
            return;
        }
        let Some(b) = self.backing_font() else {
            self.show_message(tr(
                "The metronome needs a General MIDI SoundFont with drum kits",
                "Für das Metronom fehlt eine General-MIDI-Soundfont mit Schlagzeug",
            ));
            return;
        };
        self.rec_stop_playback();
        match self.seq_mode {
            SeqMode::Jam => self.jam_stop(),
            SeqMode::Loop => self.loop_stop(),
            SeqMode::Rhythm => self.rhythm_stop(),
            _ => {}
        }
        let path = self.lib.soundfonts[b].path.clone();
        self.load_fonts_then(vec![path.clone()], move |app| {
            let (Some(synth), Some(seq)) = (&app.synth, &app.seq) else { return };
            // Wood blocks of the standard kit.
            if let Err(e) = synth.select_on(DRUM_CH, &path, 128, 0) {
                eprintln!("metronome: {e:#}");
            }
            let m = &app.store.state.metronome;
            synth.cc_ch(DRUM_CH, CC_VOLUME, volume_cc(m.volume));
            seq.set_muted(0);
            seq.set_beats_per_bar(m.beats);
            seq.set_bpm(m.bpm as f64);
            seq.set_metronome(true);
            seq.set_pattern(Pattern::new(m.beats * PPQ, Vec::new()), SwapAt::Now, &[]);
            seq.start(0);
            app.seq_mode = SeqMode::Metronome;
            // What was played before has no place in the bars.
            app.clear_score();
            app.metro_refresh();
        });
    }

    pub(super) fn metro_stop(&mut self) {
        if self.seq_mode != SeqMode::Metronome {
            return;
        }
        if let Some(seq) = &self.seq {
            seq.stop();
            seq.set_metronome(false);
            seq.set_beats_per_bar(4);
        }
        // The drum channel is shared with the jam session and the loop station.
        if let Some(synth) = &self.synth {
            synth.cc_ch(DRUM_CH, CC_VOLUME, 100);
        }
        self.seq_mode = SeqMode::Idle;
        self.metro_refresh();
    }

    fn metro_change_bpm(&mut self, delta: i32) {
        let bpm = (self.store.state.metronome.bpm as i32 + delta).clamp(MIN_BPM as i32, MAX_BPM as i32) as u32;
        self.store.state.metronome.bpm = bpm;
        self.dirty = true;
        if self.seq_mode == SeqMode::Metronome {
            if let Some(seq) = &self.seq {
                seq.set_bpm(bpm as f64);
            }
            self.rec_tempo(bpm as f64);
        }
        self.metro_refresh();
    }

    fn metro_cycle_meter(&mut self) {
        let current = self.store.state.metronome.beats;
        let next = METERS[(METERS.iter().position(|&m| m == current).unwrap_or(2) + 1) % METERS.len()];
        self.store.state.metronome.beats = next;
        self.dirty = true;
        if self.seq_mode == SeqMode::Metronome {
            if let Some(seq) = &self.seq {
                seq.set_beats_per_bar(next);
                seq.set_pattern(Pattern::new(next * PPQ, Vec::new()), SwapAt::Now, &[]);
            }
            // The bar lines move.
            self.clear_score();
        }
        self.metro_refresh();
    }

    fn metro_set_volume(&mut self, value: f32) {
        let v = value.clamp(0.0, 100.0).round();
        self.store.state.metronome.volume = v;
        self.dirty = true;
        if self.seq_mode == SeqMode::Metronome {
            if let Some(synth) = &self.synth {
                synth.cc_ch(DRUM_CH, CC_VOLUME, volume_cc(v));
            }
        }
        self.with_state(|s| s.set_metro_volume(v));
    }

    /// Lights up the current beat (called from the transport timer).
    pub(super) fn metro_tick(&mut self) {
        let beats = self.store.state.metronome.beats.max(1) as i64;
        let beat = self
            .seq
            .as_ref()
            .and_then(|s| s.position())
            .map_or(-1, |p| ((p.abs / PPQ as f64).floor() as i64).rem_euclid(beats) as i32);
        let position = self.metro_position();
        self.with_state(|s| {
            s.set_metro_beat(beat);
            s.set_score_beat(position.unwrap_or_default());
        });
    }
}
