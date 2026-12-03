//! Jam session page: accompaniment from a chord progression, a style and drums.

use slint::{Model, SharedString};

use super::{App, SeqMode, model, with_app};
use crate::i18n::tr;
use crate::jam::{self, ACCOMP, BASS_CH, CHORD_CH, JamOptions, PROGRESSIONS, STYLES};
use crate::seq::{DRUM_CH, PPQ, SwapAt};
use crate::{AppState, JamChord, Tile};

/// Channels of chords, bass and drums, in the order of the volume sliders.
const JAM_CHANNELS: [u8; 3] = [CHORD_CH, BASS_CH, DRUM_CH];
const CC_VOLUME: u8 = 7;

/// Channel, bank, program and instrument name of one accompaniment part.
pub type JamPart = (u8, u16, u16, String);

#[derive(Default)]
pub struct JamSession {
    /// Chord detected from what is played (to light up a match).
    pub played_chord: String,
    last_chord: Option<usize>,
    /// The improvisation scale is shown on the keyboard (only on the jam page).
    pub scale_visible: bool,
    /// Pitch classes of the current chord (shown together with the scale).
    chord_tones: Vec<u8>,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_jam_select_progression, |i| |app: &mut App| app.jam_update(|j| j.progression = i as usize));
    cb!(on_jam_select_key, |i| |app: &mut App| app.jam_update(|j| j.key = i.rem_euclid(12) as u8));
    cb!(on_jam_select_style, |i| |app: &mut App| app.jam_select_style(i as usize));
    // Choosing an instrument also switches the accompaniment on.
    cb!(on_jam_select_accomp, |i| |app: &mut App| app.jam_update(|j| {
        j.chords = true;
        j.accomp = i.max(0) as usize;
    }));
    cb!(on_jam_toggle_accomp, | | |app: &mut App| app.jam_update(|j| j.chords = !j.chords));
    cb!(on_jam_set_volume, |part, v| |app: &mut App| app.jam_set_volume(part as usize, v));
    cb!(on_jam_toggle_bass, | | |app: &mut App| app.jam_update(|j| j.bass = !j.bass));
    cb!(on_jam_toggle_drums, | | |app: &mut App| app.jam_update(|j| j.drums = !j.drums));
    cb!(on_jam_change_bpm, |d| |app: &mut App| app.jam_change_bpm(d));
    cb!(on_jam_toggle, | | |app: &mut App| app.jam_toggle());
    cb!(on_jam_select_scale, |i| |app: &mut App| app.jam_update(|j| j.scale = (i.max(0) as usize).min(jam::IMPRO_SCALES.len() - 1)));
}

impl App {
    fn jam_options(&self) -> JamOptions {
        let j = &self.store.state.jam;
        JamOptions {
            progression: j.progression.min(PROGRESSIONS.len() - 1),
            key: j.key % 12,
            style: j.style.min(STYLES.len() - 1),
            accomp: j.accomp.min(ACCOMP.len() - 1),
            chords: j.chords,
            bass: j.bass,
            drums: j.drums,
        }
    }

    pub(super) fn jam_opened(&mut self) {
        self.jam.scale_visible = true;
        self.refresh_jam();
        if self.backing_font().is_none() {
            self.show_message(tr(
                "Accompaniment needs a General MIDI SoundFont with drum kits",
                "Für die Begleitung fehlt eine General-MIDI-Soundfont mit Schlagzeug",
            ));
        }
    }

