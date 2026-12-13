//! Application controller: connects the UI with library, state, synth, MIDI and video.

mod achievements;
mod cat;
mod home_page;
mod jam_page;
mod keyboard;
mod loop_page;
mod metronome;
mod recording;
mod recordings_page;
mod rhythm_page;
mod scales_page;
mod stats_chart;
mod stats_page;
mod trainer_page;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::i18n::{self, tr};
use crate::library::{self, CourseType, LessonKind, Library};
use crate::midi::Midi;
use crate::seq::Sequencer;
use crate::state::{KeyNames, LessonProgress, SoundRef, Store};
use crate::synth::{AudioConfig, Synth};
use crate::video::Player;
use crate::score::{Score, Written, staff_of};
use crate::{AppState, AppWindow, LessonRow, Page, PianoKey, ScoreBar, ScoreChord, ScoreStem, StaffNote, Tile, chord};

pub use keyboard::winit_event;

const LOWEST_KEY: u8 = 21; // A0
const HIGHEST_KEY: u8 = 108; // C8
const DONE_RATIO: f64 = 0.95;
const SAVE_INTERVAL: Duration = Duration::from_secs(5);
const SPEEDS: [f64; 4] = [1.0, 0.75, 0.5, 1.25];

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Decoded cover images. Decoding all of them takes long enough to freeze the window.
    static COVERS: RefCell<HashMap<PathBuf, (Image, bool)>> = RefCell::default();
}

/// Runs `f` with the app controller (UI thread only).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.borrow_mut().as_mut().map(f))
}

/// Action waiting for confirmation in the dialog.
enum Confirm {
    ResetLesson(usize),
    ResetCourse,
    /// Progress of every course and tutorial.
    ResetAllProgress,
    DeleteLoop(PathBuf),
    DeleteRecording(PathBuf),
    ResetStats,
    DiscardLoop(loop_page::LoopAction),
    DiscardTake,
    PowerOff,
}

/// What the sequencer is currently used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeqMode {
    Idle,
    Jam,
    Loop,
    /// Metronome of the play page.
    Metronome,
    /// Rhythm trainer (metronome and the rhythm).
    Rhythm,
}

struct PlayingLesson {
    course: usize,
    lesson: usize,
    player: Option<Player>,
    last_save: Instant,
    loop_a: Option<f64>,
    loop_b: Option<f64>,
}

struct App {
    ui: slint::Weak<AppWindow>,
    root: PathBuf,
    audio_device: String,
    lib: Library,
    store: Store,
    synth: Option<Arc<Synth>>,
    midi: Option<Midi>,
    open_soundfont: usize,
    course: Option<usize>,
    playing: Option<PlayingLesson>,
    confirm: Option<Confirm>,
    history: Vec<Page>,
    dirty: bool,
    message_until: Option<Instant>,
    /// End of the achievement notification.
    achievement_until: Option<Instant>,
    /// When the cat has left the keyboard.
    cat_until: Option<Instant>,
    keys_model: Rc<VecModel<PianoKey>>,
    /// MIDI note -> row in `keys_model`.
    key_rows: Vec<Option<usize>>,
    /// What was played on the play page and the columns before the current one.
    score: Score,
    score_model: Rc<VecModel<ScoreChord>>,
    /// What `score_model` and the current column show.
    score_past: Vec<Written>,
    score_now: Option<Written>,
    midi_poll_tick: u32,
    /// On-screen keyboard touch handling.
    kb: keyboard::ScreenKeyboard,
    /// Page to return to after choosing a sound (jam session, loop station).
    sound_return: Option<Page>,
    seq: Option<Sequencer>,
    seq_mode: SeqMode,
    jam: jam_page::JamSession,
    looper: loop_page::LoopSession,
    stats: stats_page::StatsSession,
    chart: stats_chart::ChartSession,
    trainer: trainer_page::TrainerSession,
    rec: recording::RecSession,
    /// Search text and status filter of the Learn page (0 = all, 2 = started, 3 = completed).
    learn_query: String,
    learn_filter: i32,
    /// Open file name dialog.
    save: Option<recordings_page::SaveDialog>,
    recs: recordings_page::RecordingsSession,
    scales: scales_page::ScalesSession,
    rhythm: rhythm_page::RhythmSession,
    /// Runs after SoundFonts finished loading in the background.
    after_load: Option<Box<dyn FnOnce(&mut App)>>,
}

/// `root_override` is the media folder from the command line or `KLIMPA_ROOT`; without it
/// the folder chosen in the settings or the default folder is used.
pub fn setup(ui: &AppWindow, root_override: Option<PathBuf>) {
    let state_path = crate::paths::state_file();
    // Older versions started in the media folder (or got it as argument) and kept the
    // state there: on the first start take it over and remember that folder.
    let first_start = !state_path.exists();
    let legacy_root = root_override.clone().or_else(|| std::env::current_dir().ok());
    let adopted = legacy_root.as_deref().is_some_and(|r| crate::paths::adopt_legacy_state(r, &state_path));
    let mut store = Store::load(&state_path);
    if let Some(r) = legacy_root.as_deref().filter(|r| first_start && (adopted || crate::paths::looks_like_media_root(r))) {
        store.state.media_root = Some(crate::paths::absolute(r));
        store.save();
    }
    let root_fixed = root_override.is_some();
    let root = root_override
        .or_else(|| store.state.media_root.clone())
        .unwrap_or_else(crate::paths::default_media_root);
    let root = crate::paths::absolute(&root);
    if let Err(e) = crate::paths::prepare_media_root(&root) {
        eprintln!("could not create media folder {}: {e}", root.display());
    }
    crate::recordings::migrate_exports(&root);
    i18n::set_language(&store.state.language);

    let audio = AudioConfig::from_env();
    let synth = match Synth::new(&audio) {
        Ok(s) => Some(Arc::new(s)),
        Err(e) => {
            eprintln!("audio disabled: {e:#}");
            None
        }
    };

    let ui_weak = ui.as_weak();
    let midi = synth.clone().map(|synth| {
        // Coalesce MIDI events: at most one pending UI refresh at a time.
        let pending = Arc::new(AtomicBool::new(false));
        Midi::new(synth, move || {
            if !pending.swap(true, Ordering::AcqRel) {
                let pending = pending.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    pending.store(false, Ordering::Release);
                    with_app(|app| app.refresh_keys());
                });
            }
        })
    });

    let (keys_model, key_rows) = build_keyboard();
    let seq = synth.clone().map(Sequencer::new);
    let mut app = App {
        ui: ui_weak,
        audio_device: audio.device.clone(),
        lib: Library::scan(&root),
        root,
        store,
        synth,
        midi,
        open_soundfont: 0,
        course: None,
        playing: None,
        confirm: None,
        history: Vec::new(),
        dirty: false,
        message_until: None,
        achievement_until: None,
        cat_until: None,
        keys_model,
        key_rows,
        score: Score::default(),
        score_model: Rc::default(),
        score_past: Vec::new(),
        score_now: None,
        midi_poll_tick: 0,
        kb: keyboard::ScreenKeyboard::new(LOWEST_KEY, HIGHEST_KEY),
        sound_return: None,
        seq,
        seq_mode: SeqMode::Idle,
        jam: jam_page::JamSession::default(),
        looper: loop_page::LoopSession::default(),
        stats: stats_page::StatsSession::new(0),
        chart: stats_chart::ChartSession::default(),
        trainer: trainer_page::TrainerSession::default(),
        rec: recording::RecSession::default(),
        learn_query: String::new(),
        learn_filter: 0,
        save: None,
        recs: recordings_page::RecordingsSession::default(),
        scales: scales_page::ScalesSession::default(),
        rhythm: rhythm_page::RhythmSession::default(),
        after_load: None,
    };

    let s = ui.global::<AppState>();
    s.set_keys(ModelRc::from(app.keys_model.clone()));
    s.set_score_past(ModelRc::from(app.score_model.clone()));
    s.set_version(env!("CARGO_PKG_VERSION").into());
    s.set_media_root(app.root.display().to_string().into());
    s.set_media_root_fixed(root_fixed);
    s.set_audio_device(if app.synth.is_some() {
        app.audio_device.clone().into()
    } else {
        tr("not available", "nicht verfügbar").into()
    });
    if app.synth.is_none() {
        app.show_message(tr("Audio output could not be opened", "Audioausgabe konnte nicht geöffnet werden"));
    }
    let missing = crate::video::missing_elements();
    if !missing.is_empty() {
        eprintln!("missing GStreamer elements: {}", missing.join(", "));
        app.show_message(format!(
            "{}: {}",
            tr("Video playback needs GStreamer plugins", "Für Videos fehlen GStreamer-Plugins"),
            missing.join(", ")
        ));
    }

    app.apply_mixer();
    app.refresh_all();
    app.metro_refresh();
    app.rec_refresh();
    app.restore_sound();
    if let Some(midi) = app.midi.as_mut() {
        midi.poll();
    }
    app.refresh_status();

    APP.with(|cell| *cell.borrow_mut() = Some(app));
    connect_callbacks(ui);
    start_timer();
    start_transport_timer();
    if let Ok(dir) = std::env::var("KLIMPA_SNAPSHOT_DIR") {
        start_snapshot_tour(PathBuf::from(dir));
    }
}

