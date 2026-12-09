//! Video/audio playback with GStreamer. Frames are delivered as RGBA buffers.

use std::path::Path;

use anyhow::{Context, Result};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use slint::{Rgba8Pixel, SharedPixelBuffer};

pub const FRAME_WIDTH: u32 = 1280;
pub const FRAME_HEIGHT: u32 = 720;

pub enum Event {
    Eos,
    Error(String),
}

pub struct Player {
    playbin: gst::Element,
    rate: f64,
}

pub fn init() -> Result<()> {
    #[cfg(windows)]
    use_bundled_plugins();
    gst::init().context("GStreamer init")
}

/// The Windows release ships GStreamer next to `klimpa.exe` (plugins in
/// `lib/gstreamer-1.0`); point GStreamer there unless the environment already says otherwise.
#[cfg(windows)]
fn use_bundled_plugins() {
    let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) else { return };
    let plugins = dir.join("lib").join("gstreamer-1.0");
    let scanner = dir.join("gst-plugin-scanner.exe");
    // SAFETY: called at the very start of main, before any other thread exists.
    unsafe {
        if plugins.is_dir() && std::env::var_os("GST_PLUGIN_SYSTEM_PATH").is_none() {
            std::env::set_var("GST_PLUGIN_SYSTEM_PATH", &plugins);
        }
        if scanner.is_file() && std::env::var_os("GST_PLUGIN_SCANNER").is_none() {
            std::env::set_var("GST_PLUGIN_SCANNER", &scanner);
        }
    }
}

/// Returns the names of GStreamer elements needed for MP4/H.264 playback that are missing.
pub fn missing_elements() -> Vec<&'static str> {
    let has = |name: &str| gst::ElementFactory::find(name).is_some();
    let mut missing: Vec<&'static str> = ["playbin", "qtdemux", "videoconvert", "videoscale", "appsink"]
        .into_iter()
        .filter(|n| !has(n))
        .collect();
    if !["v4l2h264dec", "avdec_h264", "openh264dec"].iter().any(|n| has(n)) {
        missing.push("H.264 decoder (gst-libav)");
    }
    missing
}

impl Player {
    pub fn open(
        path: &Path,
        start_s: f64,
        on_frame: impl Fn(SharedPixelBuffer<Rgba8Pixel>) + Send + Sync + 'static,
    ) -> Result<Player> {
        // GStreamer needs an absolute path (the media root may be given as ".").
        let path = std::path::absolute(path).context("absolute path")?;
        let uri = gst::glib::filename_to_uri(&path, None).context("file uri")?;

        let appsink = gst_app::AppSink::builder()
            .caps(
                &gst::Caps::builder("video/x-raw")
                    .field("format", "RGBA")
                    .field("width", FRAME_WIDTH as i32)
                    .field("height", FRAME_HEIGHT as i32)
                    .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                    .build(),
            )
            .max_buffers(2)
            .drop(true)
            .build();
        appsink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                    let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                    let expected = (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize;
                    if map.len() >= expected {
                        let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                            &map[..expected],
                            FRAME_WIDTH,
                            FRAME_HEIGHT,
                        );
                        on_frame(pixels);
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );

        // videoscale keeps the aspect ratio by adding black borders.
        let convert = gst::ElementFactory::make("videoconvert").build()?;
        let scale = gst::ElementFactory::make("videoscale").build()?;
        let bin = gst::Bin::new();
        bin.add_many([&convert, &scale, appsink.upcast_ref()])?;
        gst::Element::link_many([&convert, &scale, appsink.upcast_ref()])?;
        let pad = convert.static_pad("sink").context("sink pad")?;
        bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;

        let playbin = gst::ElementFactory::make("playbin")
            .property("uri", uri.as_str())
            .property("video-sink", &bin)
            .build()?;
        // Keep the pitch when playing slower or faster.
        if let Ok(scaletempo) = gst::ElementFactory::make("scaletempo").build() {
            playbin.set_property("audio-filter", &scaletempo);
        }

        playbin.set_state(gst::State::Paused)?;
        let _ = playbin.state(gst::ClockTime::from_seconds(5));
        if start_s > 1.0 {
            let _ = playbin.seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                gst::ClockTime::from_seconds_f64(start_s),
            );
        }
        playbin.set_state(gst::State::Playing)?;
        Ok(Player { playbin, rate: 1.0 })
    }

    pub fn position(&self) -> Option<f64> {
        self.playbin.query_position::<gst::ClockTime>().map(|t| t.seconds_f64())
    }

    pub fn duration(&self) -> Option<f64> {
        self.playbin.query_duration::<gst::ClockTime>().map(|t| t.seconds_f64())
    }

    pub fn is_playing(&self) -> bool {
        self.playbin.current_state() == gst::State::Playing
    }

    pub fn set_playing(&self, playing: bool) {
        let state = if playing { gst::State::Playing } else { gst::State::Paused };
        let _ = self.playbin.set_state(state);
    }

    pub fn seek(&self, seconds: f64) {
        let pos = gst::ClockTime::from_seconds_f64(seconds.max(0.0));
        let _ = self.playbin.seek(
            self.rate,
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            pos,
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
        if let Some(pos) = self.position() {
            self.seek(pos);
        }
    }

    /// Returns the next pending end-of-stream or error event, if any.
    pub fn poll_event(&self) -> Option<Event> {
        let bus = self.playbin.bus()?;
        let msg = bus.pop_filtered(&[gst::MessageType::Eos, gst::MessageType::Error])?;
        match msg.view() {
            gst::MessageView::Eos(_) => Some(Event::Eos),
            gst::MessageView::Error(e) => Some(Event::Error(e.error().to_string())),
            _ => None,
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
    }
}
