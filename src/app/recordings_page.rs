//! Recordings: the dialog that asks for a file name whenever a recording is saved, and the
//! page that lists, plays, renames and deletes the files in the recordings folder.

use std::path::PathBuf;
use std::time::SystemTime;

use super::{App, Confirm, model, with_app};
use crate::i18n::{self, tr};
use crate::looper::{self, Loop};
use crate::recorder::Playback;
use crate::recordings::{self, Entry, FileKind};
use crate::video::Player;
use crate::{AppState, RecordingRow};

/// What the file name dialog is for.
pub enum SaveTarget {
    /// The take of the play page or jam session as MIDI or WAV.
    Take(FileKind),
    /// A loop of the loop station, rendered as WAV.
    LoopWav(Box<Loop>),
    /// The open loop of the loop station, saved for the first time.
    Loop,
    /// A new name for a file in the recordings folder.
    Rename(PathBuf),
}

impl SaveTarget {
    /// File extension with the dot; loops are not shown as files.
    fn ext(&self) -> String {
        match self {
            SaveTarget::Take(kind) => format!(".{}", kind.ext()),
            SaveTarget::LoopWav(_) => format!(".{}", FileKind::Wav.ext()),
            SaveTarget::Loop => String::new(),
            SaveTarget::Rename(path) => path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy())),
        }
    }
}

pub struct SaveDialog {
    target: SaveTarget,
    name: String,
}

enum Playing {
    Wav(Player),
    Midi(Playback),
}

#[derive(Default)]
pub struct RecordingsSession {
    entries: Vec<Entry>,
    /// Indices into `entries` in the shown order (row ids).
    shown: Vec<usize>,
    /// 0 = newest first, 1 = by name.
    sort: i32,
    /// 0 = all, 1 = WAV, 2 = MIDI.
    filter: i32,
    playing: Option<(PathBuf, Playing)>,
}

pub fn connect(s: &AppState) {
    macro_rules! cb {
        ($setter:ident, |$($arg:ident),*| $body:expr) => {
            s.$setter(move |$($arg),*| { with_app(|app: &mut App| $body(app)); });
        };
    }
    cb!(on_save_name_edited, |t| |app: &mut App| app.save_name_edited(&t));
    cb!(on_save_ok, | | |app: &mut App| app.save_ok());
    cb!(on_save_cancel, | | |app: &mut App| app.save_close());
    cb!(on_recs_play, |i| |app: &mut App| app.recs_play(i as usize));
    cb!(on_recs_rename, |i| |app: &mut App| app.recs_rename(i as usize));
    cb!(on_recs_delete, |i| |app: &mut App| app.recs_ask_delete(i as usize));
    cb!(on_recs_set_sort, |v| |app: &mut App| app.recs_set(|r| r.sort = v));
    cb!(on_recs_set_filter, |v| |app: &mut App| app.recs_set(|r| r.filter = v));
}

/// "03.12.2026, 18:42" (German) or "2026-12-03 18:42".
fn file_date(t: SystemTime) -> String {
    let local: chrono::DateTime<chrono::Local> = t.into();
    if i18n::is_german() { local.format("%d.%m.%Y, %H:%M").to_string() } else { local.format("%Y-%m-%d %H:%M").to_string() }
}

/// Start of a suggested file name: date and time, sortable ("2026-12-03 18.42").
pub fn name_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H.%M").to_string()
}

impl App {
    // ------------------------------------------------------------ file name dialog

