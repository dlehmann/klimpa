//! Loop station page: record tracks over a looping bar count, save, export as WAV.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use slint::SharedString;

use super::{App, Confirm, SeqMode, model, with_app};
use crate::i18n::tr;
use crate::jam::{self, STYLES};
use crate::library;
use crate::looper::{self, BAR_CHOICES, BEATS_PER_BAR, Loop, MAX_TRACKS, QUANTIZE_CHOICES, TRACK_CHANNELS, TapEvent, TapKind, Track};
use crate::seq::{DRUM_CH, PPQ, SwapAt};
use crate::state::SoundRef;
use crate::{AppState, LoopTrack, Page, Tile};

struct Recording {
    /// Absolute sequencer ticks of the recorded pass.
    start: f64,
    end: f64,
    rx: Receiver<TapEvent>,
    events: Vec<(f64, TapKind)>,
    sound: SoundRef,
}

#[derive(Default)]
pub struct LoopSession {
    pub lp: Loop,
    /// File of the loaded/saved loop.
    file: Option<PathBuf>,
    dirty: bool,
    recording: Option<Recording>,
    saved: Vec<(PathBuf, Loop)>,
    exporting: bool,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_loop_toggle_play, | | |app: &mut App| app.loop_toggle_play());
    cb!(on_loop_record, | | |app: &mut App| app.loop_record());
    cb!(on_loop_toggle_metronome, | | |app: &mut App| app.loop_toggle_metronome());
    cb!(on_loop_change_bpm, |d| |app: &mut App| app.loop_change_bpm(d));
    cb!(on_loop_set_bars, |b| |app: &mut App| app.loop_set_bars(b as u32));
    cb!(on_loop_cycle_quantize, | | |app: &mut App| app.loop_cycle_quantize());
    cb!(on_loop_toggle_mute, |i| |app: &mut App| app.loop_toggle_mute(i as usize));
    cb!(on_loop_delete_track, |i| |app: &mut App| app.loop_delete_track(i as usize));
    cb!(on_loop_add_drums, |i| |app: &mut App| app.loop_add_drums(i as usize));
    cb!(on_loop_new, | | |app: &mut App| app.loop_new());
    cb!(on_loop_save, | | |app: &mut App| app.loop_save());
    cb!(on_loop_export, | | |app: &mut App| app.loop_export());
    cb!(on_loop_open, |i| |app: &mut App| app.loop_open(i as usize));
    cb!(on_loop_delete_saved, |i| |app: &mut App| app.loop_ask_delete(i as usize));
}

impl App {
    pub(super) fn tick_transport(&mut self) {
        match self.seq_mode {
            SeqMode::Jam => self.update_jam_position(),
            SeqMode::Loop => self.loop_tick(),
            SeqMode::Idle => {}
        }
    }

    pub(super) fn loop_opened(&mut self) {
        self.looper.saved = looper::list(&self.root);
        self.refresh_loop();
    }

    fn sound_name(&self, sound: &SoundRef) -> (String, i32, i32) {
        self.lib
            .soundfont_index(&sound.soundfont)
            .and_then(|i| {
                let sf = &self.lib.soundfonts[i];
                sf.instruments.iter().find(|p| p.bank == sound.bank && p.program == sound.program).map(|p| {
                    (p.name.clone(), library::icon_for_instrument(&p.name, p.bank, p.program), library::color_for(&p.name))
                })
            })
            .unwrap_or_else(|| (format!("{} {}:{}", sound.soundfont, sound.bank, sound.program), library::icon::NOTE, 0))
    }