    fn refresh_jam(&mut self) {
        let german = self.store.state.german_note_names;
        let de = crate::i18n::is_german();
        let o = self.jam_options();
        let bpm = self.store.state.jam.bpm;
        let prog = &PROGRESSIONS[o.progression];
        let progressions: Vec<Tile> = PROGRESSIONS
            .iter()
            .enumerate()
            .map(|(i, p)| Tile {
                id: i as i32,
                title: p.name.into(),
                subtitle: p.chords.iter().map(|c| jam::chord_name(o.key, c, german)).collect::<Vec<_>>().join(" ").into(),
                active: i == o.progression,
                ..Default::default()
            })
            .collect();
        let styles: Vec<Tile> = STYLES
            .iter()
            .enumerate()
            .map(|(i, st)| Tile {
                id: i as i32,
                title: (if de { st.name_de } else { st.name_en }).into(),
                active: i == o.style,
                ..Default::default()
            })
            .collect();
        let accomps: Vec<Tile> = ACCOMP
            .iter()
            .enumerate()
            .map(|(i, a)| Tile {
                id: i as i32,
                title: (if de { a.1 } else { a.0 }).into(),
                active: i == o.accomp,
                ..Default::default()
            })
            .collect();
        let volumes: Vec<f32> = self.store.state.jam.volumes.to_vec();
        let keys: Vec<Tile> = (0..12u8)
            .map(|k| Tile {
                id: k as i32,
                title: jam::key_name(k, prog.minor, german).into(),
                active: k == o.key,
                ..Default::default()
            })
            .collect();
        let chords = self.jam_chords(None);
        let scale = self.store.state.jam.scale.min(jam::IMPRO_SCALES.len() - 1);
        let scale_names: Vec<SharedString> =
            jam::IMPRO_SCALES.iter().map(|s| SharedString::from(if de { s.1 } else { s.0 })).collect();
        let scale_text = if scale == 0 {
            tr(
                "Shows the notes on the keyboard that fit the accompaniment.",
                "Zeigt auf der Tastatur die Töne, die zur Begleitung passen.",
            )
        } else {
            let notes: Vec<String> = jam::impro_pitch_classes(o.key, prog, scale)
                .iter()
                .map(|&pc| crate::chord::note_name(pc, german).to_string())
                .collect();
            let info = jam::IMPRO_SCALES[scale];
            format!("{}  ·  {}", notes.join(" "), if de { info.3 } else { info.2 })
        };
        self.with_state(|s| {
            s.set_jam_progressions(model(progressions));
            s.set_jam_styles(model(styles));
            s.set_jam_accomps(model(accomps));
            s.set_jam_keys(model(keys));
            s.set_jam_key(o.key as i32);
            s.set_jam_progression(o.progression as i32);
            s.set_jam_style(o.style as i32);
            s.set_jam_accomp(o.accomp as i32);
            s.set_jam_accomp_on(o.chords);
            s.set_jam_bass(o.bass);
            s.set_jam_drums(o.drums);
            s.set_jam_volumes(model(volumes));
            s.set_jam_bpm(bpm as i32);
            s.set_jam_numerals(prog.numerals.into());
            s.set_jam_chords(model(chords));
            s.set_jam_scale(scale as i32);
            s.set_jam_scales(model(scale_names));
            s.set_jam_scale_text(scale_text.into());
        });
        self.jam.last_chord = None;
        let tones = self.jam.chord_tones.clone();
        self.set_key_hints(&tones);
        self.update_jam_position();
    }

    fn jam_chords(&self, current: Option<usize>) -> Vec<JamChord> {
        let german = self.store.state.german_note_names;
        let o = self.jam_options();
        PROGRESSIONS[o.progression]
            .chords
            .iter()
            .enumerate()
            .map(|(i, c)| JamChord { name: jam::chord_name(o.key, c, german).into(), beats: c.2 as i32, active: current == Some(i) })
            .collect()
    }

    fn jam_update(&mut self, f: impl FnOnce(&mut crate::state::JamSettings)) {
        f(&mut self.store.state.jam);
        self.dirty = true;
        self.refresh_jam();
        if self.seq_mode == SeqMode::Jam {
            self.jam_apply(false);
        }
    }