    /// Asks for a file name (with a suggestion) before `target` is saved.
    pub(super) fn open_save(&mut self, target: SaveTarget, suggestion: String) {
        let (title, action) = match &target {
            SaveTarget::Take(FileKind::Midi) => (tr("Save as MIDI", "Als MIDI speichern"), tr("Save", "Speichern")),
            SaveTarget::Take(FileKind::Wav) => (tr("Save as WAV", "Als WAV speichern"), tr("Save", "Speichern")),
            SaveTarget::LoopWav(_) => (tr("Save loop as WAV", "Loop als WAV speichern"), tr("Save", "Speichern")),
            SaveTarget::Loop => (tr("Save loop", "Loop speichern"), tr("Save", "Speichern")),
            SaveTarget::Rename(_) => (tr("Rename recording", "Aufnahme umbenennen"), tr("Rename", "Umbenennen")),
        };
        let hint = match &target {
            SaveTarget::Loop => tr("Name of the loop:", "Name des Loops:"),
            _ => tr("File name in the Recordings folder:", "Dateiname im Ordner Aufnahmen:"),
        };
        let ext = target.ext();
        let name = recordings::clean_name(&suggestion);
        self.save = Some(SaveDialog { target, name: name.clone() });
        self.release_screen_keys();
        self.with_state(|s| {
            s.set_save_title(title.into());
            s.set_save_action(action.into());
            s.set_save_hint(hint.into());
            s.set_save_ext(ext.into());
            s.set_save_name(name.into());
            s.set_save_open(true);
        });
        self.save_refresh_exists();
    }

    fn save_name_edited(&mut self, text: &str) {
        let Some(d) = &mut self.save else { return };
        // Characters a file name cannot have are replaced when saving.
        d.name = text.to_string();
        self.save_refresh_exists();
    }

    /// The file the dialog would write, if the name is usable.
    fn save_path(&self) -> Option<PathBuf> {
        let d = self.save.as_ref()?;
        let name = recordings::clean_name(&d.name);
        if name.is_empty() {
            return None;
        }
        Some(match &d.target {
            SaveTarget::Rename(old) => old.with_file_name(format!("{name}{}", d.target.ext())),
            SaveTarget::Take(kind) => recordings::path_for(&self.root, &name, *kind),
            SaveTarget::LoopWav(_) => recordings::path_for(&self.root, &name, FileKind::Wav),
            SaveTarget::Loop => looper::loop_path(&self.root, &name),
        })
    }

    fn save_refresh_exists(&self) {
        let path = self.save_path();
        let unchanged = matches!((&self.save, &path), (Some(SaveDialog { target: SaveTarget::Rename(old), .. }), Some(p)) if p == old);
        let exists = path.is_some_and(|p| p.exists()) && !unchanged;
        let rename = matches!(self.save, Some(SaveDialog { target: SaveTarget::Rename(_), .. }));
        let empty = self.save.as_ref().is_some_and(|d| recordings::clean_name(&d.name).is_empty());
        let warning = if empty {
            tr("Please enter a name.", "Bitte einen Namen eingeben.")
        } else if exists && rename {
            tr("A recording with this name already exists.", "Eine Aufnahme mit diesem Namen gibt es schon.")
        } else if exists {
            tr("A file with this name exists and will be replaced.", "Eine Datei mit diesem Namen gibt es schon – sie wird ersetzt.")
        } else {
            String::new()
        };
        let blocked = empty || (exists && rename);
        self.with_state(|s| {
            s.set_save_warning(warning.into());
            s.set_save_blocked(blocked);
        });
    }

    pub(super) fn save_close_public(&mut self) {
        self.save_close();
    }

    fn save_close(&mut self) {
        self.save = None;
        self.with_state(|s| s.set_save_open(false));
    }

    fn save_ok(&mut self) {
        let Some(path) = self.save_path() else { return };
        let Some(dialog) = self.save.take() else { return };
        let title = recordings::clean_name(&dialog.name);
        match dialog.target {
            SaveTarget::Rename(old) => {
                if path != old && path.exists() {
                    // Keep the dialog open: the user has to choose another name.
                    self.save = Some(SaveDialog { target: SaveTarget::Rename(old), name: dialog.name });
                    return;
                }
                match recordings::rename(&old, &title) {
                    Ok(_) => self.show_message(format!("{} „{title}“", tr("Renamed to", "Umbenannt in"))),
                    Err(e) => self.show_message(format!("{}: {e:#}", tr("Renaming failed", "Umbenennen fehlgeschlagen"))),
                }
                self.recs_reload();
            }
            SaveTarget::Take(FileKind::Midi) => self.rec_write_midi(&title, path),
            SaveTarget::Take(FileKind::Wav) => self.rec_write_wav(&title, path),
            SaveTarget::LoopWav(lp) => self.export_loop(*lp, path),
            SaveTarget::Loop => self.loop_save_as(title),
        }
        self.with_state(|s| s.set_save_open(false));
    }