    fn refresh_loop(&mut self) {
        let lp = &self.looper.lp;
        let tracks: Vec<LoopTrack> = lp
            .tracks
            .iter()
            .map(|t| {
                let (sound, icon, color) = self.sound_name(&t.sound);
                let notes = t.events.iter().filter(|e| e.kind == crate::seq::Kind::On).count();
                LoopTrack {
                    title: t.name.clone().into(),
                    subtitle: format!("{sound} · {notes} {}", tr("notes", "Noten")).into(),
                    muted: t.muted,
                    icon,
                    color,
                }
            })
            .collect();
        let current = self.looper.file.clone();
        let saved: Vec<Tile> = self
            .looper
            .saved
            .iter()
            .enumerate()
            .map(|(i, (path, l))| Tile {
                id: i as i32,
                title: l.name.clone().into(),
                subtitle: format!(
                    "{} {} · {} {} · {} BPM",
                    l.bars,
                    tr(if l.bars == 1 { "bar" } else { "bars" }, if l.bars == 1 { "Takt" } else { "Takte" }),
                    l.tracks.len(),
                    tr("tracks", "Spuren"),
                    l.bpm
                )
                .into(),
                active: current.as_ref() == Some(path),
                ..Default::default()
            })
            .collect();
        let de = crate::i18n::is_german();
        let drum_styles: Vec<SharedString> = STYLES.iter().map(|s| (if de { s.name_de } else { s.name_en }).into()).collect();
        let quantize = match lp.quantize {
            0 => tr("off", "aus"),
            q => format!("1/{}", q * 4),
        };
        let name = if lp.name.is_empty() { tr("New loop", "Neuer Loop") } else { lp.name.clone() };
        let (bpm, bars, dirty, metronome) = (lp.bpm, lp.bars, self.looper.dirty, self.store.state.loop_metronome);
        let can_change_bars = lp.tracks.is_empty();
        self.with_state(|s| {
            s.set_loop_name(name.into());
            s.set_loop_dirty(dirty);
            s.set_loop_bpm(bpm as i32);
            s.set_loop_bars(bars as i32);
            s.set_loop_bars_locked(!can_change_bars);
            s.set_loop_quantize_text(quantize.into());
            s.set_loop_metronome(metronome);
            s.set_loop_tracks(model(tracks));
            s.set_loop_saved(model(saved));
            s.set_loop_drum_styles(model(drum_styles));
            s.set_loop_beats((bars * BEATS_PER_BAR) as i32);
        });
        self.update_loop_status();
    }

    fn update_loop_status(&mut self) {
        let playing = self.seq_mode == SeqMode::Loop;
        let pos = self.seq.as_ref().filter(|_| playing).and_then(|s| s.position());
        let rec = self.looper.recording.as_ref().map(|r| (r.start, r.end));
        let len = self.looper.lp.len_ticks() as f64;
        let ppq = PPQ as f64;
        let (status, progress, beat) = match (pos, rec) {
            (Some(p), Some((start, _))) if p.abs < start => {
                let beats_left = ((start - p.abs) / ppq).ceil() as i64;
                let text = if p.abs < 0.0 {
                    format!("{} … {}", tr("Count-in", "Einzählen"), beats_left)
                } else {
                    format!("{} {}", tr("Recording starts in", "Aufnahme beginnt in"), beats_left)
                };
                (text, (p.local / len) as f32, (p.local / ppq) as i32)
            }
            (Some(p), Some((start, _))) => {
                let bar = ((p.abs - start) / (ppq * BEATS_PER_BAR as f64)).floor() as u32 + 1;
                (
                    format!("● {} – {} {bar}/{}", tr("Recording", "Aufnahme"), tr("bar", "Takt"), self.looper.lp.bars),
                    (p.local / len) as f32,
                    (p.local / ppq) as i32,
                )
            }
            (Some(p), None) => (tr("Playing", "Wiedergabe"), (p.local / len) as f32, (p.local / ppq) as i32),
            (None, _) if self.looper.lp.tracks.is_empty() => (
                tr("Choose a sound and press record", "Sound wählen und Aufnahme drücken"),
                0.0,
                -1,
            ),
            (None, _) => (tr("Stopped", "Gestoppt"), 0.0, -1),
        };
        let recording = rec.is_some();
        self.with_state(|s| {
            s.set_loop_playing(playing);
            s.set_loop_recording(recording);
            s.set_loop_status(status.into());
            s.set_loop_position(progress);
            s.set_loop_beat(beat);
        });
    }

    fn loop_changed(&mut self) {
        self.looper.dirty = true;
        if self.seq_mode == SeqMode::Loop {
            self.loop_apply_pattern(&[]);
        }
        self.refresh_loop();
    }

    /// Selects every track's sound on its channel (fonts must be loaded).
    fn loop_select_sounds(&mut self) {
        let Some(synth) = self.synth.clone() else { return };
        for (t, ch) in self.looper.lp.tracks.iter().zip(TRACK_CHANNELS) {
            let Some(i) = self.lib.soundfont_index(&t.sound.soundfont) else { continue };
            if let Err(e) = synth.select_on(ch, &self.lib.soundfonts[i].path, t.sound.bank, t.sound.program) {
                eprintln!("loop track {}: {e:#}", t.name);
            }
        }
        // Metronome: wood blocks of the standard kit.
        if let Some(b) = self.backing_font() {
            let _ = synth.select_on(DRUM_CH, &self.lib.soundfonts[b].path.clone(), 128, 0);
        }
    }

