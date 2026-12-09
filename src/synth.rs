//! Thin safe wrapper around libfluidsynth (2.x).

use std::collections::HashMap;
use std::ffi::{CString, c_char, c_double, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Result, bail};

#[allow(non_camel_case_types)]
type fluid_settings_t = c_void;
#[allow(non_camel_case_types)]
type fluid_synth_t = c_void;
#[allow(non_camel_case_types)]
type fluid_audio_driver_t = c_void;

#[link(name = "fluidsynth")]
unsafe extern "C" {
    fn new_fluid_settings() -> *mut fluid_settings_t;
    fn delete_fluid_settings(s: *mut fluid_settings_t);
    fn fluid_settings_setstr(s: *mut fluid_settings_t, name: *const c_char, v: *const c_char) -> c_int;
    fn fluid_settings_setint(s: *mut fluid_settings_t, name: *const c_char, v: c_int) -> c_int;
    fn fluid_settings_setnum(s: *mut fluid_settings_t, name: *const c_char, v: c_double) -> c_int;
    fn new_fluid_synth(s: *mut fluid_settings_t) -> *mut fluid_synth_t;
    fn delete_fluid_synth(s: *mut fluid_synth_t);
    fn new_fluid_audio_driver(s: *mut fluid_settings_t, synth: *mut fluid_synth_t) -> *mut fluid_audio_driver_t;
    fn delete_fluid_audio_driver(d: *mut fluid_audio_driver_t);
    fn fluid_synth_sfload(s: *mut fluid_synth_t, filename: *const c_char, reset: c_int) -> c_int;
    fn fluid_synth_sfunload(s: *mut fluid_synth_t, id: c_int, reset: c_int) -> c_int;
    fn fluid_synth_program_select(s: *mut fluid_synth_t, chan: c_int, sfont_id: c_int, bank: c_int, preset: c_int) -> c_int;
    fn fluid_synth_noteon(s: *mut fluid_synth_t, chan: c_int, key: c_int, vel: c_int) -> c_int;
    fn fluid_synth_noteoff(s: *mut fluid_synth_t, chan: c_int, key: c_int) -> c_int;
    fn fluid_synth_cc(s: *mut fluid_synth_t, chan: c_int, num: c_int, val: c_int) -> c_int;
    fn fluid_synth_pitch_bend(s: *mut fluid_synth_t, chan: c_int, val: c_int) -> c_int;
    fn fluid_synth_channel_pressure(s: *mut fluid_synth_t, chan: c_int, val: c_int) -> c_int;
    fn fluid_synth_all_notes_off(s: *mut fluid_synth_t, chan: c_int) -> c_int;
    fn fluid_synth_set_gain(s: *mut fluid_synth_t, gain: f32);
    fn fluid_synth_write_s16(
        s: *mut fluid_synth_t,
        len: c_int,
        lout: *mut c_void,
        loff: c_int,
        lincr: c_int,
        rout: *mut c_void,
        roff: c_int,
        rincr: c_int,
    ) -> c_int;
    fn fluid_set_log_function(level: c_int, fun: *const c_void, data: *mut c_void) -> *const c_void;
}

const FLUID_WARN: c_int = 2;

/// FluidSynth audio driver: ALSA on Linux, WASAPI on Windows.
#[cfg(not(windows))]
const AUDIO_DRIVER: &str = "alsa";
#[cfg(windows)]
const AUDIO_DRIVER: &str = "wasapi";

const FLUID_OK: c_int = 0;
/// Channel of the live sound (MIDI keyboard and on-screen keyboard).
const CHANNEL: c_int = 0;
/// Channels used in total (live, accompaniment, loop tracks, drums).
pub const CHANNELS: u8 = 16;
const CC_REVERB_SEND: c_int = 91;
const CC_CHORUS_SEND: c_int = 93;

/// Audio settings, overridable via environment variables (see README).
pub struct AudioConfig {
    pub device: String,
    pub sample_rate: f64,
    pub period_size: i32,
    pub periods: i32,
}