/// Development aid: walks through all screens, saves a PNG of each and quits.
fn start_snapshot_tour(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let step = Rc::new(RefCell::new(0usize));
    let timer = Box::leak(Box::new(Timer::default()));
    timer.start(TimerMode::Repeated, Duration::from_millis(2500), move || {
        let mut n = step.borrow_mut();
        // Capture the previous step after it had time to render.
        if *n > 0 {
            let prev = SNAP_NAMES[*n - 1];
            if let Some(ui) = with_app(|app| app.ui()).flatten() {
                if let Ok(buf) = ui.window().take_snapshot() {
                    let _ = save_png(&dir.join(format!("{prev}.png")), &buf);
                }
            }
        }
        let name = with_app(|app| {
            let name = match *n {
                0 => "01-home",
                1 => { app.navigate(Page::Soundfonts, true); "02-soundfonts" }
                2 => { app.open_soundfont(0); "03-instruments" }
                3 => {
                    app.navigate(Page::Play, true);
                    // With the metronome first, then without: (start, end) in ms.
                    let quarter = Some(Duration::from_millis(500));
                    let song: [(u64, u64, &[u8], Option<Duration>); 11] = [
                        (0, 2000, &[45, 64, 69, 72], quarter), (2000, 2500, &[76], quarter),
                        (2500, 2750, &[74], quarter), (2750, 3000, &[71], quarter),
                        (3000, 3125, &[60], quarter), (3125, 3500, &[65], quarter),
                        (3500, 5000, &[50, 66, 69, 72, 74], quarter), (5000, 6000, &[43, 71], quarter),
                        (6000, 6400, &[48, 64, 67], None), (6500, 6800, &[48, 72], None), (7000, 8000, &[48, 74], None),
                    ];
                    let start = Instant::now() - Duration::from_millis(8500);
                    for (i, &(from, to, notes, quarter)) in song.iter().enumerate() {
                        let new_column = app.score.update(notes, start + Duration::from_millis(from), quarter);
                        app.refresh_score(new_column);
                        // The bass of the last columns is held.
                        let held: &[u8] = if (8..10).contains(&i) { &[48] } else { &[] };
                        app.score.update(held, start + Duration::from_millis(to), quarter);
                    }
                    if let Some(midi) = &app.midi {
                        let mut k = midi.keys.lock().unwrap();
                        for note in [48u8, 64, 67, 71] {
                            k.held_by_key[note as usize] = Some(note);
                        }
                    }
                    app.refresh_keys();
                    "04-play"
                }
                4 => { app.navigate(Page::Recordings, true); "05-recordings" }
                5 => { app.navigate(Page::Courses, true); "06-courses" }
                6 => { app.open_course(app.lib.courses.len().saturating_sub(1)); "07-course" }
                7 => { app.ask_confirm(Confirm::ResetCourse); "08-reset" }
                8 => { app.cancel_confirm(); app.navigate(Page::Settings, true); "09-settings" }
                9 => {
                    app.navigate(Page::Jam, true);
                    app.set_key_hints(&[0, 4, 7]);
                    "10-jam"
                }
                10 => { app.navigate(Page::Looper, true); "11-looper" }
                11 => {
                    app.loop_run(loop_page::LoopAction::Open { index: 0, play: false, show: true });
                    "12-loop-tracks"
                }
                12 => { app.navigate(Page::Loops, true); "13-loops" }
                13 => { app.navigate(Page::Stats, true); "14-stats" }
                14 => { app.set_key_hints(&[]); app.trainer_demo(0); "15-trainer-levels" }
                15 => { app.trainer_demo(1); "16-trainer-intro" }
                16 => { app.trainer_demo(2); "17-trainer-hint" }
                17 => { app.trainer_demo(3); "18-trainer-success" }
                18 => { app.trainer_demo(4); "19-trainer-result" }
                19 => { app.trainer_left(); app.scales_demo(0); "20-scales" }
                20 => { app.scales_demo(1); "21-scales-run" }
                21 => { app.scales_demo(2); "22-scales-result" }
                22 => { app.rhythm_demo(0); "23-rhythm" }
                23 => { app.rhythm_demo(1); "24-rhythm-exercise" }
                24 => { app.rhythm_demo(2); "25-rhythm-result" }
                25 => {
                    app.navigate(Page::Courses, true);
                    app.learn_search("a");
                    app.with_state(|s| s.set_learn_query("a".into()));
                    app.learn_set_filter(2);
                    "26-learn-filter"
                }
                26 => {
                    app.learn_search("");
                    app.with_state(|s| s.set_learn_query("".into()));
                    app.learn_set_filter(0);
                    app.navigate(Page::Jam, true);
                    app.store.state.jam.scale = 1;
                    app.refresh_jam_public();
                    "27-jam-scale"
                }
                27 => { app.navigate(Page::Recordings, true); "28-recordings" }
                28 => {
                    app.open_save(recordings_page::SaveTarget::Take(crate::recordings::FileKind::Wav), format!("{} Yamaha Grand", recordings_page::name_stamp()));
                    "29-save-dialog"
                }
                29 => {
                    app.save_close_public();
                    app.navigate(Page::Stats, true);
                    app.with_state(|s| s.set_stats_tab(1));
                    app.achievement_notice(&[tr("Warmed up", "Warmgespielt")]);
                    "30-achievements"
                }
                30 => {
                    app.with_state(|s| {
                        s.set_stats_tab(0);
                        s.set_stats_view(1);
                    });
                    app.chart_demo();
                    "31-stats-year"
                }
                31 => { app.play_lesson(0, 0); "32-player" }
                32 => { app.navigate(Page::MediaHelp, true); "33-media-help" }
                _ => { let _ = slint::quit_event_loop(); "" }
            };
            name.to_string()
        })
        .unwrap_or_default();
        let _ = name;
        *n += 1;
    });
}

const SNAP_NAMES: [&str; 33] = [
    "01-home", "02-soundfonts", "03-instruments", "04-play", "05-recordings",
    "06-courses", "07-course", "08-reset", "09-settings", "10-jam", "11-looper", "12-loop-tracks",
    "13-loops", "14-stats", "15-trainer-levels", "16-trainer-intro", "17-trainer-hint",
    "18-trainer-success", "19-trainer-result", "20-scales", "21-scales-run", "22-scales-result",
    "23-rhythm", "24-rhythm-exercise", "25-rhythm-result", "26-learn-filter", "27-jam-scale",
    "28-recordings", "29-save-dialog", "30-achievements", "31-stats-year", "32-player", "33-media-help",
];

fn save_png(path: &std::path::Path, buf: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> anyhow::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, buf.width(), buf.height());
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(buf.as_bytes())?;
    Ok(())
}

pub fn shutdown() {
    with_app(|app| {
        app.save_playing_progress();
        app.flush_stats();
        app.playing = None;
        app.rec_shutdown();
        app.seq = None;
        app.store.save();
    });
    APP.with(|cell| cell.borrow_mut().take());
}

fn start_timer() {
    let timer = Box::leak(Box::new(Timer::default()));
    timer.start(TimerMode::Repeated, Duration::from_millis(250), || {
        with_app(|app| app.tick());
    });
}

/// Fast updates of beat/chord displays and recording while the sequencer runs.
fn start_transport_timer() {
    let timer = Box::leak(Box::new(Timer::default()));
    timer.start(TimerMode::Repeated, Duration::from_millis(30), || {
        with_app(|app| app.tick_transport());
    });
}

macro_rules! on {
    ($state:expr, $setter:ident, |$($arg:ident),*| $body:expr) => {
        $state.$setter(move |$($arg),*| {
            with_app(|app| {
                let _ = &app;
                $body(app)
            });
        });
    };
}

fn connect_callbacks(ui: &AppWindow) {
    let s = ui.global::<AppState>();
    on!(s, on_navigate, |page| |app: &mut App| app.navigate(page, true));
    on!(s, on_go_back, | | |app: &mut App| app.go_back());
    on!(s, on_open_soundfont_at, |i| |app: &mut App| app.open_soundfont(i as usize));
    on!(s, on_select_instrument, |i| |app: &mut App| app.select_instrument(i as usize));
    on!(s, on_toggle_instrument_favorite, |i| |app: &mut App| app.toggle_instrument_favorite(i as usize));
    on!(s, on_select_favorite, |i| |app: &mut App| app.select_favorite(i as usize));
    on!(s, on_toggle_favorite_at, |i| |app: &mut App| app.toggle_favorite_at(i as usize));
    on!(s, on_set_volume, |v| |app: &mut App| app.set_mixer(|m| m.volume = v));
    on!(s, on_set_reverb, |v| |app: &mut App| app.set_mixer(|m| m.reverb = v));
    on!(s, on_set_chorus, |v| |app: &mut App| app.set_mixer(|m| m.chorus = v));
    on!(s, on_keyboard_rect, |x, y, w, h, first, count| |app: &mut App| app.kb.set_rect(x, y, w, h, first, count));
    on!(s, on_keyboard_pointer, |kind, x, y| |app: &mut App| app.keyboard_pointer(kind, x, y));
    on!(s, on_open_course, |i| |app: &mut App| app.open_course(i as usize));
    on!(s, on_back_to_learn, | | |app: &mut App| app.back_to_learn());
    on!(s, on_continue_learning, | | |app: &mut App| app.continue_learning());
    on!(s, on_learn_search, |t| |app: &mut App| app.learn_search(&t));
    on!(s, on_learn_set_filter, |f| |app: &mut App| app.learn_set_filter(f));
    on!(s, on_play_lesson, |i| |app: &mut App| app.play_lesson_in_current_course(i as usize));
    on!(s, on_ask_reset_lesson, |i| |app: &mut App| app.ask_confirm(Confirm::ResetLesson(i as usize)));
    on!(s, on_ask_reset_course, | | |app: &mut App| app.ask_confirm(Confirm::ResetCourse));
    on!(s, on_toggle_lesson_done, |i| |app: &mut App| app.toggle_lesson_done(i as usize));
    on!(s, on_ask_reset_stats, | | |app: &mut App| app.ask_confirm(Confirm::ResetStats));
    on!(s, on_ask_reset_all_progress, | | |app: &mut App| app.ask_confirm(Confirm::ResetAllProgress));
    on!(s, on_confirm_ok, | | |app: &mut App| app.confirm_ok());
    on!(s, on_confirm_cancel, | | |app: &mut App| app.cancel_confirm());
    on!(s, on_player_toggle, | | |app: &mut App| app.player_toggle());
    on!(s, on_player_seek, |f| |app: &mut App| app.player_seek_fraction(f as f64));
    on!(s, on_player_skip, |d| |app: &mut App| app.player_skip(d as f64));
    on!(s, on_player_next, | | |app: &mut App| app.player_step(1));
    on!(s, on_player_prev, | | |app: &mut App| app.player_step(-1));
    on!(s, on_player_close, | | |app: &mut App| app.player_close());
    on!(s, on_player_speed, | | |app: &mut App| app.player_speed());
    on!(s, on_player_loop, | | |app: &mut App| app.player_loop());
    on!(s, on_player_toggle_done, | | |app: &mut App| app.player_toggle_done());
    home_page::connect(&s);
    stats_chart::connect(&s);
    jam_page::connect(&s);
    trainer_page::connect(&s);
    loop_page::connect(&s);
    recording::connect(&s);
    recordings_page::connect(&s);
    scales_page::connect(&s);
    rhythm_page::connect(&s);
    metronome::connect(&s);
    on!(s, on_set_german_notes, |g| |app: &mut App| app.set_german_notes(g));
    on!(s, on_set_key_names, |i| |app: &mut App| app.set_key_names(i));
    on!(s, on_set_language, |l| |app: &mut App| app.set_language(&l));
    on!(s, on_rescan, | | |app: &mut App| app.rescan());
    on!(s, on_choose_media_root, | | |app: &mut App| app.choose_media_root());
    on!(s, on_ask_power_off, | | |app: &mut App| app.ask_confirm(Confirm::PowerOff));
    s.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
}