    fn jam_select_style(&mut self, i: usize) {
        let bpm = STYLES.get(i).map(|s| s.bpm);
        self.jam_update(|j| {
            j.style = i;
            // A new style starts at its typical tempo.
            if let Some(bpm) = bpm {
                j.bpm = bpm;
            }
        });
        if let Some(seq) = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Jam) {
            seq.set_bpm(self.store.state.jam.bpm as f64);
            self.rec_tempo(self.store.state.jam.bpm as f64);
        }
    }

    fn jam_set_volume(&mut self, part: usize, value: f32) {
        let Some(v) = self.store.state.jam.volumes.get_mut(part) else { return };
        *v = value.clamp(0.0, 100.0).round();
        self.dirty = true;
        let volumes = self.store.state.jam.volumes.to_vec();
        self.with_state(|s| s.set_jam_volumes(model(volumes)));
        if self.seq_mode == SeqMode::Jam {
            self.jam_apply_volumes();
            self.rec_jam_state();
        }
    }

    /// Channel and CC 7 value of chords, bass and drums.
    pub(super) fn jam_volume_ccs(&self) -> Vec<(u8, u8)> {
        JAM_CHANNELS.into_iter().zip(self.store.state.jam.volumes).map(|(ch, v)| (ch, crate::looper::volume_cc(v))).collect()
    }

    /// Sets the channel volumes (CC 7) of chords, bass and drums.
    fn jam_apply_volumes(&self) {
        let Some(synth) = &self.synth else { return };
        for (ch, v) in self.jam_volume_ccs() {
            synth.cc_ch(ch, CC_VOLUME, v);
        }
    }

    fn jam_change_bpm(&mut self, delta: i32) {
        let bpm = (self.store.state.jam.bpm as i32 + delta).clamp(40, 240) as u32;
        self.store.state.jam.bpm = bpm;
        self.dirty = true;
        if let Some(seq) = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Jam) {
            seq.set_bpm(bpm as f64);
            self.rec_tempo(bpm as f64);
        }
        self.with_state(|s| s.set_jam_bpm(bpm as i32));
    }

    pub(super) fn jam_toggle(&mut self) {
        if self.seq_mode == SeqMode::Jam {
            self.jam_stop();
            return;
        }
        self.jam_start_then(|_| {});
    }

    /// Starts the accompaniment, then runs `then`.
    pub(super) fn jam_start_then(&mut self, then: impl FnOnce(&mut App) + 'static) {
        let Some(b) = self.backing_font() else {
            self.jam_opened();
            return;
        };
        if self.seq.is_none() {
            self.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
            return;
        }
        match self.seq_mode {
            SeqMode::Loop => self.loop_stop(),
            SeqMode::Metronome => self.metro_stop(),
            SeqMode::Rhythm => self.rhythm_stop(),
            _ => {}
        }
        self.rec_stop_playback();
        let path = self.lib.soundfonts[b].path.clone();
        self.load_fonts_then(vec![path], move |app| {
            app.jam_apply(true);
            then(app);
        });
    }

    /// SoundFont and (channel, bank, program, name) of chords, bass and drums.
    pub(super) fn jam_selections(&self) -> Option<(std::path::PathBuf, Vec<JamPart>)> {
        let sf = &self.lib.soundfonts[self.backing_font()?];
        let o = self.jam_options();
        let find = |bank: u16, program: u16| sf.instruments.iter().find(|i| i.bank == bank && i.program == program);
        let style = &STYLES[o.style];
        let pick = |bank: u16, program: u16, fallback: String| match find(bank, program) {
            Some(i) => (program, i.name.clone()),
            None => (0, find(bank, 0).map_or(fallback, |i| i.name.clone())),
        };
        let parts = [
            (CHORD_CH, 0, ACCOMP[o.accomp].2, tr("Accompaniment", "Begleitung")),
            (BASS_CH, 0, jam::bass_program(style), tr("Bass", "Bass")),
            (DRUM_CH, 128, style.kit, tr("Drums", "Schlagzeug")),
        ];
        let selections = parts
            .into_iter()
            .map(|(ch, bank, program, fallback)| {
                let (program, name) = pick(bank, program, fallback);
                (ch, bank, program, name)
            })
            .collect();
        Some((sf.path.clone(), selections))
    }

    /// Selects the instruments and (re)builds the pattern; `start` starts playback.
    fn jam_apply(&mut self, start: bool) {
        let (Some((path, selections)), Some(synth)) = (self.jam_selections(), self.synth.clone()) else {
            return;
        };
        for (ch, bank, program, _) in selections {
            if let Err(e) = synth.select_on(ch, &path, bank, program) {
                eprintln!("jam: channel {ch}: {e:#}");
            }
        }
        let Some(seq) = self.seq.as_ref() else { return };
        let o = self.jam_options();
        seq.set_muted(0);
        self.jam_apply_volumes();
        let pattern = jam::build(&o);
        if start {
            seq.set_metronome(false);
            seq.set_bpm(self.store.state.jam.bpm as f64);
            seq.set_pattern(pattern, SwapAt::Now, &[]);
            seq.start(0);
            self.seq_mode = SeqMode::Jam;
            self.apply_mixer();
        } else {
            seq.set_pattern(pattern, SwapAt::NextBar, &[]);
        }
        self.rec_jam_state();
        self.with_state(|s| s.set_jam_running(true));
    }

    /// Re-reads the jam settings into the UI (snapshot tour).
    pub(super) fn refresh_jam_public(&mut self) {
        self.refresh_jam();
    }

    /// Called when the jam page is left: the keyboard of other pages shows no hints.
    pub(super) fn jam_left(&mut self) {
        self.jam.scale_visible = false;
        self.with_state(|s| s.set_jam_picker(-1));
        let tones = self.jam.chord_tones.clone();
        self.set_key_hints(&tones);
    }

    pub(super) fn jam_stop(&mut self) {
        if let Some(seq) = &self.seq {
            seq.stop();
        }
        // The drum channel is shared with the loop station's metronome.
        if let Some(synth) = &self.synth {
            for ch in JAM_CHANNELS {
                synth.cc_ch(ch, CC_VOLUME, 100);
            }
        }
        self.seq_mode = SeqMode::Idle;
        self.jam.last_chord = None;
        self.set_key_hints(&[]);
        self.with_state(|s| s.set_jam_running(false));
        self.update_jam_position();
    }

    /// Marks the tones of the current chord on the on-screen keyboard (the first one is
    /// the root), and on the jam page the improvisation scale.
    pub(super) fn set_key_hints(&mut self, tones: &[u8]) {
        self.jam.chord_tones = tones.to_vec();
        let scale = if self.jam.scale_visible {
            let o = self.jam_options();
            jam::impro_pitch_classes(o.key, &PROGRESSIONS[o.progression], self.store.state.jam.scale)
        } else {
            Vec::new()
        };
        for row in 0..self.keys_model.row_count() {
            let Some(mut key) = self.keys_model.row_data(row) else { continue };
            let pc = (key.note % 12) as u8;
            let hint = match (tones.iter().position(|&t| t == pc), scale.iter().position(|&t| t == pc)) {
                (Some(0), _) => 2,
                (Some(_), _) => 1,
                (None, Some(0)) => 4,
                (None, Some(_)) => 3,
                (None, None) => 0,
            };
            if key.hint != hint {
                key.hint = hint;
                self.keys_model.set_row_data(row, key);
            }
        }
    }

    /// Current/next chord and beat display (called from the transport timer).
    pub(super) fn update_jam_position(&mut self) {
        let german = self.store.state.german_note_names;
        let o = self.jam_options();
        let prog = &PROGRESSIONS[o.progression];
        let pos = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Jam).and_then(|s| s.position());
        let (current, beat) = match pos {
            Some(p) => {
                let starts = jam::chord_starts(prog);
                let local = p.local as u32;
                (Some(starts.iter().rposition(|&s| s <= local).unwrap_or(0)), ((p.abs / PPQ as f64).floor() as i64).rem_euclid(4) as i32)
            }
            None => (None, -1),
        };
        let i = current.unwrap_or(0);
        let now = jam::chord_name(o.key, &prog.chords[i], german);
        let next = jam::chord_name(o.key, &prog.chords[(i + 1) % prog.chords.len()], german);
        // The played chord matches if it is the same chord (inversions count too).
        let played = self.jam.played_chord.split('/').next().unwrap_or("").to_string();
        let matched = current.is_some() && !played.is_empty() && played == now;
        if current != self.jam.last_chord {
            self.jam.last_chord = current;
            let tones = current.map(|c| jam::chord_pitch_classes(o.key, &prog.chords[c])).unwrap_or_default();
            self.set_key_hints(&tones);
            let chords = self.jam_chords(current);
            self.with_state(|s| s.set_jam_chords(model(chords)));
        }
        self.with_state(|s| {
            s.set_jam_chord_now(if current.is_some() { now.into() } else { SharedString::new() });
            s.set_jam_chord_next(next.into());
            s.set_jam_beat(beat);
            s.set_jam_match(matched);
        });
    }
}