    /// Message after a recording was written.
    pub(super) fn saved_message(&mut self, path: &std::path::Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.show_message(format!("{} „{name}“", tr("Saved in Recordings:", "Gespeichert unter Aufnahmen:")));
        self.recs_reload();
    }

    // ------------------------------------------------------------ recordings page

    pub(super) fn recs_opened(&mut self) {
        self.recs_reload();
    }

    pub(super) fn recs_left(&mut self) {
        self.recs_stop();
    }

    fn recs_set(&mut self, f: impl FnOnce(&mut RecordingsSession)) {
        f(&mut self.recs);
        self.recs.sort = self.recs.sort.clamp(0, 1);
        self.recs.filter = self.recs.filter.clamp(0, 2);
        self.recs_reload();
    }

    /// Reads the folder again and shows it.
    fn recs_reload(&mut self) {
        self.recs.entries = recordings::list(&self.root);
        let r = &self.recs;
        let mut shown: Vec<usize> = (0..r.entries.len())
            .filter(|&i| match r.filter {
                1 => r.entries[i].kind == FileKind::Wav,
                2 => r.entries[i].kind == FileKind::Midi,
                _ => true,
            })
            .collect();
        if r.sort == 1 {
            shown.sort_by(|&a, &b| crate::library::natural_cmp(&r.entries[a].name.to_lowercase(), &r.entries[b].name.to_lowercase()));
        }
        self.recs.shown = shown;
        self.recs_refresh();
    }

    fn recs_refresh(&self) {
        let r = &self.recs;
        let playing = r.playing.as_ref().map(|(p, _)| p.clone());
        let (position, length) = self.recs_position();
        let rows: Vec<RecordingRow> = r
            .shown
            .iter()
            .enumerate()
            .map(|(row, &i)| {
                let e = &r.entries[i];
                let is_playing = playing.as_ref() == Some(&e.path);
                let mut parts = vec![if e.kind == FileKind::Wav { "WAV".to_string() } else { "MIDI".to_string() }];
                if let Some(d) = e.duration {
                    parts.push(i18n::duration(d));
                }
                parts.push(if e.size < 1 << 20 { format!("{} KB", e.size.div_ceil(1024)) } else { i18n::size(e.size) });
                parts.push(file_date(e.modified));
                RecordingRow {
                    id: row as i32,
                    title: e.name.clone().into(),
                    subtitle: parts.join(" · ").into(),
                    kind: if e.kind == FileKind::Wav { 0 } else { 1 },
                    playing: is_playing,
                    progress: if is_playing && length > 0.0 { (position / length) as f32 } else { 0.0 },
                    time: if is_playing { format!("{} / {}", i18n::duration(position), i18n::duration(length)).into() } else { Default::default() },
                }
            })
            .collect();
        let total: u64 = r.entries.iter().map(|e| e.size).sum();
        let count = r.entries.len();
        let summary = format!(
            "{count} {} · {} · {}",
            if count == 1 { tr("file", "Datei") } else { tr("files", "Dateien") },
            i18n::size(total),
            recordings::dir(&self.root).display()
        );
        let (sort, filter) = (r.sort, r.filter);
        self.with_state(|s| {
            s.set_recs(model(rows));
            s.set_recs_summary(summary.into());
            s.set_recs_sort(sort);
            s.set_recs_filter(filter);
            s.set_recs_empty(count == 0);
        });
    }

    fn recs_position(&self) -> (f64, f64) {
        match &self.recs.playing {
            Some((_, Playing::Wav(p))) => (p.position().unwrap_or(0.0), p.duration().unwrap_or(0.0)),
            Some((_, Playing::Midi(p))) => (p.position(), p.duration),
            None => (0.0, 0.0),
        }
    }

    fn recs_entry(&self, row: usize) -> Option<&Entry> {
        self.recs.shown.get(row).and_then(|&i| self.recs.entries.get(i))
    }