impl AudioConfig {
    pub fn from_env() -> AudioConfig {
        let env = |k: &str| std::env::var(k).ok();
        AudioConfig {
            device: env("KLIMPA_AUDIO_DEVICE").unwrap_or_else(|| "default".into()),
            sample_rate: env("KLIMPA_SAMPLE_RATE").and_then(|v| v.parse().ok()).unwrap_or(48000.0),
            period_size: env("KLIMPA_PERIOD_SIZE").and_then(|v| v.parse().ok()).unwrap_or(128),
            periods: env("KLIMPA_PERIODS").and_then(|v| v.parse().ok()).unwrap_or(4),
        }
    }
}

pub struct Synth {
    settings: *mut fluid_settings_t,
    synth: *mut fluid_synth_t,
    /// Null for an offline synth (see [`Synth::offline`]).
    driver: *mut fluid_audio_driver_t,
    /// Loaded SoundFonts (path -> FluidSynth id); loading is serialized through this lock.
    fonts: Mutex<HashMap<PathBuf, c_int>>,
}

// FluidSynth's synth API is thread-safe (synth.threadsafe-api defaults to 1).
unsafe impl Send for Synth {}
unsafe impl Sync for Synth {}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}

impl Synth {
    pub fn new(cfg: &AudioConfig) -> Result<Synth> {
        unsafe {
            // Switching SoundFonts produces harmless "No preset found" warnings; hide them
            // unless debugging (errors are still printed).
            if std::env::var_os("KLIMPA_FLUID_WARNINGS").is_none() {
                fluid_set_log_function(FLUID_WARN, std::ptr::null(), std::ptr::null_mut());
            }
            let settings = new_fluid_settings();
            if settings.is_null() {
                bail!("new_fluid_settings failed");
            }
            fluid_settings_setstr(settings, cstr("audio.driver").as_ptr(), cstr(AUDIO_DRIVER).as_ptr());
            fluid_settings_setstr(settings, cstr(&format!("audio.{AUDIO_DRIVER}.device")).as_ptr(), cstr(&cfg.device).as_ptr());
            fluid_settings_setnum(settings, cstr("synth.sample-rate").as_ptr(), cfg.sample_rate);
            fluid_settings_setint(settings, cstr("audio.period-size").as_ptr(), cfg.period_size);
            fluid_settings_setint(settings, cstr("audio.periods").as_ptr(), cfg.periods);
            fluid_settings_setint(settings, cstr("synth.polyphony").as_ptr(), 256);
            fluid_settings_setint(settings, cstr("synth.cpu-cores").as_ptr(), 2);

            let synth = new_fluid_synth(settings);
            if synth.is_null() {
                delete_fluid_settings(settings);
                bail!("new_fluid_synth failed");
            }
            let driver = new_fluid_audio_driver(settings, synth);
            if driver.is_null() {
                delete_fluid_synth(synth);
                delete_fluid_settings(settings);
                bail!("could not open {AUDIO_DRIVER} device '{}'", cfg.device);
            }
            Ok(Synth { settings, synth, driver, fonts: Mutex::new(HashMap::new()) })
        }
    }

    /// A synth without audio output, rendered with [`Synth::render`] (e.g. WAV export).
    pub fn offline(sample_rate: f64) -> Result<Synth> {
        unsafe {
            let settings = new_fluid_settings();
            if settings.is_null() {
                bail!("new_fluid_settings failed");
            }
            fluid_settings_setnum(settings, cstr("synth.sample-rate").as_ptr(), sample_rate);
            fluid_settings_setint(settings, cstr("synth.polyphony").as_ptr(), 512);
            let synth = new_fluid_synth(settings);
            if synth.is_null() {
                delete_fluid_settings(settings);
                bail!("new_fluid_synth failed");
            }
            Ok(Synth { settings, synth, driver: std::ptr::null_mut(), fonts: Mutex::new(HashMap::new()) })
        }
    }

    /// Loads a SoundFont unless it is loaded already and returns its id. Blocking.
    pub fn ensure_font(&self, path: &Path) -> Result<i32> {
        let mut fonts = self.fonts.lock().unwrap();
        if let Some(&id) = fonts.get(path) {
            return Ok(id);
        }
        // reset = 0: keep the presets of the other channels.
        let id = unsafe { fluid_synth_sfload(self.synth, cstr(&path.to_string_lossy()).as_ptr(), 0) };
        if id < 0 {
            bail!("could not load {}", path.display());
        }
        fonts.insert(path.to_path_buf(), id);
        Ok(id)
    }

