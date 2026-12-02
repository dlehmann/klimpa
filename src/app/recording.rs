//! Free recording on the play page and in the jam session: record, play back, export as
//! MIDI or WAV.

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use super::{App, Confirm, SeqMode, with_app};
use crate::AppState;
use crate::Page;
use crate::i18n::tr;
use crate::looper::{self, RenderMix, TapEvent, TapKind};
use crate::recorder::{self, Playback, Recorder, Take};
use crate::seq::{Ev, Kind};

const CC_SUSTAIN: u8 = 64;
const CC_VOLUME: u8 = 7;

/// Where a recording is made (`source` of `RecorderBar` in ui/app.slint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecSource {
    #[default]
    Play,
    Jam,
}

impl RecSource {
    fn from_index(i: i32) -> RecSource {
        if i == 1 { RecSource::Jam } else { RecSource::Play }
    }

    fn index(self) -> i32 {
        match self {
            RecSource::Play => 0,
            RecSource::Jam => 1,
        }
    }

    fn page(self) -> Page {
        match self {
            RecSource::Play => Page::Play,
            RecSource::Jam => Page::Jam,
        }
    }
}

struct Active {
    rec: Recorder,
    /// Played notes (MIDI and on-screen keyboard).
    live: Receiver<TapEvent>,
    /// Accompaniment from the sequencer.
    seq: Receiver<(Instant, Ev)>,
    /// Last shown elapsed seconds.
    shown: u64,
}

#[derive(Default)]
pub struct RecSession {
    active: Option<Active>,
    source: RecSource,
    take: Option<Take>,
    name: String,
    playback: Option<Playback>,
    exporting: bool,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_rec_toggle, |source| |app: &mut App| app.rec_toggle(RecSource::from_index(source)));
    cb!(on_rec_play, | | |app: &mut App| app.rec_play());
    cb!(on_rec_export_midi, | | |app: &mut App| app.rec_export_midi());
    cb!(on_rec_export_wav, | | |app: &mut App| app.rec_export_wav());
    cb!(on_rec_discard, | | |app: &mut App| app.ask_confirm(Confirm::DiscardTake));
}