    fn recs_play(&mut self, row: usize) {
        let Some(entry) = self.recs_entry(row).cloned() else { return };
        let same = self.recs.playing.as_ref().is_some_and(|(p, _)| *p == entry.path);
        self.recs_stop();
        if same {
            return;
        }
        match entry.kind {
            FileKind::Wav => match Player::open(&entry.path, 0.0, |_| {}) {
                Ok(p) => self.recs.playing = Some((entry.path, Playing::Wav(p))),
                Err(e) => self.show_message(format!("{}: {e:#}", tr("Playback failed", "Wiedergabe fehlgeschlagen"))),
            },
            FileKind::Midi => self.recs_play_midi(entry.path),
        }
        self.recs_refresh();
    }

    /// Plays a MIDI file with the General MIDI SoundFont (or the live sound without one).
    fn recs_play_midi(&mut self, path: PathBuf) {
        let data = match std::fs::read(&path).map_err(anyhow::Error::from).and_then(|b| recordings::parse_midi(&b)) {
            Ok(d) => d,
            Err(e) => {
                self.show_message(format!("{}: {e:#}", tr("Playback failed", "Wiedergabe fehlgeschlagen")));
                return;
            }
        };
        let Some(synth) = self.synth.clone() else { return };
        let gm = self.backing_font().map(|b| self.lib.soundfonts[b].path.clone());
        let live = self.store.state.last_sound.clone().and_then(|s| {
            let i = self.lib.soundfont_index(&s.soundfont)?;
            Some((self.lib.soundfonts[i].path.clone(), s.bank, s.program))
        });
        let fonts: Vec<PathBuf> = gm.iter().cloned().chain(live.iter().map(|l| l.0.clone())).collect();
        if fonts.is_empty() {
            return;
        }
        self.load_fonts_then(fonts, move |app| {
            let take = data.into_take(|ch, program| match (&gm, &live) {
                (Some(gm), _) => (gm.clone(), recordings::gm_bank(ch), program as u16, String::new()),
                (None, Some((sf, bank, prog))) => (sf.clone(), *bank, *prog, String::new()),
                (None, None) => unreachable!("checked above"),
            });
            let playback = Playback::start(take, synth, || {
                let _ = slint::invoke_from_event_loop(|| {
                    with_app(|app| app.recs_midi_done());
                });
            });
            app.recs.playing = Some((path, Playing::Midi(playback)));
            app.recs_refresh();
        });
    }

    fn recs_midi_done(&mut self) {
        if matches!(self.recs.playing, Some((_, Playing::Midi(_)))) {
            self.recs.playing = None;
        }
        self.restore_live_sound();
        self.recs_refresh();
    }

    pub(super) fn recs_stop(&mut self) {
        match self.recs.playing.take() {
            Some((_, Playing::Midi(p))) => {
                // The playback thread reports back and restores the sounds.
                p.stop();
            }
            Some((_, Playing::Wav(_))) | None => {}
        }
    }

    /// Progress of the playing file (called from the periodic timer).
    pub(super) fn tick_recs(&mut self) {
        let Some((_, playing)) = &self.recs.playing else { return };
        if let Playing::Wav(p) = playing {
            if let Some(crate::video::Event::Eos | crate::video::Event::Error(_)) = p.poll_event() {
                self.recs.playing = None;
            }
        }
        self.recs_refresh();
    }

    fn recs_rename(&mut self, row: usize) {
        let Some(entry) = self.recs_entry(row).cloned() else { return };
        self.recs_stop();
        self.open_save(SaveTarget::Rename(entry.path), entry.name);
    }

    fn recs_ask_delete(&mut self, row: usize) {
        let Some(entry) = self.recs_entry(row).cloned() else { return };
        self.recs_stop();
        self.ask_confirm(Confirm::DeleteRecording(entry.path));
    }

    pub(super) fn recs_delete(&mut self, path: &std::path::Path) {
        if let Err(e) = std::fs::remove_file(path) {
            self.show_message(format!("{}: {e}", tr("Deleting failed", "Löschen fehlgeschlagen")));
        }
        self.recs_reload();
    }
}