    pub fn has_font(&self, path: &Path) -> bool {
        self.fonts.lock().unwrap().contains_key(path)
    }

    /// Unloads all SoundFonts that are not in `keep` (they can be hundreds of MB each).
    pub fn release_fonts_except(&self, keep: &[PathBuf]) {
        let mut fonts = self.fonts.lock().unwrap();
        fonts.retain(|path, id| {
            let keep_it = keep.iter().any(|k| k == path);
            if !keep_it {
                unsafe { fluid_synth_sfunload(self.synth, *id, 0) };
            }
            keep_it
        });
    }

    /// Selects a preset of a SoundFont (loading it if needed) on a channel.
    pub fn select_on(&self, channel: u8, path: &Path, bank: u16, program: u16) -> Result<()> {
        let id = self.ensure_font(path)?;
        let ok = unsafe {
            fluid_synth_program_select(self.synth, channel as c_int, id, bank as c_int, program as c_int)
        };
        if ok != FLUID_OK {
            bail!("preset {bank}:{program} not found");
        }
        Ok(())
    }

    /// Loads a SoundFont if needed and selects a preset for the live sound. Blocking.
    pub fn load(&self, path: &Path, bank: u16, program: u16) -> Result<()> {
        self.select_on(CHANNEL as u8, path, bank, program)
    }

    pub fn note_on(&self, key: u8, vel: u8) {
        self.note_on_ch(CHANNEL as u8, key, vel);
    }

    pub fn note_off(&self, key: u8) {
        self.note_off_ch(CHANNEL as u8, key);
    }

    pub fn cc(&self, num: u8, val: u8) {
        self.cc_ch(CHANNEL as u8, num, val);
    }

    pub fn note_on_ch(&self, channel: u8, key: u8, vel: u8) {
        unsafe { fluid_synth_noteon(self.synth, channel as c_int, key as c_int, vel as c_int) };
    }

    pub fn note_off_ch(&self, channel: u8, key: u8) {
        unsafe { fluid_synth_noteoff(self.synth, channel as c_int, key as c_int) };
    }

    pub fn cc_ch(&self, channel: u8, num: u8, val: u8) {
        unsafe { fluid_synth_cc(self.synth, channel as c_int, num as c_int, val as c_int) };
    }

    pub fn channel_notes_off(&self, channel: u8) {
        unsafe { fluid_synth_all_notes_off(self.synth, channel as c_int) };
    }

    /// Renders `frames` stereo frames as interleaved 16-bit samples (offline synth).
    pub fn render(&self, frames: usize, out: &mut Vec<i16>) {
        let start = out.len();
        out.resize(start + frames * 2, 0);
        let buf = out[start..].as_mut_ptr() as *mut c_void;
        unsafe { fluid_synth_write_s16(self.synth, frames as c_int, buf, 0, 2, buf, 1, 2) };
    }

    pub fn pitch_bend(&self, val: u16) {
        unsafe { fluid_synth_pitch_bend(self.synth, CHANNEL, val as c_int) };
    }

    pub fn channel_pressure(&self, val: u8) {
        unsafe { fluid_synth_channel_pressure(self.synth, CHANNEL, val as c_int) };
    }

    pub fn all_notes_off(&self) {
        unsafe { fluid_synth_all_notes_off(self.synth, -1) };
    }

    /// Applies volume/reverb/chorus given in percent (0–100) to all channels.
    pub fn set_mix(&self, volume: f32, reverb: f32, chorus: f32) {
        let to_cc = |p: f32| (p.clamp(0.0, 100.0) * 1.27).round() as u8;
        unsafe { fluid_synth_set_gain(self.synth, volume.clamp(0.0, 100.0) / 100.0 * 1.2) };
        for ch in 0..CHANNELS {
            self.cc_ch(ch, CC_REVERB_SEND as u8, to_cc(reverb));
            self.cc_ch(ch, CC_CHORUS_SEND as u8, to_cc(chorus));
        }
    }
}

impl Drop for Synth {
    fn drop(&mut self) {
        unsafe {
            if !self.driver.is_null() {
                delete_fluid_audio_driver(self.driver);
            }
            delete_fluid_synth(self.synth);
            delete_fluid_settings(self.settings);
        }
    }
}