/// 88 keys: white keys first (drawn below), then black keys.
fn build_keyboard() -> (Rc<VecModel<PianoKey>>, Vec<Option<usize>>) {
    let is_black = |n: u8| matches!(n % 12, 1 | 3 | 6 | 8 | 10);
    let mut whites = Vec::new();
    let mut blacks = Vec::new();
    let mut white_index = 0.0f32;
    for note in LOWEST_KEY..=HIGHEST_KEY {
        if is_black(note) {
            blacks.push((note, PianoKey { note: note as i32, pos: white_index - 0.31, black: true, on: false, hint: 0, ..Default::default() }));
        } else {
            whites.push((note, PianoKey { note: note as i32, pos: white_index, black: false, on: false, hint: 0, ..Default::default() }));
            white_index += 1.0;
        }
    }
    let mut rows = vec![None; 128];
    let mut keys = Vec::new();
    for (note, key) in whites.into_iter().chain(blacks) {
        rows[note as usize] = Some(keys.len());
        keys.push(key);
    }
    (Rc::new(VecModel::from(keys)), rows)
}

fn image_or_default(path: &Option<PathBuf>) -> (Image, bool) {
    match path.as_deref().map(Image::load_from_path) {
        Some(Ok(img)) => (img, true),
        _ => (Image::default(), false),
    }
}