/// "m:ss"
fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl App {
    fn rec_toggle(&mut self, source: RecSource) {
        if self.rec.active.is_some() {
            self.rec_stop();
            return;
        }
        if self.midi.is_none() {
            self.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
            return;
        }
        self.rec_stop_playback();
        // In the jam session the recording starts together with the accompaniment.
        if source == RecSource::Jam && self.seq_mode != SeqMode::Jam && self.backing_font().is_some() && self.seq.is_some() {
            self.jam_start_then(|app| app.rec_begin(RecSource::Jam));
        } else {
            self.rec_begin(source);
        }
    }

    fn rec_begin(&mut self, source: RecSource) {
        let (Some(midi), Some(seq)) = (&self.midi, &self.seq) else { return };
        let aligned = matches!((source, self.seq_mode), (RecSource::Jam, SeqMode::Jam) | (RecSource::Play, SeqMode::Metronome));
        // With accompaniment or metronome the take starts at the bar line, so the MIDI
        // file lines up with its bars.
        let t0 = if aligned { seq.last_bar_line() } else { None }.unwrap_or_else(Instant::now);
        let (bpm, beats) = match source {
            RecSource::Jam => (self.store.state.jam.bpm, 4),
            RecSource::Play => (self.store.state.metronome.bpm, self.store.state.metronome.beats),
        };
        let rec = Recorder::new(t0, bpm as f64, beats, super::metronome::beat_unit(beats));
        let (live_tx, live) = channel();
        let (seq_tx, seq_rx) = channel();
        *midi.tap.lock().unwrap() = Some(live_tx);
        seq.set_tap(Some(seq_tx));
        self.rec.active = Some(Active { rec, live, seq: seq_rx, shown: u64::MAX });
        self.rec.source = source;
        self.rec.take = None;
        self.rec_live_program();
        if self.seq_mode == SeqMode::Jam {
            self.rec_jam_state();
        }
        self.rec_refresh();
    }

    /// Ends the recording and keeps the take (if anything was played).
    pub(super) fn rec_stop(&mut self) {
        if self.rec.active.is_none() {
            return;
        }
        if let Some(midi) = &self.midi {
            *midi.tap.lock().unwrap() = None;
        }
        if let Some(seq) = &self.seq {
            seq.set_tap(None);
        }
        self.rec_drain();
        let Some(active) = self.rec.active.take() else { return };
        let take = active.rec.finish(Instant::now());
        if take.is_empty() {
            self.rec.take = None;
            self.show_message(tr("Nothing was played – nothing recorded", "Nichts gespielt – nichts aufgenommen"));
        } else {
            self.rec.name = format!("{} {}", tr("Recording", "Aufnahme"), chrono::Local::now().format("%Y-%m-%d %H-%M-%S"));
            self.rec.take = Some(take);
        }
        self.rec_refresh();
    }

    /// Moves captured events into the recorder.
    fn rec_drain(&mut self) {
        let Some(a) = &mut self.rec.active else { return };
        while let Ok(ev) = a.live.try_recv() {
            match ev.kind {
                TapKind::On(key, vel) => a.rec.event(ev.at, 0, Kind::On, key, vel),
                TapKind::Off(key) => a.rec.event(ev.at, 0, Kind::Off, key, 0),
                TapKind::Sustain(down) => a.rec.event(ev.at, 0, Kind::Cc, CC_SUSTAIN, if down { 127 } else { 0 }),
            }
        }
        while let Ok((at, e)) = a.seq.try_recv() {
            a.rec.event(at, e.ch, e.kind, e.key, e.val);
        }
    }

    /// Called from the transport timer: collects events and updates the time display.
    pub(super) fn rec_tick(&mut self) {
        if self.rec.active.is_some() {
            self.rec_drain();
            let Some(a) = &mut self.rec.active else { return };
            let secs = a.rec.elapsed(Instant::now());
            if secs as u64 != a.shown {
                a.shown = secs as u64;
                let text = clock(secs);
                self.with_state(|s| s.set_rec_time(text.into()));
            }
        } else if let Some(p) = &self.rec.playback {
            let text = format!("{} / {}", clock(p.position()), clock(p.duration));
            self.with_state(|s| s.set_rec_time(text.into()));
        }
    }

    pub(super) fn rec_refresh(&self) {
        let active = self.rec.active.is_some();
        let playing = self.rec.playback.is_some();
        let (time, info) = match &self.rec.take {
            Some(t) if !active => (
                clock(t.duration),
                format!("{} {}", t.note_count(), tr("notes", "Noten")),
            ),
            _ => (clock(0.0), String::new()),
        };
        let source = self.rec.source.index();
        let has_take = self.rec.take.is_some();
        self.with_state(|s| {
            s.set_rec_active(active);
            s.set_rec_source(source);
            s.set_rec_has_take(has_take);
            s.set_rec_playing(playing);
            s.set_rec_time(time.into());
            s.set_rec_info(info.into());
        });
    }

    /// Stops a running recording or playback when its page is left (except to choose a
    /// sound for it).
    pub(super) fn rec_page_left(&mut self, to: Page) {
        if matches!(to, Page::Soundfonts | Page::Instruments) || to == self.rec.source.page() {
            return;
        }
        self.rec_stop();
        self.rec_stop_playback();
    }

    // ------------------------------------------------------------ what the take sounds like

    /// Notes the current live sound (channel 0).
    pub(super) fn rec_live_program(&mut self) {
        if self.rec.active.is_none() {
            return;
        }
        let Some(sound) = self.store.state.last_sound.clone() else { return };
        let Some(i) = self.lib.soundfont_index(&sound.soundfont) else { return };
        let sf = &self.lib.soundfonts[i];
        let name = sf
            .instruments
            .iter()
            .find(|p| p.bank == sound.bank && p.program == sound.program)
            .map_or_else(|| tr("Piano", "Klavier"), |p| p.name.clone());
        let path = sf.path.clone();
        if let Some(a) = &mut self.rec.active {
            a.rec.program(Instant::now(), 0, path, sound.bank, sound.program, name);
        }
    }

    /// Notes the sounds and volumes of the accompaniment.
    pub(super) fn rec_jam_state(&mut self) {
        if self.rec.active.is_none() {
            return;
        }
        let Some((path, selections)) = self.jam_selections() else { return };
        let volumes = self.jam_volume_ccs();
        let Some(a) = &mut self.rec.active else { return };
        let now = Instant::now();
        for (ch, bank, program, name) in selections {
            a.rec.program(now, ch, path.clone(), bank, program, name);
        }
        for (ch, v) in volumes {
            a.rec.event(now, ch, Kind::Cc, CC_VOLUME, v);
        }
    }

    pub(super) fn rec_tempo(&mut self, bpm: f64) {
        if let Some(a) = &mut self.rec.active {
            a.rec.tempo(Instant::now(), bpm);
        }
    }

    // ------------------------------------------------------------ playback

    fn rec_play(&mut self) {
        if let Some(p) = &self.rec.playback {
            // The playback thread reports back and restores the sounds.
            p.stop();
            return;
        }
        if self.rec.active.is_some() {
            return;
        }
        let (Some(take), Some(synth)) = (self.rec.take.clone(), self.synth.clone()) else { return };
        match self.seq_mode {
            SeqMode::Jam => self.jam_stop(),
            SeqMode::Metronome => self.metro_stop(),
            SeqMode::Loop => self.loop_stop(),
            SeqMode::Idle => {}
        }
        self.rec.playback = Some(Playback::start(take, synth, || {
            let _ = slint::invoke_from_event_loop(|| {
                with_app(|app| app.rec_playback_done());
            });
        }));
        self.rec_refresh();
    }

    pub(super) fn rec_stop_playback(&mut self) {
        if let Some(p) = &self.rec.playback {
            p.stop();
        }
    }

    fn rec_playback_done(&mut self) {
        self.rec.playback = None;
        // Give the live sound back to channel 0 and reset the accompaniment volumes.
        if let Some(synth) = self.synth.clone() {
            if let Some(sound) = self.store.state.last_sound.clone() {
                if let Some(i) = self.lib.soundfont_index(&sound.soundfont) {
                    let _ = synth.load(&self.lib.soundfonts[i].path, sound.bank, sound.program);
                }
            }
            for ch in [0, crate::jam::CHORD_CH, crate::jam::BASS_CH, crate::seq::DRUM_CH] {
                synth.cc_ch(ch, CC_VOLUME, 100);
            }
            self.apply_mixer();
        }
        self.rec_refresh();
    }

    // ------------------------------------------------------------ export

    fn rec_export_midi(&mut self) {
        let Some(take) = &self.rec.take else { return };
        let out = looper::exports_dir(&self.root).join(format!("{}.mid", looper::file_stem(&self.rec.name)));
        match recorder::export_midi(take, &self.rec.name, &out) {
            Ok(()) => self.show_message(format!("{} {}", tr("MIDI saved:", "MIDI gespeichert:"), out.display())),
            Err(e) => self.show_message(format!("{}: {e:#}", tr("Export failed", "Export fehlgeschlagen"))),
        }
    }

    fn rec_export_wav(&mut self) {
        if self.rec.exporting {
            return;
        }
        let Some(take) = self.rec.take.clone() else { return };
        let m = &self.store.state.mixer;
        let mix = RenderMix { volume: m.volume, reverb: m.reverb, chorus: m.chorus };
        let out = looper::exports_dir(&self.root).join(format!("{}.wav", looper::file_stem(&self.rec.name)));
        self.rec.exporting = true;
        let text = format!("{} „{}“ …", tr("Exporting", "Exportiere"), self.rec.name);
        self.with_state(|s| {
            s.set_loading(true);
            s.set_loading_text(text.into());
        });
        std::thread::spawn(move || {
            let result = recorder::export_wav(&take, &mix, &out).map(|_| out).map_err(|e| format!("{e:#}"));
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    app.rec.exporting = false;
                    app.with_state(|s| s.set_loading(false));
                    match result {
                        Ok(path) => app.show_message(format!("{} {}", tr("WAV saved:", "WAV gespeichert:"), path.display())),
                        Err(e) => app.show_message(format!("{}: {e}", tr("Export failed", "Export fehlgeschlagen"))),
                    }
                });
            });
        });
    }

    pub(super) fn rec_discard(&mut self) {
        self.rec_stop_playback();
        self.rec.take = None;
        self.rec_refresh();
    }

    pub(super) fn rec_shutdown(&mut self) {
        self.rec_stop_playback();
    }
}
