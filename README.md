<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/klimpa-logo-dark.svg">
    <img src="assets/klimpa-logo.svg" alt="Klimpa" width="420">
  </picture>
</p>

# Klimpa

Klimpa turns a Linux tablet next to your digital piano into a practice companion. Connect
the piano via USB-MIDI and Klimpa plays it with any SoundFont instrument, shows the notes
and chords you play, accompanies you with a band, records loops and plays your video piano
courses while it keeps track of your progress and practice time. It is made for touch
screens and runs as a full-screen app, for example on a Microsoft Surface standing on the
music rest.

Klimpa ships without media: bring your own SoundFonts and video courses (see
[Media folder](#media-folder)) and respect their licenses.

## Features

- **Home** (shown on start, or tap *Klimpa* at the top left): a greeting that fits the time of day,
  the lesson, chord level and scale to continue with, the practice time of the last
  seven days and the current streak.
- **Play**: pick a SoundFont and an instrument (picture tiles), favorites (shown above the SoundFonts, the star removes one), live display of the
  played notes on a keyboard, chord detection, volume/reverb/chorus. A grand staff writes
  down what you play: the current chord in big letters, the previous ones with their names
  next to it. While the metronome
  runs, the staff scrolls in its tempo with a bar line before every first beat, and the notes
  get their values (whole to sixteenth notes); without it, bars show how long they were held.
  The staff starts empty every time the page is opened.
  The last sound is restored on start. A metronome (30–240 BPM,
  2/4, 3/4, 4/4 or 6/8, own volume) can be switched on, and everything you play can be
  recorded, played back and saved as MIDI or WAV (see *Recordings*); with the metronome on
  the recording starts at the bar line, so the MIDI file lines up with its bars.
- **Jam Session**: choose a common chord progression (Pop I–V–vi–IV, 50s, 12-bar blues,
  jazz ii–V–I, Andalusian, …) in any key, a style (Pop, Rock, Ballad, Funk, Disco, Bossa
  Nova, Reggae, Swing, Blues shuffle) with matching drums, an accompaniment instrument and
  bass, each with its own volume. The current and next chord are shown and
  light up green when you play the right chord; the on-screen keyboard marks the chord
  tones. *Improvise* marks the notes that fit the accompaniment on the keyboard: pentatonic,
  blues scale or the full scale of the key (minor progressions and the 12-bar blues use the
  minor variants). Recording captures your playing together with the accompaniment
  (starting it if needed) and saves it as MIDI (one track per part) or WAV.
- **Learn**: video courses shown like a streaming service, with an optional description per
  course, split into *Courses* and song *Tutorials* (set per folder in `course.json`). A
  search field (title, description and lesson titles; tapping it opens the system's
  on-screen keyboard) and the filters *Started* and *Completed* narrow both lists down. Progress is saved per lesson (resume where you stopped, reset per lesson, per
  course or for everything in *Settings*). Lessons can be marked as watched by hand, in the list and in the player. While
  watching you can play along with the last selected sound; the played chord is shown.
  Speed control (keeps the pitch) and A–B loop. The controls sit below the video, never on
  top of it.
- **Loop Station**: record up to 12 tracks over a loop of 1, 2, 4 or 8 bars (metronome, one
  bar count-in, optional quantization), each with its own sound and volume, shown as tiles
  with a note preview; add drum tracks in the jam styles; mute or delete tracks. Saved loops
  have their own page with preview, sorting and WAV export.
- **Recordings**: whenever a recording or loop is saved, Klimpa asks for a file name and
  suggests one made of date, time and what was played, e.g.
  `2026-12-03 18.42 Jam Bossa Nova in G-Dur`. All files go into `recordings/`; the
  *Recordings* page lists them (newest first or A–Z, all/WAV/MIDI) and plays, renames and
  deletes them. MIDI files are played with the General MIDI SoundFont.
- **Chord trainer** (in *Learn*): eight levels from the chords you always need (C, F, G,
  Am, Dm, Em) to inversions, seventh chords, all 24 major and minor chords and rarer
  colours. Each level starts with a short explanation of how its chords are built, then
  goes through three phases: getting to know (with hints), practice (hints on demand,
  mistakes come back more often) and a final round without hints that earns up to three
  stars. Klimpa shows the chord and its notes; the hint marks the keys with note names and
  fingering. A correct chord is praised with a little confetti, and after a level the
  matching chord progression can be started in the jam session.
- **Scale trainer** (in *Learn*): 15 major and minor scales with their standard fingering
  for the right and the left hand. Play the scale up and down one octave; the keyboard shows
  the note names and fingers, the next key is marked and the places where the hand crosses
  (thumb under, finger over) are highlighted. Afterwards Klimpa shows mistakes, time, notes
  per minute and evenness, a bar chart of the distances from note to note and a tip, e.g.
  when the crossings were slower than the rest. Up to three stars per scale and hand.
- **Rhythm trainer** (in *Learn*): nine rhythms from quarter notes to syncopation,
  offbeats, sixteenths, triplets and the son clave, each shown as blocks on a beat grid
  with how to count it. Listen to it first (hand claps), then play it on any key with the
  metronome after a one-bar count-in (optionally Klimpa taps along). Every note is judged:
  hits, average deviation, whether you tend to rush or drag, and stars.
- **Statistics**: practice time per day (playing and watching lessons), comparison with the
  week before, current and longest streak, totals and played notes; can be reset in *Settings*.
  Drag or flick the daily bars to go back in time, or switch to a calendar year. Tap a day for
  its details.
- **Achievements** (in *Statistics*): 15 goals for practising regularly, playing and
  learning, with their progress, and a secret one. Earlier practice counts, too, and unlocked achievements stay
  when statistics or learning progress are reset.
- **Settings**: note names, names on the keys, UI language, rescanning media, resetting statistics or all learning progress and shutting
  the device down.
- The on-screen keyboard plays several notes at once and you can slide over the keys
  (multi-touch needs the winit backend, i.e. a desktop session).
- Runs in a desktop session (GNOME, X11/Wayland) or directly on the console (KMS/DRM) and is
  fully operable by touch.

Written in Rust with [Slint](https://slint.dev), [FluidSynth](https://www.fluidsynth.org)
and GStreamer.

## Getting started

### Prebuilt releases

Every version tag (`v1.2.3`) builds a release on
[GitHub](https://github.com/dlehmann/klimpa/releases) (workflow `.github/workflows/release.yml`):

- **Windows** (`klimpa-<version>-windows-x86_64.zip`): unpack anywhere and start `klimpa.exe`.
  FluidSynth and GStreamer are included.
- **CachyOS / Arch Linux** (`klimpa-<version>-1-x86_64.pkg.tar.zst`): install with
  `sudo pacman -U klimpa-*.pkg.tar.zst` and start Klimpa from the app menu.
- **Ubuntu 26.04** (`klimpa_<version>-1_amd64.deb`): install with
  `sudo apt install ./klimpa_*_amd64.deb` (pulls in FluidSynth and the GStreamer plugins)
  and start Klimpa from the app menu.

All use `klimpa` in your home folder (`~/klimpa`, on Windows `C:\Users\<name>\klimpa`) as
media folder and create it with its sub-folders on first start; it can be changed in
*Settings*.

To publish a new version, raise `version` in `Cargo.toml`, commit, then tag and push:
`git tag v1.2.3 && git push origin v1.2.3`. The workflow stops if tag and `Cargo.toml` differ.

### Requirements

- Linux with a desktop session (GNOME on Wayland or X11) or a KMS/DRM console; Windows works
  too (see [Prebuilt releases](#prebuilt-releases))
- Rust 1.95 or newer (required by Slint 1.19), installed with [rustup](https://rustup.rs)
- FluidSynth 2, ALSA and GStreamer 1.x with the base, good and libav plugins
- a digital piano or keyboard with USB-MIDI (optional: the on-screen keyboard works
  without one)
- at least one SoundFont (`.sf2`/`.sf3`); a General MIDI SoundFont with drum kits is
  needed for the jam session and the drums of the loop station

### Install the dependencies

Ubuntu / Debian (on a Surface `deploy/surface-setup.sh` installs these plus the
linux-surface kernel for touch support, see [Reference setup](#reference-setup-surface-pro-7-with-ubuntu)):

```sh
sudo apt install git build-essential pkg-config libfluidsynth-dev libasound2-dev \
  libudev-dev libinput-dev libxkbcommon-dev libgbm-dev libdrm-dev libfontconfig-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-libav fonts-inter
curl https://sh.rustup.rs -sSf | sh
```

Arch Linux:

```sh
sudo pacman -S git base-devel rustup fluidsynth alsa-lib gstreamer gst-plugins-base \
  gst-plugins-good gst-libav
rustup default stable
```

### Get the source and build

```sh
git clone <repository url> klimpa
cd klimpa
cargo build --release
cargo test
```

The release binary is `target/release/klimpa`.

### Prepare a media folder

Klimpa reads everything from one media folder. Without a folder argument it uses the folder
chosen in *Settings* (*Change*), by default `~/klimpa`; missing sub-folders are created. *Settings*
also has a short guide to the folder layout, `course.json` and pictures.

The repository folder itself works fine as well: it already contains the empty folders
`soundfonts/`, `videos/`, `loops/` and `recordings/` (only their `.gitkeep` is tracked,
everything you put into them is ignored by git).

```sh
cp /path/to/*.sf2 soundfonts/
```

Put each course into its own folder below `videos/` (see [Media folder](#media-folder)).
Optional helpers in `tools/` download instrument pictures, create video thumbnails and
write a `course.json` per course.

### Run

```sh
./target/release/klimpa                     # media folder from Settings
./target/release/klimpa .                   # this folder as media folder
./target/release/klimpa --fullscreen .      # full screen
```

A folder given on the command line or with `KLIMPA_ROOT` wins over the one from *Settings*.
On the very first start (no state file yet) Klimpa remembers the folder it was started with
if it is given or contains `soundfonts/` and `videos/`, and takes over a `state.json` that
older versions kept there. See [Configuration](#configuration) for audio settings. To install Klimpa as an app with a launcher and autostart, see
[Installation](#installation).

## Media folder

```
<media root>/
├── soundfonts/
│   ├── Grand-Piano.sf2
│   ├── Grand-Piano.jpg               # SoundFont cover (optional)
│   └── Grand-Piano/                  # instrument pictures (optional)
│       └── 000-000.jpg               # <bank:03>-<program:03>.jpg
├── videos/
│   └── <course>/                     # one folder per course
│       ├── course.json               # lesson order and titles (optional)
│       ├── cover.jpg                 # course cover (optional)
│       ├── 01 Chapter/               # chapters may be nested freely
│       │   ├── 01 Lesson.mp4
│       │   └── 01 Lesson.jpg         # thumbnail = same name as the video (optional)
│       └── ...
├── loops/                            # saved loops (written by the app)
└── recordings/                       # saved MIDI and WAV files (written by the app)
```

- Without a `course.json` lessons are sorted naturally by path ("Part 2" before
  "Part 10"); sub-folders become chapter headings.
- Supported lesson files: videos (mp4, mkv, mov, webm, avi, m4v), audio (mp3, ogg, flac,
  wav, m4a, opus) and images (jpg, png, webp; shown full screen, e.g. sheet music).
- Missing pictures are replaced by a gradient with a matching icon.
- `tools/` contains scripts that download instrument pictures, generate thumbnails and
  write a `course.json` for every course (`tools/make_course_json.py videos/`).

### course.json

```json
{
  "title": "Piano Basics",
  "description": "First steps at the piano: posture, notes, simple chords and songs.",
  "type": "course",
  "lessons": [
    "01 Getting Started/01 Welcome.mp4",
    { "file": "01 Getting Started/02 posture_final_v2.mp4", "title": "Posture" }
  ]
}
```

- `title` (optional) replaces the folder name as course title.
- `description` (optional) is shown on the course page below the title.
- `type` (optional) is `"course"` or `"tutorial"` and decides whether the folder appears
  under *Courses* or *Tutorials* on the Learn page. Without it the folder is a course.
- `lessons` lists files relative to the course folder in the order they are shown; an entry
  is a path or an object with `file` and an optional display `title`.
- Files that are not listed are appended in natural order, so new files never disappear.
  Listed files that do not exist are skipped with a warning on the console.
- Progress is stored by file path, so reordering keeps it.

#### Creating a course.json

1. Generate a first version for every course that does not have one yet:

   ```sh
   python3 tools/make_course_json.py videos/
   ```

   It lists all lessons in the order the app would show them anyway (natural sort by
   path) and uses the folder name as title. Existing files are kept; `--force`
   overwrites them.
2. Edit `videos/<course>/course.json` in a text editor: move entries into the right
   order, turn an entry into `{ "file": "…", "title": "…" }` to give it a nicer title,
   add a `description` and set `type` to `"tutorial"` for song tutorials. Paths are relative to the course folder and use `/`.
3. In Klimpa tap *Rescan* in *Settings* (or restart the app) to load the changes.

The file must be valid JSON in UTF-8. If it cannot be read, Klimpa ignores it, prints
`ignoring broken …/course.json` on the console and falls back to the natural order.

### Pictures

All pictures are optional; without one Klimpa draws a colored gradient with a matching
icon. Supported formats are JPEG, PNG and WebP (`.jpg`, `.jpeg`, `.png`, `.webp`, the
extension may be upper case). Pictures are cropped to fill their tile, so keep the
important part in the middle. If several formats exist for the same name, the first one in
the order jpg, jpeg, png, webp is used.

| Picture            | File                                                       | Shown as                         | Suggested size |
|--------------------|------------------------------------------------------------|----------------------------------|----------------|
| Course cover       | `videos/<course>/cover.jpg`                                | course tile and course page      | 1280 × 720     |
| Lesson thumbnail   | next to the lesson, same name: `01 Welcome.mp4` → `01 Welcome.jpg` | lesson list                 | 480 × 270      |
| SoundFont cover    | next to the SoundFont, same name: `Grand-Piano.sf2` → `Grand-Piano.jpg` | SoundFont tile         | 480 × 320      |
| Instrument picture | `soundfonts/<SoundFont name>/<bank>-<program>.jpg`, both three digits, e.g. `Grand-Piano/000-004.jpg` for bank 0, program 4 | instrument tile | 480 × 320 |

- A picture with the same name as a video or audio file is its thumbnail; every other
  picture inside a course folder (except `cover.*` in the course folder itself) is a
  lesson of its own and is shown full screen, e.g. sheet music.
- Bank and program of every preset are listed by `python3 tools/sf2_presets.py
  soundfonts/<file>.sf2`.
- The helper scripts create these files automatically:
  `tools/make_thumbnails.py videos/` writes lesson thumbnails and course covers from the
  videos (needs `ffmpeg`), `tools/fetch_instrument_images.py soundfonts/` writes SoundFont
  covers and instrument pictures from Wikimedia Commons. Both keep existing pictures, so
  your own pictures are never overwritten (see `tools/README.md`).
- Tap *Rescan* in *Settings* after adding pictures.

### Jam session and loop station sounds

Accompaniment, drums and the metronome come from a General MIDI SoundFont: the app picks the
SoundFont that has drum kits (bank 128) and the most instruments, e.g. SGM. Without one the
jam session shows a hint. Loaded SoundFonts stay in memory only while they are needed.

### Loops and WAV export

Loops are saved as JSON in `loops/` (one file per loop). *Save* asks for a name the first
time, *Load* opens the saved loops. *As WAV* renders
the loop offline at 48 kHz/16 bit into `recordings/<name>.wav` (the name is asked for, the
loop's name is suggested). Two passes are rendered and
only the second is written, so the file contains the release and reverb tails of the
previous pass and loops seamlessly. Files that older versions wrote to `exports/` are moved
to `recordings/` on start.

## Touch gestures

| Where             | Gesture                         | Action                     |
|-------------------|---------------------------------|----------------------------|
| everywhere¹       | swipe from left to right        | back to previous screen    |
| on-screen keyboard | press keys with several fingers | play chords               |
| on-screen keyboard | slide a finger over the keys   | glissando                  |
| lists and grids   | drag up/down                    | scroll                     |
| sliders           | tap or drag                     | set value                  |
| lesson list       | tap the circle                  | mark as watched / unwatched |
| video player      | tap the picture                 | show/hide controls         |
| video player      | double tap left / right half    | jump 10 s back / forward   |
| video player      | swipe down                      | close player               |

¹ Not in the play view, the jam session and the loop station, where sliding over the
keyboard must not navigate away.

## Installation

### Desktop app (GNOME)

`deploy/install-desktop.sh` adds Klimpa to the app grid and the dock (and with
`--autostart` starts it on login). It expects the repository with a release build in
`~/klimpa` (override with `KLIMPA_DIR`). The launcher keeps the screen on and prevents
suspend while Klimpa runs.

## Reference setup: Surface Pro 7 with Ubuntu

Klimpa is developed for a Microsoft Surface Pro 7 that stands on the music rest of a digital
piano and works as a dedicated piano appliance: it boots straight into Klimpa in full
screen and is used by touch only.

| Part        | Used here                                                           |
|-------------|---------------------------------------------------------------------|
| Tablet      | Surface Pro 7, touch screen 2736 × 1824                              |
| System      | Ubuntu 26.04 LTS desktop, GNOME on Wayland                           |
| Kernel      | [linux-surface](https://github.com/linux-surface/linux-surface) with `iptsd` (touch screen and pen) |
| Piano       | any digital piano or keyboard with USB-MIDI, on the USB-A port      |
| Audio       | the tablet's speakers or headphone jack (ALSA `default` via PipeWire) |

### 1. Install Ubuntu

Install the Ubuntu desktop as usual (a USB keyboard or the Type Cover helps during
installation). Then disable Secure Boot in the Surface UEFI (hold *Volume Up* while
pressing *Power*), because the linux-surface kernel is not signed by Microsoft.
Alternatively keep Secure Boot and enroll the linux-surface key with
`linux-surface-secureboot-mok` (see the comments in `deploy/surface-setup.sh`).

### 2. Surface kernel

```sh
sudo apt install git
git clone <repository url> /tmp/klimpa-src
sudo bash /tmp/klimpa-src/deploy/surface-setup.sh
sudo reboot
```

The script installs all updates, adds the linux-surface repository and installs the Surface
kernel with `iptsd` for the touch screen (plus the libraries for building Klimpa yourself).
After the reboot `uname -r` should end in `-surface` and the touch screen should work with
several fingers.

### 3. Install Klimpa and the media

Download `klimpa_<version>-1_amd64.deb` from the
[releases](https://github.com/dlehmann/klimpa/releases) and install it:

```sh
sudo apt install ./klimpa_*_amd64.deb
```

Copy your SoundFonts to `~/klimpa/soundfonts/` and your courses to `~/klimpa/videos/`
(see [Media folder](#media-folder)), e.g. from another computer:

```sh
rsync -a --partial soundfonts videos <user>@<surface>:~/klimpa/
```

At least one General MIDI SoundFont with drum kits (bank 128) is needed for the jam
session and the loop station drums.

### 4. Start Klimpa automatically

```sh
bash /usr/share/klimpa/install-desktop.sh --autostart
```

This starts Klimpa in full screen from the dock and at login and keeps the screen on while
it runs. Then in the GNOME settings:

- *System → Users → Automatic Login*: on, so the tablet starts straight into Klimpa.
- *Accessibility → Typing → Screen Keyboard*: on, for the few text fields of the desktop.

Klimpa can be closed or the tablet shut down from *Settings* in the app.

### Updating

Install the `.deb` of the new release the same way (`sudo apt install ./klimpa_*_amd64.deb`)
and restart Klimpa (close it in *Settings* and tap the icon in the dock). Media, progress
and settings stay where they are.

## Configuration

| Environment variable  | Default             | Meaning                                        |
|-----------------------|---------------------|------------------------------------------------|
| `KLIMPA_ROOT`         | from *Settings*     | media root (also first CLI argument)           |
| `KLIMPA_FULLSCREEN`   | –                   | `1` = start in full screen (`--fullscreen`)    |
| `KLIMPA_STATE`        | see below           | where progress and settings are saved          |
| `KLIMPA_AUDIO_DEVICE` | `default`           | ALSA (Windows: WASAPI) device for FluidSynth   |
| `KLIMPA_SAMPLE_RATE`  | `48000`             | sample rate                                    |
| `KLIMPA_PERIOD_SIZE`  | `128`               | ALSA period size (lower = less latency)        |
| `KLIMPA_PERIODS`      | `4`                 | number of ALSA periods                         |
| `KLIMPA_SNAPSHOT_DIR` | –                   | dev aid: saves a PNG of every screen and quits |

FluidSynth and video sound share the ALSA device. Without PulseAudio/PipeWire use an ALSA
`dmix` device (or `default` if it already mixes) so both can play at the same time.

Progress and settings (including the chosen media folder) are saved in `state.json` in the
config folder: `~/.config/klimpa/` on Linux, `%APPDATA%\klimpa\` on Windows.

Note names (C D E F G A B or German C D E F G A H) and the UI language (German/English) can be
switched in *Settings*. *Names on keys* sets when the keyboard on the Play, Jam and Looper
pages and in the video player shows them: off, pressed (default) or always (black keys
only when pressed). The trainers show names as part of their hints instead.

## Translations

UI texts in `.slint` files are English and wrapped in `@tr()`; the German catalog is
`lang/de/LC_MESSAGES/klimpa.po` and is bundled at build time. Strings built in Rust use
`i18n::tr(en, de)`.

## License

Klimpa is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. See [LICENSE](LICENSE).

Third-party components keep their own licenses, among them
[Slint](https://slint.dev) (used under GPL-3.0), [FluidSynth](https://www.fluidsynth.org)
and [GStreamer](https://gstreamer.freedesktop.org) (LGPL-2.1, linked dynamically) and the
Rust crates listed in `Cargo.lock`.

No SoundFonts, instrument pictures or course videos are part of this repository. The
helper script `tools/fetch_instrument_images.py` only downloads freely licensed photos from
Wikimedia Commons and records author and license in `soundfonts/IMAGE_CREDITS.md`.