    /// Paths of all SoundFonts this loop needs (tracks + metronome).
    fn loop_fonts(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = Vec::new();
        let names = self.looper.lp.tracks.iter().map(|t| t.sound.soundfont.clone());
        let backing = self.backing_font().map(|b| self.lib.soundfonts[b].file_name.clone());
        for name in names.chain(backing) {
            if let Some(i) = self.lib.soundfont_index(&name) {
                let p = self.lib.soundfonts[i].path.clone();
                if !paths.contains(&p) {
                    paths.push(p);
                }
            }
        }
        paths
    }

    fn loop_apply_pattern(&mut self, catch_up: &[crate::seq::Ev]) {
        let Some(seq) = &self.seq else { return };
        seq.set_muted(self.looper.lp.muted_mask());
        seq.set_pattern(self.looper.lp.pattern(), SwapAt::Now, catch_up);
    }

    /// Starts playback; `count_in` bars of metronome first.
    fn loop_start(&mut self, count_in: u32, then: impl FnOnce(&mut App) + 'static) {
        if self.seq.is_none() {
            self.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
            return;
        }
        if self.seq_mode == SeqMode::Jam {
            self.jam_stop();
        }
        let fonts = self.loop_fonts();
        self.load_fonts_then(fonts, move |app| {
            app.loop_select_sounds();
            let Some(seq) = &app.seq else { return };
            seq.set_bpm(app.looper.lp.bpm as f64);
            seq.set_metronome(app.store.state.loop_metronome);
            seq.set_muted(app.looper.lp.muted_mask());
            seq.set_pattern(app.looper.lp.pattern(), SwapAt::Now, &[]);
            seq.start(count_in);
            app.seq_mode = SeqMode::Loop;
            app.apply_mixer();
            then(app);
            app.update_loop_status();
        });
    }

    pub(super) fn loop_stop(&mut self) {
        self.loop_cancel_recording();
        if self.seq_mode == SeqMode::Loop {
            if let Some(seq) = &self.seq {
                seq.stop();
            }
            self.seq_mode = SeqMode::Idle;
        }
        self.update_loop_status();
    }

    fn loop_toggle_play(&mut self) {
        if self.seq_mode == SeqMode::Loop {
            self.loop_stop();
        } else {
            // An empty loop plays just the metronome, e.g. to rehearse before recording.
            self.loop_start(0, |_| {});
        }
    }

    fn loop_record(&mut self) {
        if self.looper.recording.is_some() {
            self.loop_cancel_recording();
            self.update_loop_status();
            return;
        }
        if self.looper.lp.tracks.len() >= MAX_TRACKS {
            self.show_message(format!("{} {MAX_TRACKS} {}", tr("At most", "Höchstens"), tr("tracks per loop", "Spuren pro Loop")));
            return;
        }
        let Some(sound) = self.store.state.last_sound.clone() else {
            self.show_message(tr("Choose a sound first", "Bitte zuerst einen Sound wählen"));
            return;
        };
        if self.seq_mode == SeqMode::Loop {
            self.loop_arm(sound);
        } else {
            // Count in one bar, then record the first pass.
            self.loop_start(1, move |app| app.loop_arm(sound));
        }
    }

    /// Starts capturing played notes; the recorded pass begins at the next loop start.
    fn loop_arm(&mut self, sound: SoundRef) {
        let (Some(seq), Some(midi)) = (&self.seq, &self.midi) else { return };
        let Some(pos) = seq.position() else { return };
        let len = self.looper.lp.len_ticks() as f64;
        let origin = seq.origin();
        let start = if pos.abs < origin {
            origin
        } else {
            origin + ((pos.abs - origin) / len).floor() * len + len
        };
        // A press just after the loop start still records this pass.
        let start = if pos.abs >= origin && pos.abs - (start - len) < PPQ as f64 / 4.0 { start - len } else { start };
        let (tx, rx) = channel();
        *midi.tap.lock().unwrap() = Some(tx);
        self.looper.recording = Some(Recording { start, end: start + len, rx, events: Vec::new(), sound });
        self.update_loop_status();
    }

    fn loop_cancel_recording(&mut self) {
        if self.looper.recording.take().is_some() {
            if let Some(midi) = &self.midi {
                *midi.tap.lock().unwrap() = None;
            }
        }
    }

    fn loop_tick(&mut self) {
        let Some(seq) = &self.seq else { return };
        let mut finished = false;
        if let Some(rec) = &mut self.looper.recording {
            while let Ok(ev) = rec.rx.try_recv() {
                rec.events.push((seq.tick_at(ev.at), ev.kind));
            }
            finished = seq.position().is_some_and(|p| p.abs >= rec.end + 2.0);
        }
        if finished {
            self.loop_finish_recording();
        }
        if self.current_page() == Page::Looper {
            self.update_loop_status();
        }
    }