/// Like `image_or_default`, but decodes every file only once. For covers that are shown again and again.
fn cover(path: &Option<PathBuf>) -> (Image, bool) {
    let Some(file) = path else { return Default::default() };
    COVERS.with_borrow_mut(|covers| covers.entry(file.clone()).or_insert_with(|| image_or_default(path)).clone())
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

impl App {
    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    fn with_state(&self, f: impl FnOnce(&AppState)) {
        if let Some(ui) = self.ui() {
            f(&ui.global::<AppState>());
        }
    }

    fn show_message(&mut self, text: String) {
        self.with_state(|s| s.set_message(text.into()));
        self.message_until = Some(Instant::now() + Duration::from_secs(4));
    }

    // ------------------------------------------------------------ periodic work

    fn tick(&mut self) {
        if self.message_until.is_some_and(|t| Instant::now() > t) {
            self.message_until = None;
            self.with_state(|s| s.set_message(SharedString::new()));
        }

        self.midi_poll_tick += 1;
        if self.midi_poll_tick % 8 == 0 {
            if let Some(midi) = self.midi.as_mut() {
                midi.poll();
            }
            self.refresh_status();
            self.tick_achievements();
            if self.dirty {
                self.dirty = false;
                self.store.save();
            }
        }

        self.tick_cat();
        self.tick_player();
        self.tick_stats();
        self.tick_trainer();
        self.tick_recs();
    }

    fn refresh_status(&self) {
        let midi_name = self.midi.as_ref().and_then(|m| m.connected_name()).map(str::to_string);
        let clock = chrono::Local::now().format("%H:%M").to_string();
        let (percent, charging) = battery().map_or((-1, false), |(p, c)| (p as i32, c));
        self.with_state(|s| {
            s.set_battery_percent(percent);
            s.set_battery_charging(charging);
            s.set_midi_connected(midi_name.is_some());
            s.set_midi_name(midi_name.unwrap_or_default().into());
            s.set_clock(clock.into());
        });
    }

    // ------------------------------------------------------------ navigation

    fn current_page(&self) -> Page {
        self.ui().map(|ui| ui.global::<AppState>().get_page()).unwrap_or(Page::Home)
    }

    fn navigate(&mut self, page: Page, remember: bool) {
        let current = self.current_page();
        if current == page {
            return;
        }
        if current == Page::Player {
            self.stop_player();
        }
        if current == Page::Trainer {
            self.trainer_left();
        }
        if current == Page::Recordings {
            self.recs_left();
        }
        if current == Page::Jam {
            self.jam_left();
        }
        if current == Page::Scales {
            self.scales_left();
        }
        if current == Page::Rhythm {
            self.rhythm_left();
        }
        self.release_screen_keys();
        let choosing_sound = matches!(page, Page::Soundfonts | Page::Instruments);
        if choosing_sound {
            if matches!(current, Page::Jam | Page::Looper) {
                self.sound_return = Some(current);
            }
        } else if page != Page::Jam && page != Page::Looper {
            self.sound_return = None;
        }
        self.rec_page_left(page);
        // Accompaniment, loops and the metronome keep playing while a sound is chosen.
        if !choosing_sound {
            if self.seq_mode == SeqMode::Metronome && page != Page::Play {
                self.metro_stop();
            }
            if self.seq_mode == SeqMode::Jam && page != Page::Jam {
                self.jam_stop();
            }
            if self.seq_mode == SeqMode::Loop && page != Page::Looper && page != Page::Loops {
                self.loop_stop();
            }
        }
        if remember && current != Page::Player {
            self.history.push(current);
            if self.history.len() > 20 {
                self.history.remove(0);
            }
        }
        match page {
            Page::Home => self.home_opened(),
            Page::Soundfonts => {
                self.refresh_soundfonts();
                self.refresh_favorites();
            }
            Page::Instruments => self.refresh_instruments(),
            Page::Play => {
                self.refresh_favorites();
                self.clear_score();
            }
            Page::Courses => self.refresh_courses(),
            Page::Course => self.refresh_course(),
            Page::Jam => self.jam_opened(),
            Page::Looper | Page::Loops => self.loop_opened(),
            Page::Stats => {
                self.chart_opened();
                self.refresh_stats();
            }
            Page::Trainer => self.trainer_opened(),
            Page::Recordings => self.recs_opened(),
            Page::Scales => self.scales_opened(),
            Page::Rhythm => self.rhythm_opened(),
            _ => {}
        }
        self.with_state(|s| s.set_page(page));
        if !choosing_sound {
            self.release_unused_fonts();
        }
    }

    // ------------------------------------------------------------ SoundFonts in memory

    /// SoundFonts that must stay loaded: the live sound plus what jam/loops use.
    fn needed_fonts(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let mut add = |name: &str| {
            if let Some(i) = self.lib.soundfont_index(name) {
                let p = self.lib.soundfonts[i].path.clone();
                if !paths.contains(&p) {
                    paths.push(p);
                }
            }
        };
        if let Some(s) = &self.store.state.last_sound {
            add(&s.soundfont);
        }
        let page = self.current_page();
        let in_jam = page == Page::Jam || self.seq_mode == SeqMode::Jam || self.sound_return == Some(Page::Jam);
        let in_loop = page == Page::Looper || page == Page::Loops || self.seq_mode == SeqMode::Loop || self.sound_return == Some(Page::Looper);
        if in_jam || in_loop || self.seq_mode == SeqMode::Metronome {
            if let Some(b) = self.backing_font() {
                add(&self.lib.soundfonts[b].file_name.clone());
            }
        }
        if in_loop {
            for t in &self.looper.lp.tracks {
                add(&t.sound.soundfont);
            }
        }
        paths
    }

    fn release_unused_fonts(&mut self) {
        // Never while something is loading in the background.
        if self.after_load.is_some() {
            return;
        }
        if let Some(synth) = &self.synth {
            synth.release_fonts_except(&self.needed_fonts());
        }
    }

    /// The General MIDI SoundFont used for accompaniment, drums and the metronome:
    /// the one with drum kits (bank 128) and the most melodic presets.
    fn backing_font(&self) -> Option<usize> {
        self.lib
            .soundfonts
            .iter()
            .enumerate()
            .filter(|(_, sf)| sf.instruments.iter().any(|i| i.bank == 128))
            .max_by_key(|(_, sf)| sf.instruments.iter().filter(|i| i.bank == 0).count())
            .map(|(i, _)| i)
    }

    /// Loads SoundFonts in the background (with the loading overlay), then runs `then`.
    fn load_fonts_then(&mut self, paths: Vec<PathBuf>, then: impl FnOnce(&mut App) + 'static) {
        let Some(synth) = self.synth.clone() else { return };
        let missing: Vec<PathBuf> = paths.into_iter().filter(|p| !synth.has_font(p)).collect();
        if missing.is_empty() {
            then(self);
            return;
        }
        if self.after_load.is_some() {
            return;
        }
        self.after_load = Some(Box::new(then));
        let names: Vec<String> = missing
            .iter()
            .map(|p| p.file_stem().unwrap_or_default().to_string_lossy().replace(['_', '-'], " "))
            .collect();
        let text = format!("{} {} …", tr("Loading", "Lade"), names.join(", "));
        self.with_state(|s| {
            s.set_loading(true);
            s.set_loading_text(text.into());
        });
        std::thread::spawn(move || {
            let errors: Vec<String> = missing
                .iter()
                .filter_map(|p| synth.ensure_font(p).err().map(|e| format!("{e:#}")))
                .collect();
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    app.with_state(|s| s.set_loading(false));
                    let then = app.after_load.take();
                    if let Some(e) = errors.first() {
                        app.show_message(e.clone());
                    } else if let Some(then) = then {
                        then(app);
                    }
                    app.apply_mixer();
                });
            });
        });
    }

    fn go_back(&mut self) {
        if let Some(page) = self.history.pop() {
            self.navigate(page, false);
        } else if self.current_page() != Page::Home {
            self.navigate(Page::Home, false);
        }
    }

    // ------------------------------------------------------------ models

    fn refresh_all(&mut self) {
        self.refresh_soundfonts();
        self.refresh_favorites();
        self.refresh_current_sound();
        self.refresh_courses();
        self.refresh_continue();
        self.refresh_keys();
        self.refresh_score_names();
        self.refresh_trainer_levels();
        let state = &self.store.state;
        let (german, lang) = (state.german_note_names, state.language.clone());
        let key_names = state.key_names as i32;
        let m = state.mixer.clone();
        let (scales_total, rhythm_total) = (self.scales_stars_total(), self.rhythm_stars_total());
        self.with_state(|s| {
            s.set_scales_stars_total(scales_total.into());
            s.set_rhythm_stars_total(rhythm_total.into());
            s.set_german_notes(german);
            s.set_key_names(key_names);
            s.set_language(lang.into());
            s.set_volume(m.volume);
            s.set_reverb(m.reverb);
            s.set_chorus(m.chorus);
        });
    }

    fn is_current(&self, sound: &SoundRef) -> bool {
        self.store.state.last_sound.as_ref() == Some(sound)
    }

    fn sound_tile(&self, sound: &SoundRef, id: usize) -> Option<Tile> {
        let sf = &self.lib.soundfonts[self.lib.soundfont_index(&sound.soundfont)?];
        let inst = sf.instruments.iter().find(|i| i.bank == sound.bank && i.program == sound.program)?;
        let (image, has_image) = cover(if inst.image.is_some() { &inst.image } else { &sf.image });
        Some(Tile {
            id: id as i32,
            title: inst.name.clone().into(),
            subtitle: sf.title.clone().into(),
            image,
            has_image,
            icon: library::icon_for_instrument(&inst.name, inst.bank, inst.program),
            color: library::color_for(&inst.name),
            active: self.is_current(sound),
            favorite: self.store.is_favorite(sound),
            ..Default::default()
        })
    }

    fn refresh_soundfonts(&mut self) {
        let current_sf = self.store.state.last_sound.as_ref().map(|s| s.soundfont.clone());
        let tiles: Vec<Tile> = self
            .lib
            .soundfonts
            .iter()
            .enumerate()
            .map(|(i, sf)| {
                let (image, has_image) = cover(&sf.image);
                let active = current_sf.as_deref() == Some(sf.file_name.as_str());
                Tile {
                    id: i as i32,
                    title: sf.title.clone().into(),
                    subtitle: format!(
                        "{} {} · {}",
                        sf.instruments.len(),
                        tr("instruments", "Instrumente"),
                        i18n::size(sf.size_bytes)
                    )
                    .into(),
                    image,
                    has_image,
                    icon: library::icon_for_soundfont(sf),
                    color: library::color_for(&sf.title),
                    active,
                    badge: if active { tr("ACTIVE", "AKTIV").into() } else { SharedString::new() },
                    ..Default::default()
                }
            })
            .collect();
        self.with_state(|s| s.set_soundfonts(model(tiles)));
    }

    fn refresh_instruments(&mut self) {
        let Some(sf) = self.lib.soundfonts.get(self.open_soundfont) else { return };
        let tiles: Vec<Tile> = sf
            .instruments
            .iter()
            .enumerate()
            .map(|(i, inst)| {
                let sound = SoundRef { soundfont: sf.file_name.clone(), bank: inst.bank, program: inst.program };
                let (image, has_image) = cover(&inst.image);
                let active = self.is_current(&sound);
                Tile {
                    id: i as i32,
                    title: inst.name.clone().into(),
                    subtitle: format!("Bank {} · {} {}", inst.bank, tr("Program", "Programm"), inst.program).into(),
                    image,
                    has_image,
                    icon: library::icon_for_instrument(&inst.name, inst.bank, inst.program),
                    color: library::color_for(&inst.name),
                    active,
                    favorite: self.store.is_favorite(&sound),
                    badge: if active { tr("ACTIVE", "AKTIV").into() } else { SharedString::new() },
                    ..Default::default()
                }
            })
            .collect();
        let (image, has_image) = cover(&sf.image);
        let header = Tile {
            title: sf.title.clone().into(),
            subtitle: format!("{} {} · {}", sf.instruments.len(), tr("instruments", "Instrumente"), i18n::size(sf.size_bytes))
                .into(),
            image,
            has_image,
            icon: library::icon_for_soundfont(sf),
            color: library::color_for(&sf.title),
            ..Default::default()
        };
        self.with_state(|s| {
            s.set_instruments(model(tiles));
            s.set_open_soundfont(header);
        });
    }

    fn refresh_favorites(&mut self) {
        let tiles: Vec<Tile> = self
            .store
            .state
            .favorites
            .iter()
            .enumerate()
            .filter_map(|(i, f)| self.sound_tile(f, i))
            .collect();
        self.with_state(|s| s.set_favorites(model(tiles)));
        self.refresh_home();
    }

    fn refresh_current_sound(&mut self) {
        let tile = self.store.state.last_sound.as_ref().and_then(|s| self.sound_tile(s, 0));
        self.with_state(|s| {
            s.set_has_sound(tile.is_some());
            if let Some(t) = tile {
                s.set_sound_name(format!("{} · {}", t.subtitle, t.title).into());
                s.set_soundfont_name(t.subtitle.clone());
                s.set_current_sound(t);
            } else {
                s.set_sound_name(SharedString::new());
                s.set_current_sound(Tile::default());
            }
        });
    }

    // ------------------------------------------------------------ sound selection

    fn restore_sound(&mut self) {
        let valid = self.store.state.last_sound.clone().filter(|s| {
            self.lib.soundfont_index(&s.soundfont).is_some_and(|i| {
                self.lib.soundfonts[i].instruments.iter().any(|p| p.bank == s.bank && p.program == s.program)
            })
        });
        let sound = valid.or_else(|| {
            // First start: pick the first preset of the first SoundFont.
            let sf = self.lib.soundfonts.first()?;
            let inst = sf.instruments.first()?;
            Some(SoundRef { soundfont: sf.file_name.clone(), bank: inst.bank, program: inst.program })
        });
        if let Some(sound) = sound {
            self.select_sound(sound, false);
        }
    }

    /// Activates a sound: loads the SoundFont in the background if needed.
    fn select_sound(&mut self, sound: SoundRef, go_to_play: bool) {
        self.store.state.last_sound = Some(sound.clone());
        self.store.save();
        self.refresh_current_sound();
        self.refresh_favorites();
        if go_to_play {
            let target = self.sound_return.take().unwrap_or(Page::Play);
            self.navigate(target, true);
        }

        let Some(sf) = self.lib.soundfont_index(&sound.soundfont).map(|i| self.lib.soundfonts[i].path.clone()) else {
            return;
        };
        let path = sf.clone();
        self.load_fonts_then(vec![sf], move |app| {
            if let Some(synth) = &app.synth {
                if let Err(e) = synth.load(&path, sound.bank, sound.program) {
                    app.show_message(format!("{e:#}"));
                }
            }
            app.rec_live_program();
            app.release_unused_fonts();
        });
    }

    fn open_soundfont(&mut self, index: usize) {
        self.open_soundfont = index;
        self.navigate(Page::Instruments, true);
    }

    fn select_instrument(&mut self, index: usize) {
        let Some(sf) = self.lib.soundfonts.get(self.open_soundfont) else { return };
        let Some(inst) = sf.instruments.get(index) else { return };
        let sound = SoundRef { soundfont: sf.file_name.clone(), bank: inst.bank, program: inst.program };
        self.select_sound(sound, true);
    }

    fn toggle_instrument_favorite(&mut self, index: usize) {
        let Some(sf) = self.lib.soundfonts.get(self.open_soundfont) else { return };
        let Some(inst) = sf.instruments.get(index) else { return };
        let sound = SoundRef { soundfont: sf.file_name.clone(), bank: inst.bank, program: inst.program };
        self.store.toggle_favorite(sound);
        self.refresh_instruments();
        self.refresh_favorites();
        self.refresh_current_sound();
    }

    fn select_favorite(&mut self, index: usize) {
        if let Some(sound) = self.store.state.favorites.get(index).cloned() {
            self.select_sound(sound, true);
        }
    }

    fn toggle_favorite_at(&mut self, index: usize) {
        if let Some(sound) = self.store.state.favorites.get(index).cloned() {
            self.store.toggle_favorite(sound);
            self.refresh_favorites();
            self.refresh_current_sound();
        }
    }

    fn set_mixer(&mut self, f: impl FnOnce(&mut crate::state::Mixer)) {
        f(&mut self.store.state.mixer);
        self.dirty = true;
        self.apply_mixer();
        let m = self.store.state.mixer.clone();
        self.with_state(|s| {
            s.set_volume(m.volume);
            s.set_reverb(m.reverb);
            s.set_chorus(m.chorus);
        });
    }

    fn apply_mixer(&self) {
        let m = &self.store.state.mixer;
        if let Some(synth) = &self.synth {
            synth.set_mix(m.volume, m.reverb, m.chorus);
        }
    }

    // ------------------------------------------------------------ keys and chords

    fn refresh_keys(&mut self) {
        let german = self.store.state.german_note_names;
        let (sounding, sustain) = self
            .midi
            .as_ref()
            .map(|m| {
                let k = m.keys.lock().unwrap();
                (k.sounding(), k.sustain)
            })
            .unwrap_or_default();

        for note in LOWEST_KEY..=HIGHEST_KEY {
            let Some(row) = self.key_rows[note as usize] else { continue };
            let on = sounding.contains(&note);
            if let Some(mut key) = self.keys_model.row_data(row) {
                if key.on != on {
                    key.on = on;
                    self.keys_model.set_row_data(row, key);
                }
            }
        }

        let chord = chord::detect(&sounding, german).unwrap_or_default();
        if self.current_page() == Page::Play {
            let new_column = self.score.update(&sounding, Instant::now(), self.metro_quarter());
            if new_column {
                self.score.place(self.metro_position());
            }
            self.refresh_score(new_column);
            self.watch_for_cat(&sounding);
        } else {
            self.score.skip(&sounding);
        }
        self.jam.played_chord = chord.clone();
        if self.current_page() == Page::Trainer {
            self.trainer_keys_changed(&sounding);
        }
        self.with_state(|s| {
            s.set_chord(chord.into());
            s.set_score_held(!sounding.is_empty());
            s.set_sustain(sustain);
        });
    }

    /// Shows the current column; when it is new, the one before it moves to the past.
    fn refresh_score(&mut self, new_column: bool) {
        let german = self.store.state.german_note_names;
        let now = Instant::now();
        let past = self.score.past(german, now);
        if new_column {
            if let Some(last) = past.last() {
                self.score_model.push(score_chord(last));
                self.score_past.push(last.clone());
            }
            while self.score_past.len() > past.len() {
                self.score_model.remove(0);
                self.score_past.remove(0);
            }
        }
        // Notes of earlier columns may have been released only now.
        for (i, (old, new)) in self.score_past.iter_mut().zip(past).enumerate() {
            if *old != new {
                self.score_model.set_row_data(i, score_chord(&new));
                *old = new;
            }
        }
        let current = self.score.current(german, now);
        let changed = current != self.score_now;
        self.with_state(|s| {
            s.set_score_time(self.score.elapsed(now));
            if changed {
                s.set_score_empty(current.is_none());
                s.set_score_now(current.as_ref().map(score_chord).unwrap_or_default());
            }
        });
        self.score_now = current;
    }

    /// Lets the bars of the held notes grow.
    fn tick_score(&mut self) {
        if self.score.held() && self.current_page() == Page::Play {
            self.refresh_score(false);
        }
    }

    /// Starts with an empty staff.
    fn clear_score(&mut self) {
        self.score.clear();
        self.score_model.clear();
        self.score_past.clear();
        self.refresh_score(false);
    }

    /// Writes all names again after the naming of the notes changed.
    fn refresh_score_names(&mut self) {
        let german = self.store.state.german_note_names;
        self.with_state(|s| s.set_note_names(model((0..12).map(|n| chord::note_name(n, german).into()).collect())));
        self.refresh_score(false);
    }

    // ------------------------------------------------------------ learning: progress helpers

    fn lesson_progress(&self, key: &str) -> (u8, f32) {
        match self.store.state.progress.get(key) {
            Some(p) if p.done => (2, 1.0),
            Some(p) if p.position_s > 1.0 && p.duration_s > 0.0 => (1, (p.position_s / p.duration_s) as f32),
            _ => (0, 0.0),
        }
    }

    fn course_progress(&self, course: usize) -> (f32, usize) {
        let lessons = &self.lib.courses[course].lessons;
        let mut sum = 0.0;
        let mut done = 0;
        for l in lessons {
            let (state, p) = self.lesson_progress(&l.key);
            sum += p;
            if state == 2 {
                done += 1;
            }
        }
        (if lessons.is_empty() { 0.0 } else { sum / lessons.len() as f32 }, done)
    }

    /// The lesson to continue with in a course: the last opened one if unfinished,
    /// otherwise the first unfinished one.
    fn next_lesson_in(&self, course: usize) -> Option<usize> {
        let lessons = &self.lib.courses[course].lessons;
        if let Some((c, l)) = self.store.state.last_lesson.as_deref().and_then(|k| self.lib.find_lesson(k)) {
            if c == course {
                if self.lesson_progress(&lessons[l].key).0 != 2 {
                    return Some(l);
                }
                if let Some(next) = (l + 1..lessons.len()).find(|&i| self.lesson_progress(&lessons[i].key).0 != 2) {
                    return Some(next);
                }
            }
        }
        lessons.iter().position(|l| self.lesson_progress(&l.key).0 != 2)
    }

    /// Whether a course passes the search text and the status filter of the Learn page.
    fn course_matches(&self, course: usize, progress: f32, done: usize) -> bool {
        let c = &self.lib.courses[course];
        let status = match self.learn_filter {
            2 => (progress > 0.0 || done > 0) && done < c.lessons.len(),
            3 => done == c.lessons.len(),
            _ => true,
        };
        let query = self.learn_query.trim().to_lowercase();
        status
            && (query.is_empty()
                || query.split_whitespace().all(|word| {
                    c.title.to_lowercase().contains(word)
                        || c.description.to_lowercase().contains(word)
                        || c.lessons.iter().any(|l| l.title.to_lowercase().contains(word))
                }))
    }

    fn learn_search(&mut self, text: &str) {
        if self.learn_query != text {
            self.learn_query = text.to_string();
            self.refresh_courses();
        }
    }

    fn learn_set_filter(&mut self, filter: i32) {
        self.learn_filter = if (2..=3).contains(&filter) { filter } else { 0 };
        let f = self.learn_filter;
        self.with_state(|s| s.set_learn_filter(f));
        self.refresh_courses();
    }

    fn refresh_courses(&mut self) {
        // Tile ids are indices into `lib.courses`, so both sections open the right course.
        let tiles: Vec<(CourseType, Tile)> = self
            .lib
            .courses
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let (progress, done) = self.course_progress(i);
                if !self.course_matches(i, progress, done) {
                    return None;
                }
                let (image, has_image) = cover(&c.image);
                let started = progress > 0.0 || done > 0;
                let lessons = format!("{} {}", c.lessons.len(), tr("lessons", "Lektionen"));
                let tile = Tile {
                    id: i as i32,
                    title: c.title.clone().into(),
                    subtitle: if started { format!("{done} {} {lessons}", tr("of", "von")) } else { lessons }.into(),
                    image,
                    has_image,
                    icon: library::icon::LEARN,
                    color: library::color_for(&c.title),
                    progress,
                    show_progress: started,
                    badge: if done == c.lessons.len() { tr("✓ DONE", "✓ FERTIG").into() } else { SharedString::new() },
                    ..Default::default()
                };
                Some((c.kind, tile))
            })
            .collect();
        let section = |kind: CourseType| -> Vec<Tile> {
            tiles.iter().filter(|(k, _)| *k == kind).map(|(_, t)| t.clone()).collect()
        };
        let (courses, tutorials) = (section(CourseType::Course), section(CourseType::Tutorial));
        let total = |kind: CourseType| self.lib.courses.iter().filter(|c| c.kind == kind).count() as i32;
        let (course_count, tutorial_count) = (total(CourseType::Course), total(CourseType::Tutorial));
        let filtered = self.learn_filter != 0 || !self.learn_query.trim().is_empty();
        self.with_state(|s| {
            s.set_courses(model(courses));
            s.set_tutorials(model(tutorials));
            s.set_learn_filtered(filtered);
            s.set_course_count(course_count);
            s.set_tutorial_count(tutorial_count);
        });
        self.refresh_continue();
    }

    /// Course and lesson to continue with.
    fn continue_target(&self) -> Option<(usize, usize)> {
        let (c, _) = self.lib.find_lesson(self.store.state.last_lesson.as_deref()?)?;
        self.next_lesson_in(c).map(|l| (c, l))
    }

    fn refresh_continue(&mut self) {
        let Some((c, l)) = self.continue_target() else {
            self.with_state(|s| s.set_has_continue(false));
            return;
        };
        let course = &self.lib.courses[c];
        let lesson = &course.lessons[l];
        let progress = self.store.state.progress.get(&lesson.key).cloned().unwrap_or_default();
        let ratio = if progress.duration_s > 0.0 { progress.position_s / progress.duration_s } else { 0.0 };
        let subtitle = format!(
            "{} {} {} {}",
            tr("Lesson", "Lektion"),
            l + 1,
            tr("of", "von"),
            course.lessons.len()
        );
        let time = if progress.position_s > 1.0 { i18n::duration(progress.position_s) } else { tr("Start", "Starten") };
        let (title, ctitle) = (lesson.title.clone(), course.title.clone());
        self.with_state(|s| {
            s.set_has_continue(true);
            s.set_continue_course(ctitle.into());
            s.set_continue_title(title.into());
            s.set_continue_subtitle(subtitle.into());
            s.set_continue_progress(ratio as f32);
            s.set_continue_time(time.into());
        });
    }

    fn open_course(&mut self, index: usize) {
        self.course = Some(index);
        if self.current_page() == Page::Course {
            self.refresh_course();
        } else {
            self.navigate(Page::Course, true);
        }
    }

    fn back_to_learn(&mut self) {
        let tutorial = self.course.and_then(|c| self.lib.courses.get(c)).is_some_and(|c| c.kind == CourseType::Tutorial);
        self.with_state(|s| s.set_learn_tab(if tutorial { 1 } else { 0 }));
        // Coming from the Learn page: step back instead of stacking it up in the history.
        if self.history.last() == Some(&Page::Courses) {
            self.go_back();
        } else {
            self.navigate(Page::Courses, false);
        }
    }

    fn refresh_course(&mut self) {
        let Some(ci) = self.course.filter(|&c| c < self.lib.courses.len()) else { return };
        let course = &self.lib.courses[ci];
        let next = self.next_lesson_in(ci);
        let mut rows = Vec::new();
        let mut last_section: Option<&str> = None;
        // Row heights incl. spacing, must match `LessonItem` in ui/app.slint.
        const HEADER_H: f32 = 52.0;
        const LESSON_H: f32 = 80.0;
        let mut y = 0.0f32;
        let mut scroll_y = 0.0f32;
        for (i, lesson) in course.lessons.iter().enumerate() {
            if last_section != Some(lesson.section.as_str()) {
                last_section = Some(lesson.section.as_str());
                if !lesson.section.is_empty() {
                    y += HEADER_H;
                    rows.push(LessonRow {
                        id: -1,
                        is_header: true,
                        title: lesson.section.to_uppercase().into(),
                        ..Default::default()
                    });
                }
            }
            let (state, progress) = self.lesson_progress(&lesson.key);
            let p = self.store.state.progress.get(&lesson.key);
            let kind_text = match lesson.kind {
                LessonKind::Video => tr("Video", "Video"),
                LessonKind::Audio => tr("Audio", "Audio"),
                LessonKind::Image => tr("Image", "Bild"),
            };
            let subtitle = match (state, p) {
                (2, _) => match p.filter(|p| p.duration_s > 0.0) {
                    Some(p) => format!("{} · {}", i18n::duration(p.duration_s), tr("completed", "abgeschlossen")),
                    None => tr("completed", "abgeschlossen"),
                },
                (1, Some(p)) => format!(
                    "{} · {} {}",
                    i18n::duration(p.duration_s),
                    tr("stopped at", "unterbrochen bei"),
                    i18n::duration(p.position_s)
                ),
                _ => kind_text,
            };
            if next == Some(i) {
                // Keep about one and a half rows above the current lesson visible.
                scroll_y = (y - LESSON_H * 1.5).max(0.0);
            }
            y += LESSON_H;
            let (thumb, has_thumb) = image_or_default(&lesson.thumb);
            rows.push(LessonRow {
                id: i as i32,
                is_header: false,
                title: lesson.title.clone().into(),
                subtitle: subtitle.into(),
                state: state as i32,
                progress,
                current: next == Some(i),
                kind: lesson.kind as i32,
                thumb,
                has_thumb,
            });
        }

        let (progress, done) = self.course_progress(ci);
        let (image, has_image) = cover(&course.image);
        let action = match next {
            Some(l) if self.lesson_progress(&course.lessons[l].key).0 == 1 => {
                format!("{} {} {}", tr("Continue lesson", "Lektion"), l + 1, tr("", "fortsetzen"))
            }
            Some(l) if done > 0 => format!("{} {} {}", tr("Start lesson", "Lektion"), l + 1, tr("", "starten")),
            Some(_) => tr("Start course", "Kurs starten"),
            None => tr("Watch again", "Nochmal ansehen"),
        };
        let header = Tile {
            title: course.title.clone().into(),
            subtitle: action.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            image,
            has_image,
            icon: library::icon::LEARN,
            color: library::color_for(&course.title),
            progress,
            ..Default::default()
        };
        let stats = format!("{} {} · {done} {}", course.lessons.len(), tr("lessons", "Lektionen"), tr("completed", "abgeschlossen"));
        let description = course.description.clone();
        let is_tutorial = course.kind == CourseType::Tutorial;
        self.with_state(|s| {
            s.set_course_is_tutorial(is_tutorial);
            s.set_lessons(model(rows));
            s.set_lessons_scroll_y(scroll_y);
            s.set_course(header);
            s.set_course_stats(stats.into());
            s.set_course_description(description.into());
        });
    }

    fn continue_learning(&mut self) {
        // On the course page continue in that course, otherwise where we stopped last.
        let course = if self.current_page() == Page::Course {
            self.course
        } else {
            self.store.state.last_lesson.as_deref().and_then(|k| self.lib.find_lesson(k)).map(|(c, _)| c)
        };
        let Some(c) = course else { return };
        let lesson = self.next_lesson_in(c).unwrap_or(0);
        self.play_lesson(c, lesson);
    }

    fn play_lesson_in_current_course(&mut self, lesson: usize) {
        if let Some(c) = self.course {
            self.play_lesson(c, lesson);
        }
    }

    // ------------------------------------------------------------ confirmation dialog

    fn ask_confirm(&mut self, target: Confirm) {
        let (title, text, action) = match &target {
            Confirm::ResetLesson(l) => {
                let Some(lesson) = self.course.and_then(|c| self.lib.courses[c].lessons.get(*l)) else { return };
                (
                    tr("Reset progress?", "Fortschritt zurücksetzen?"),
                    format!("{}: „{}“", tr("Lesson", "Lektion"), lesson.title),
                    tr("Reset", "Zurücksetzen"),
                )
            }
            Confirm::ResetCourse => {
                let Some(course) = self.course.map(|c| &self.lib.courses[c]) else { return };
                (
                    tr("Reset progress?", "Fortschritt zurücksetzen?"),
                    format!(
                        "{} „{}“ ({} {})",
                        tr("Whole course", "Ganzer Kurs"),
                        course.title,
                        course.lessons.len(),
                        tr("lessons", "Lektionen")
                    ),
                    tr("Reset", "Zurücksetzen"),
                )
            }
            Confirm::ResetAllProgress => {
                let count = |kind: CourseType| self.lib.courses.iter().filter(|c| c.kind == kind).count();
                (
                    tr("Reset learning progress?", "Lernfortschritt zurücksetzen?"),
                    format!(
                        "{} {} {} {} {} {}",
                        tr("All", "Alle"),
                        count(CourseType::Course),
                        tr("courses and", "Kurse und"),
                        count(CourseType::Tutorial),
                        tr("tutorials start over:", "Tutorials beginnen von vorn:"),
                        tr("every lesson counts as not watched.", "Jede Lektion gilt wieder als nicht gesehen.")
                    ),
                    tr("Reset", "Zurücksetzen"),
                )
            }
            Confirm::DeleteLoop(path) => (
                tr("Delete loop?", "Loop löschen?"),
                format!("„{}“", path.file_stem().unwrap_or_default().to_string_lossy()),
                tr("Delete", "Löschen"),
            ),
            Confirm::DeleteRecording(path) => (
                tr("Delete recording?", "Aufnahme löschen?"),
                format!(
                    "„{}“ – {}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    tr("the file is deleted for good.", "die Datei wird endgültig gelöscht.")
                ),
                tr("Delete", "Löschen"),
            ),
            Confirm::DiscardLoop(_) => (
                tr("Discard unsaved loop?", "Ungespeicherten Loop verwerfen?"),
                format!(
                    "„{}“ – {}",
                    if self.looper.lp.name.is_empty() { tr("New loop", "Neuer Loop") } else { self.looper.lp.name.clone() },
                    tr("the recorded tracks are lost.", "die aufgenommenen Spuren gehen verloren.")
                ),
                tr("Discard", "Verwerfen"),
            ),
            Confirm::DiscardTake => (
                tr("Discard recording?", "Aufnahme verwerfen?"),
                tr("Export it first if you want to keep it.", "Vorher exportieren, wenn du sie behalten möchtest."),
                tr("Discard", "Verwerfen"),
            ),
            Confirm::PowerOff => (
                tr("Shut down?", "Herunterfahren?"),
                tr("Klimpa saves everything and switches the device off.", "Klimpa speichert alles und schaltet das Gerät aus."),
                tr("Shut down", "Herunterfahren"),
            ),
            Confirm::ResetStats => (
                tr("Reset statistics?", "Statistik zurücksetzen?"),
                tr("All practice times and counts are deleted.", "Alle Übungszeiten und Zählungen werden gelöscht."),
                tr("Reset", "Zurücksetzen"),
            ),
        };
        let delete = matches!(
            target,
            Confirm::DeleteLoop(_) | Confirm::DeleteRecording(_) | Confirm::ResetStats | Confirm::ResetAllProgress | Confirm::DiscardLoop(_)
        );
        self.confirm = Some(target);
        self.release_screen_keys();
        self.with_state(|s| {
            s.set_confirm_delete(delete);
            s.set_confirm_title(title.into());
            s.set_confirm_text(text.into());
            s.set_confirm_action(action.into());
            s.set_confirm_open(true);
        });
    }

    fn cancel_confirm(&mut self) {
        self.confirm = None;
        self.with_state(|s| s.set_confirm_open(false));
    }

    fn confirm_ok(&mut self) {
        self.with_state(|s| s.set_confirm_open(false));
        match self.confirm.take() {
            Some(Confirm::DeleteLoop(path)) => self.loop_delete_file(&path),
            Some(Confirm::DeleteRecording(path)) => self.recs_delete(&path),
            Some(Confirm::ResetLesson(l)) => self.reset_progress(Some(l)),
            Some(Confirm::ResetCourse) => self.reset_progress(None),
            Some(Confirm::ResetAllProgress) => self.reset_all_progress(),
            Some(Confirm::ResetStats) => self.reset_stats(),
            Some(Confirm::DiscardLoop(action)) => self.loop_run(action),
            Some(Confirm::DiscardTake) => self.rec_discard(),
            Some(Confirm::PowerOff) => self.power_off(),
            None => {}
        }
    }

    /// Saves everything and switches the device off: asks the GNOME session first (works no
    /// matter how Klimpa was started), `systemctl poweroff` as fallback; `shutdown` on Windows.
    fn power_off(&mut self) {
        self.save_playing_progress();
        self.flush_stats();
        self.store.save();
        self.show_message(tr("Shutting down …", "Wird heruntergefahren …"));
        std::thread::spawn(|| {
            let run = |cmd: &str, args: &[&str]| match std::process::Command::new(cmd).args(args).status() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(format!("{cmd}: {status}")),
                Err(e) => Err(format!("{cmd}: {e}")),
            };
            #[cfg(windows)]
            let failed = run("shutdown", &["/s", "/t", "0"]).err();
            #[cfg(not(windows))]
            let failed = run("gnome-session-quit", &["--power-off", "--no-prompt"])
                .or_else(|_| run("systemctl", &["poweroff"]))
                .err();
            if let Some(err) = failed {
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(|app| app.show_message(format!("{}: {err}", tr("Shutdown failed", "Herunterfahren fehlgeschlagen"))));
                });
            }
        });
    }

    /// Resets one lesson or (None) the whole open course.
    fn reset_progress(&mut self, lesson: Option<usize>) {
        let Some(c) = self.course else { return };
        let keys: Vec<String> = match lesson {
            Some(l) => self.lib.courses[c].lessons.get(l).map(|l| l.key.clone()).into_iter().collect(),
            None => self.lib.courses[c].lessons.iter().map(|l| l.key.clone()).collect(),
        };
        for k in &keys {
            self.store.state.progress.remove(k);
        }
        if self.store.state.last_lesson.as_ref().is_some_and(|k| keys.contains(k)) && keys.len() > 1 {
            self.store.state.last_lesson = None;
        }
        self.store.save();
        self.refresh_course();
        self.refresh_courses();
    }

    /// Forgets the progress of every lesson in all courses and tutorials.
    fn reset_all_progress(&mut self) {
        self.store.state.progress.clear();
        self.store.state.last_lesson = None;
        self.store.save();
        self.refresh_course();
        self.refresh_courses();
        self.show_message(tr("Learning progress reset", "Lernfortschritt zurückgesetzt"));
    }

    /// Marks a lesson of the open course as watched, or unmarks it.
    fn toggle_lesson_done(&mut self, lesson: usize) {
        let Some(key) = self.course.and_then(|c| self.lib.courses[c].lessons.get(lesson)).map(|l| l.key.clone()) else {
            return;
        };
        self.set_lesson_done(&key, None);
        self.refresh_course();
        self.refresh_courses();
    }

    /// Sets (or with `None` toggles) the watched mark; returns the new value.
    fn set_lesson_done(&mut self, key: &str, done: Option<bool>) -> bool {
        let entry = self.store.state.progress.entry(key.to_string()).or_default();
        let done = done.unwrap_or(!entry.done);
        entry.done = done;
        if !done && entry.duration_s > 0.0 && entry.position_s / entry.duration_s >= DONE_RATIO {
            // Otherwise the next progress save would mark it as watched again.
            entry.position_s = 0.0;
        }
        if !done && entry.position_s <= 1.0 && entry.duration_s == 0.0 {
            self.store.state.progress.remove(key);
        }
        self.store.save();
        done
    }

    fn player_toggle_done(&mut self) {
        let Some(key) = self.playing.as_ref().and_then(|p| self.lesson_key(p)) else { return };
        // Save the position first so that unmarking keeps where we are.
        self.save_playing_progress();
        let done = self.set_lesson_done(&key, None);
        self.with_state(|s| s.set_lesson_done(done));
        self.show_message(if done {
            tr("Marked as watched", "Als gesehen markiert")
        } else {
            tr("Marked as not watched", "Als nicht gesehen markiert")
        });
    }

    // ------------------------------------------------------------ player

    fn play_lesson(&mut self, course: usize, lesson: usize) {
        self.save_playing_progress();
        self.playing = None;
        let Some(l) = self.lib.courses.get(course).and_then(|c| c.lessons.get(lesson)).cloned() else { return };
        self.course = Some(course);
        self.store.state.last_lesson = Some(l.key.clone());

        let mut player = None;
        match l.kind {
            LessonKind::Image => {
                let (img, _) = image_or_default(&Some(l.path.clone()));
                self.with_state(|s| s.set_lesson_image(img));
                self.store.state.progress.insert(
                    l.key.clone(),
                    LessonProgress { position_s: 0.0, duration_s: 0.0, done: true },
                );
            }
            LessonKind::Video | LessonKind::Audio => {
                let start = self
                    .store
                    .state
                    .progress
                    .get(&l.key)
                    .filter(|p| !p.done)
                    .map(|p| p.position_s)
                    .unwrap_or(0.0);
                let ui = self.ui.clone();
                self.with_state(|s| s.set_frame(Image::default()));
                match Player::open(&l.path, start, move |pixels| {
                    let ui = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui.upgrade() {
                            ui.global::<AppState>().set_frame(Image::from_rgba8(pixels));
                        }
                    });
                }) {
                    Ok(p) => player = Some(p),
                    Err(e) => {
                        self.show_message(format!("{}: {e:#}", tr("Playback failed", "Wiedergabe fehlgeschlagen")));
                        return;
                    }
                }
            }
        }
        self.store.save();

        let count = self.lib.courses[course].lessons.len();
        let (title, section) = (l.title.clone(), if l.section.is_empty() { self.lib.courses[course].title.clone() } else { format!("{} › {}", self.lib.courses[course].title, l.section) });
        self.with_state(|s| {
            s.set_lesson_kind(match l.kind {
                LessonKind::Video => 0,
                LessonKind::Audio => 1,
                LessonKind::Image => 2,
            });
            s.set_lesson_title(title.into());
            s.set_lesson_section(section.into());
            s.set_has_prev(lesson > 0);
            s.set_has_next(lesson + 1 < count);
            s.set_speed_text("1.0×".into());
            s.set_loop_text(SharedString::new());
            s.set_position(0.0);
            s.set_playing(player.is_some());
        });
        let done = self.store.state.progress.get(&l.key).is_some_and(|p| p.done);
        self.with_state(|s| s.set_lesson_done(done));
        self.playing = Some(PlayingLesson { course, lesson, player, last_save: Instant::now(), loop_a: None, loop_b: None });
        if self.current_page() != Page::Player {
            let current = self.current_page();
            self.history.push(current);
            self.with_state(|s| s.set_page(Page::Player));
        }
    }

    fn lesson_key(&self, p: &PlayingLesson) -> Option<String> {
        self.lib.courses.get(p.course)?.lessons.get(p.lesson).map(|l| l.key.clone())
    }

    fn save_playing_progress(&mut self) {
        let Some(p) = &self.playing else { return };
        let Some(player) = &p.player else { return };
        let (Some(pos), Some(dur)) = (player.position(), player.duration()) else { return };
        let Some(key) = self.lesson_key(p) else { return };
        let entry = self.store.state.progress.entry(key).or_default();
        entry.position_s = pos;
        entry.duration_s = dur;
        if dur > 0.0 && pos / dur >= DONE_RATIO && !entry.done {
            entry.done = true;
            self.with_state(|s| s.set_lesson_done(true));
        }
        self.store.save();
    }

    fn tick_player(&mut self) {
        let Some(p) = &mut self.playing else { return };
        let Some(player) = &p.player else { return };
        let pos = player.position().unwrap_or(0.0);
        let dur = player.duration().unwrap_or(0.0);
        let playing = player.is_playing();

        if let (Some(a), Some(b)) = (p.loop_a, p.loop_b) {
            if pos >= b {
                player.seek(a);
            }
        }

        let event = player.poll_event();
        let save_due = p.last_save.elapsed() >= SAVE_INTERVAL;
        if save_due {
            p.last_save = Instant::now();
        }

        self.with_state(|s| {
            s.set_position(if dur > 0.0 { (pos / dur) as f32 } else { 0.0 });
            s.set_position_text(i18n::duration(pos).into());
            s.set_duration_text(i18n::duration(dur).into());
            s.set_playing(playing);
        });

        match event {
            Some(crate::video::Event::Eos) => {
                let key = self.playing.as_ref().and_then(|p| self.lesson_key(p));
                if let Some(key) = key {
                    let e = self.store.state.progress.entry(key).or_default();
                    e.done = true;
                    e.position_s = dur;
                    e.duration_s = dur;
                    self.store.save();
                }
                // Netflix style: continue with the next lesson.
                self.player_step(1);
            }
            Some(crate::video::Event::Error(e)) => {
                self.show_message(e);
                self.player_close();
            }
            None if save_due => self.save_playing_progress(),
            None => {}
        }
    }

    fn player_toggle(&mut self) {
        if let Some(player) = self.playing.as_ref().and_then(|p| p.player.as_ref()) {
            player.set_playing(!player.is_playing());
        }
        self.save_playing_progress();
    }

    fn player_seek_fraction(&mut self, fraction: f64) {
        if let Some(player) = self.playing.as_ref().and_then(|p| p.player.as_ref()) {
            if let Some(dur) = player.duration() {
                player.seek(dur * fraction.clamp(0.0, 1.0));
            }
        }
    }

    fn player_skip(&mut self, seconds: f64) {
        if let Some(player) = self.playing.as_ref().and_then(|p| p.player.as_ref()) {
            if let Some(pos) = player.position() {
                player.seek(pos + seconds);
            }
        }
    }

    fn player_step(&mut self, delta: i32) {
        let Some(p) = &self.playing else { return };
        let (course, lesson) = (p.course, p.lesson as i32 + delta);
        let count = self.lib.courses[course].lessons.len() as i32;
        if (0..count).contains(&lesson) {
            self.play_lesson(course, lesson as usize);
        } else if delta > 0 {
            // Last lesson finished.
            self.player_close();
        }
    }

    fn stop_player(&mut self) {
        self.save_playing_progress();
        self.playing = None;
        self.with_state(|s| s.set_frame(Image::default()));
    }

    fn player_close(&mut self) {
        let course = self.playing.as_ref().map(|p| p.course);
        self.stop_player();
        self.course = course.or(self.course);
        self.history.retain(|p| *p != Page::Course);
        self.refresh_course();
        self.refresh_courses();
        self.with_state(|s| s.set_page(Page::Course));
    }

    fn player_speed(&mut self) {
        let Some(player) = self.playing.as_mut().and_then(|p| p.player.as_mut()) else { return };
        let i = SPEEDS.iter().position(|&s| (s - player.rate()).abs() < 0.01).unwrap_or(0);
        let next = SPEEDS[(i + 1) % SPEEDS.len()];
        player.set_rate(next);
        self.with_state(|s| s.set_speed_text(format!("{next:.2}×").replace(".00", ".0").into()));
    }

    fn player_loop(&mut self) {
        let Some(p) = &mut self.playing else { return };
        let pos = p.player.as_ref().and_then(|pl| pl.position()).unwrap_or(0.0);
        let text = match (p.loop_a, p.loop_b) {
            (None, _) => {
                p.loop_a = Some(pos);
                format!("A {} → B?", i18n::duration(pos))
            }
            (Some(a), None) if pos > a + 0.5 => {
                p.loop_b = Some(pos);
                format!("A–B {}–{} ✕", i18n::duration(a), i18n::duration(pos))
            }
            (Some(a), None) => format!("A {} → B?", i18n::duration(a)),
            (Some(_), Some(_)) => {
                p.loop_a = None;
                p.loop_b = None;
                String::new()
            }
        };
        self.with_state(|s| s.set_loop_text(text.into()));
    }

    // ------------------------------------------------------------ settings

    fn set_german_notes(&mut self, german: bool) {
        self.store.state.german_note_names = german;
        self.store.save();
        self.with_state(|s| s.set_german_notes(german));
        self.refresh_keys();
        self.refresh_score_names();
    }

    /// Note names on the keys: 0 = off, 1 = on pressed keys, 2 = always.
    fn set_key_names(&mut self, index: i32) {
        let mode = match index {
            0 => KeyNames::Off,
            2 => KeyNames::Always,
            _ => KeyNames::Pressed,
        };
        self.store.state.key_names = mode;
        self.store.save();
        self.with_state(|s| s.set_key_names(mode as i32));
    }

    fn set_language(&mut self, lang: &str) {
        self.store.state.language = lang.to_string();
        self.store.save();
        i18n::set_language(lang);
        self.refresh_all();
        self.refresh_instruments();
        self.refresh_course();
    }

    /// Opens the system's folder picker; the chosen folder becomes the media folder.
    fn choose_media_root(&mut self) {
        let start = self.root.clone();
        let title = tr("Choose media folder", "Medienordner wählen");
        let mut dialog = rfd::AsyncFileDialog::new().set_title(title).set_directory(&start);
        // With the window as parent the dialog opens above it, also in full screen.
        if let Some(ui) = self.ui() {
            dialog = dialog.set_parent(&ui.window().window_handle());
        }
        let picked = dialog.pick_folder();
        let _ = slint::spawn_local(async move {
            if let Some(folder) = picked.await {
                with_app(|app| app.set_media_root(folder.path().to_path_buf()));
            }
        });
    }

    /// Switches to another media folder and remembers it for the next start.
    fn set_media_root(&mut self, root: PathBuf) {
        let root = crate::paths::absolute(&root);
        if let Err(e) = crate::paths::prepare_media_root(&root) {
            self.show_message(format!("{}: {e}", tr("Folder cannot be used", "Ordner kann nicht verwendet werden")));
            return;
        }
        self.root = root.clone();
        self.store.state.media_root = Some(root);
        self.store.save();
        let path = self.root.display().to_string();
        self.with_state(|s| {
            s.set_media_root(path.into());
            s.set_media_root_fixed(false);
        });
        self.rescan();
    }

    fn rescan(&mut self) {
        self.lib = Library::scan(&self.root);
        COVERS.take();
        self.refresh_all();
        let msg = format!(
            "{} Soundfonts, {} {}",
            self.lib.soundfonts.len(),
            self.lib.courses.len(),
            tr("courses found", "Kurse gefunden")
        );
        self.show_message(msg);
    }
}

