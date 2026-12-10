// Release builds on Windows open no console window next to the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod achievements;
mod app;
mod chord;
mod greeting;
mod i18n;
mod jam;
mod library;
mod looper;
mod midi;
#[cfg(target_os = "linux")]
mod osk;
/// The screen keyboard helper is Wayland-only; elsewhere the system handles text input.
#[cfg(not(target_os = "linux"))]
mod osk {
    pub fn connect(_: &crate::AppWindow) {}
    pub fn tapped(_: f32, _: f32) {}
}
mod paths;
mod recorder;
mod recordings;
mod rhythm;
mod scales;
mod score;
mod seq;
mod sf2;
mod stats;
mod state;
mod synth;
mod trainer;
mod video;

slint::include_modules!();

use std::path::PathBuf;

/// Command line: `klimpa [--fullscreen] [media root]`.
struct Args {
    /// Media folder from the command line or `KLIMPA_ROOT`; otherwise the one chosen in the
    /// settings or the default folder is used.
    root: Option<PathBuf>,
    fullscreen: bool,
}

fn parse_args() -> Args {
    let mut fullscreen = std::env::var_os("KLIMPA_FULLSCREEN").is_some_and(|v| v != "0");
    let mut root = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--fullscreen" | "-f" => fullscreen = true,
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let root = root.or_else(|| std::env::var("KLIMPA_ROOT").ok().map(PathBuf::from));
    Args { root, fullscreen }
}

fn main() -> anyhow::Result<()> {
    let args = parse_args();
    if let Err(e) = video::init() {
        eprintln!("video playback disabled: {e:#}");
    }
    let ui = AppWindow::new()?;
    if args.fullscreen {
        ui.window().set_fullscreen(true);
    }
    // Raw touch events give the on-screen keyboard real multi-touch (winit backend only;
    // Slint itself forwards just one finger).
    {
        use slint::winit_030::WinitWindowAccessor;
        ui.window().on_winit_window_event(app::winit_event);
    }
    osk::connect(&ui);
    app::setup(&ui, args.root);
    ui.run()?;
    app::shutdown();
    Ok(())
}