    fn loop_finish_recording(&mut self) {
        let Some(rec) = self.looper.recording.take() else { return };
        if let Some(midi) = &self.midi {
            *midi.tap.lock().unwrap() = None;
        }
        let lp = &mut self.looper.lp;
        let events = looper::take_recording(&rec.events, rec.start, lp.len_ticks(), lp.quantize);
        if !looper::has_notes(&events) {
            self.show_message(tr("Nothing was played – nothing recorded", "Nichts gespielt – keine Spur aufgenommen"));
            self.update_loop_status();
            return;
        }
        let (sound_name, _, _) = self.sound_name(&rec.sound);
        let ch = TRACK_CHANNELS[self.looper.lp.tracks.len()];
        let catch_up: Vec<crate::seq::Ev> = events.iter().map(|e| crate::seq::Ev { ch, ..*e }).collect();
        self.looper.lp.tracks.push(Track { name: sound_name, sound: rec.sound, muted: false, events });
        self.loop_select_sounds();
        self.looper.dirty = true;
        self.loop_apply_pattern(&catch_up);
        self.refresh_loop();
    }

    fn loop_toggle_metronome(&mut self) {
        let on = !self.store.state.loop_metronome;
        self.store.state.loop_metronome = on;
        self.dirty = true;
        if let Some(seq) = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Loop) {
            seq.set_metronome(on);
        }
        self.with_state(|s| s.set_loop_metronome(on));
    }

    fn loop_change_bpm(&mut self, delta: i32) {
        let bpm = (self.looper.lp.bpm as i32 + delta).clamp(40, 240) as u32;
        self.looper.lp.bpm = bpm;
        self.looper.dirty = true;
        if let Some(seq) = self.seq.as_ref().filter(|_| self.seq_mode == SeqMode::Loop) {
            seq.set_bpm(bpm as f64);
        }
        self.with_state(|s| {
            s.set_loop_bpm(bpm as i32);
            s.set_loop_dirty(true);
        });
    }

    fn loop_set_bars(&mut self, bars: u32) {
        if !self.looper.lp.tracks.is_empty() {
            self.show_message(tr(
                "The length can only be changed while the loop is empty",
                "Die Länge lässt sich nur bei einem leeren Loop ändern",
            ));
            return;
        }
        if !BAR_CHOICES.contains(&bars) {
            return;
        }
        self.loop_cancel_recording();
        self.looper.lp.bars = bars;
        self.loop_changed();
    }

    fn loop_cycle_quantize(&mut self) {
        let lp = &mut self.looper.lp;
        let i = QUANTIZE_CHOICES.iter().position(|&q| q == lp.quantize).unwrap_or(0);
        lp.quantize = QUANTIZE_CHOICES[(i + 1) % QUANTIZE_CHOICES.len()];
        self.looper.dirty = true;
        self.refresh_loop();
    }

    fn loop_toggle_mute(&mut self, i: usize) {
        let Some(t) = self.looper.lp.tracks.get_mut(i) else { return };
        t.muted = !t.muted;
        self.looper.dirty = true;
        if let Some(seq) = &self.seq {
            seq.set_muted(self.looper.lp.muted_mask());
        }
        self.refresh_loop();
    }

    fn loop_delete_track(&mut self, i: usize) {
        if i >= self.looper.lp.tracks.len() {
            return;
        }
        self.looper.lp.tracks.remove(i);
        // Tracks move to other channels: select their sounds again.
        if self.seq_mode == SeqMode::Loop {
            self.loop_select_sounds();
        }
        self.loop_changed();
    }

    fn loop_add_drums(&mut self, style: usize) {
        let Some(st) = STYLES.get(style) else { return };
        if self.looper.lp.tracks.len() >= MAX_TRACKS {
            self.show_message(format!("{} {MAX_TRACKS} {}", tr("At most", "Höchstens"), tr("tracks per loop", "Spuren pro Loop")));
            return;
        }
        let Some(b) = self.backing_font() else {
            self.show_message(tr("No SoundFont with drum kits found", "Keine Soundfont mit Schlagzeug gefunden"));
            return;
        };
        let sf = &self.lib.soundfonts[b];
        let kit = if sf.instruments.iter().any(|i| i.bank == 128 && i.program == st.kit) { st.kit } else { 0 };
        let sound = SoundRef { soundfont: sf.file_name.clone(), bank: 128, program: kit };
        let events = jam::drum_events(st, self.looper.lp.len_ticks(), 0);
        let name = format!("{} ({})", tr("Drums", "Schlagzeug"), if crate::i18n::is_german() { st.name_de } else { st.name_en });
        self.looper.lp.tracks.push(Track { name, sound, muted: false, events });
        if self.seq_mode == SeqMode::Loop {
            self.loop_select_sounds();
        }
        self.loop_changed();
    }

    fn loop_new(&mut self) {
        self.loop_stop();
        let bpm = self.looper.lp.bpm;
        self.looper.lp = Loop { bpm, ..Loop::default() };
        self.looper.file = None;
        self.looper.dirty = false;
        self.refresh_loop();
    }

    fn loop_save(&mut self) {
        if self.looper.lp.tracks.is_empty() {
            self.show_message(tr("Record a track first", "Bitte zuerst eine Spur aufnehmen"));
            return;
        }
        if self.looper.lp.name.is_empty() {
            self.looper.lp.name = format!("Loop {}", chrono::Local::now().format("%d.%m. %H:%M"));
        }
        match looper::save(&self.root, &self.looper.lp) {
            Ok(path) => {
                self.looper.file = Some(path);
                self.looper.dirty = false;
                self.looper.saved = looper::list(&self.root);
                self.show_message(format!("{} „{}“", tr("Saved", "Gespeichert:"), self.looper.lp.name));
            }
            Err(e) => self.show_message(format!("{}: {e:#}", tr("Saving failed", "Speichern fehlgeschlagen"))),
        }
        self.refresh_loop();
    }

    fn loop_open(&mut self, i: usize) {
        let Some((path, lp)) = self.looper.saved.get(i).cloned() else { return };
        self.loop_stop();
        self.looper.lp = lp;
        self.looper.file = Some(path);
        self.looper.dirty = false;
        self.refresh_loop();
    }

    fn loop_ask_delete(&mut self, i: usize) {
        if let Some((path, _)) = self.looper.saved.get(i) {
            let path = path.clone();
            self.ask_confirm(Confirm::DeleteLoop(path));
        }
    }

    pub(super) fn loop_delete_file(&mut self, path: &Path) {
        if let Err(e) = std::fs::remove_file(path) {
            self.show_message(format!("{e}"));
        }
        if self.looper.file.as_deref() == Some(path) {
            self.looper.file = None;
            self.looper.dirty = true;
        }
        self.looper.saved = looper::list(&self.root);
        self.refresh_loop();
    }

    fn loop_export(&mut self) {
        if self.looper.lp.tracks.iter().all(|t| t.muted) {
            self.show_message(tr("Record a track first", "Bitte zuerst eine Spur aufnehmen"));
            return;
        }
        if self.looper.exporting {
            return;
        }
        if self.looper.lp.name.is_empty() {
            self.looper.lp.name = format!("Loop {}", chrono::Local::now().format("%d.%m. %H:%M"));
            self.looper.dirty = true;
        }
        let mut tracks = Vec::new();
        for t in &self.looper.lp.tracks {
            let Some(i) = self.lib.soundfont_index(&t.sound.soundfont) else {
                self.show_message(format!("{}: {}", tr("SoundFont missing", "Soundfont fehlt"), t.sound.soundfont));
                return;
            };
            tracks.push(looper::RenderTrack { soundfont: self.lib.soundfonts[i].path.clone(), bank: t.sound.bank, program: t.sound.program });
        }
        let m = &self.store.state.mixer;
        let mix = looper::RenderMix { volume: m.volume, reverb: m.reverb, chorus: m.chorus };
        let lp = self.looper.lp.clone();
        let out = looper::exports_dir(&self.root).join(format!("{}.wav", looper::file_stem(&lp.name)));
        self.looper.exporting = true;
        let text = format!("{} „{}“ …", tr("Exporting", "Exportiere"), lp.name);
        self.with_state(|s| {
            s.set_loading(true);
            s.set_loading_text(text.into());
        });
        self.refresh_loop();
        std::thread::spawn(move || {
            let result = looper::export_wav(&lp, &tracks, &mix, &out).map(|_| out).map_err(|e| format!("{e:#}"));
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    app.looper.exporting = false;
                    app.with_state(|s| s.set_loading(false));
                    match result {
                        Ok(path) => app.show_message(format!("{} {}", tr("WAV saved:", "WAV gespeichert:"), path.display())),
                        Err(e) => app.show_message(format!("{}: {e}", tr("Export failed", "Export fehlgeschlagen"))),
                    }
                });
            });
        });
    }
}