fn score_chord(column: &Written) -> ScoreChord {
    let (root, suffix) = chord::split_symbol(&column.symbol);
    let (mut notes, ledger) = staff_notes(&column.notes);
    let bars = column.bars.iter().map(|b| ScoreBar {
        step: staff_notes(&[b.note]).0[0].step,
        shift: !b.before && column.notes.iter().position(|&n| n == b.note).is_some_and(|i| notes[i].shift),
        seconds: b.seconds.unwrap_or(-1.0),
        before: b.before,
        through: b.through,
    });
    let bars = model(bars.collect());
    let mut stems = Vec::new();
    for (staff, value) in column.values.iter().enumerate() {
        let Some(value) = *value else { continue };
        let mut group: Vec<&mut StaffNote> =
            notes.iter_mut().zip(&column.notes).filter(|(_, n)| staff_of(**n) == staff).map(|(s, _)| s).collect();
        let shifted = group.iter().any(|n| n.shift);
        for note in &mut group {
            note.dot_shift = shifted && !note.shift;
            note.head = match value { 16 => 2, 8 | 12 => 1, _ => 0 };
            note.dot = matches!(value, 3 | 6 | 12);
        }
        let (Some(low), Some(high)) = (group.first().map(|n| n.step), group.last().map(|n| n.step)) else { continue };
        if value < 16 {
            // Away from the middle line; heads next to each other need the stem between them.
            let middle = [22, 34][staff];
            let up = middle - low > high - middle || shifted;
            stems.push(ScoreStem { low, high, up, flags: match value { 1 => 2, 2 | 3 => 1, _ => 0 } });
        }
    }
    ScoreChord {
        root: root.into(),
        suffix: suffix.into(),
        notes: model(notes),
        ledger: model(ledger),
        stems: model(stems),
        bars,
        span: column.span,
        new_chord: column.new_chord,
        beat: column.beat.unwrap_or(-1.0),
    }
}

/// Staff positions for the given notes (spelling matches the chord names).
fn staff_notes(notes: &[u8]) -> (Vec<StaffNote>, Vec<i32>) {
    // (letter index C=0..B=6, accidental 0/1 sharp/2 flat) per pitch class
    const SPELLING: [(i32, i32); 12] =
        [(0, 0), (0, 1), (1, 0), (2, 2), (2, 0), (3, 0), (3, 1), (4, 0), (5, 2), (5, 0), (6, 2), (6, 0)];
    let mut out = Vec::new();
    let mut ledger = Vec::new();
    let mut prev_step: Option<i32> = None;
    let mut prev_shift = false;
    // Step of the last accidental in the column next to the notes.
    let mut prev_accidental: Option<i32> = None;
    for &n in notes {
        let (letter, accidental) = SPELLING[(n % 12) as usize];
        let step = (n as i32 / 12 - 1) * 7 + letter;
        // Middle C and the B below it are on different staves.
        let shift = prev_step.is_some_and(|p| step - p <= 1 && (p < 28) == (step < 28)) && !prev_shift;
        prev_step = Some(step);
        prev_shift = shift;
        // Accidentals close to each other would overlap.
        let accidental_shift = accidental != 0 && prev_accidental.is_some_and(|p| step - p < 5);
        if accidental != 0 && !accidental_shift {
            prev_accidental = Some(step);
        }
        out.push(StaffNote { step, accidental, accidental_shift, shift, ..Default::default() });

        if step == 28 {
            ledger.push(28);
        }
        if step >= 40 {
            ledger.extend((40..=step).step_by(2));
        }
        if step <= 16 {
            ledger.extend((step + step % 2..=16).step_by(2));
        }
    }
    ledger.sort_unstable();
    ledger.dedup();
    (out, ledger)
}

/// Charge (percent) and charging state of the first battery, if there is one.
fn battery() -> Option<(u8, bool)> {
    let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).ok().map(|s| s.trim().to_string());
    std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().find_map(|e| {
        let dir = e.path();
        if read(&dir, "type")? != "Battery" {
            return None;
        }
        let percent = read(&dir, "capacity")?.parse::<u8>().ok()?.min(100);
        let status = read(&dir, "status").unwrap_or_default();
        Some((percent, status == "Charging" || status == "Full"))
    })
}
