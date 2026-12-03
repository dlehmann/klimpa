//! Scans the `soundfonts` and `videos` folders.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::sf2::{self, PresetHeader};

/// Name of the optional per-course file that defines the lesson order.
pub const COURSE_FILE: &str = "course.json";

/// Icon indices; must match the `icons` array in `ui/theme.slint`.
pub mod icon {
    pub const PIANO: i32 = 0;
    pub const WAVE: i32 = 1;
    pub const ORGAN: i32 = 2;
    pub const STRINGS: i32 = 3;
    pub const GUITAR: i32 = 4;
    pub const DRUMS: i32 = 5;
    pub const CHOIR: i32 = 6;
    pub const BELL: i32 = 7;
    pub const BRASS: i32 = 8;
    pub const LEARN: i32 = 9;
    pub const NOTE: i32 = 10;
}

/// Number of gradients in `ui/theme.slint`.
pub const GRADIENT_COUNT: u32 = 8;

const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "webp"];
const VIDEO_EXT: &[&str] = &["mp4", "mkv", "mov", "webm", "avi", "m4v"];
const AUDIO_EXT: &[&str] = &["mp3", "ogg", "flac", "wav", "m4a", "opus"];

#[derive(Debug, Clone)]
pub struct Instrument {
    pub name: String,
    pub bank: u16,
    pub program: u16,
    pub image: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Soundfont {
    /// File name, used as stable key in the saved state.
    pub file_name: String,
    pub title: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub image: Option<PathBuf>,
    pub instruments: Vec<Instrument>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LessonKind {
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone)]
pub struct Lesson {
    /// Path relative to the videos folder, used as stable key in the saved state.
    pub key: String,
    pub title: String,
    /// Chapter path inside the course, e.g. "02 Easy Songs › 01 Vol. 1".
    pub section: String,
    pub path: PathBuf,
    pub kind: LessonKind,
    /// Sidecar preview image with the same stem (e.g. `Part 1.jpg` for `Part 1.mp4`).
    pub thumb: Option<PathBuf>,
}

/// What a folder below `videos/` is: a structured course or a song tutorial.
/// Set with `"type"` in `course.json`; folders without it are courses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CourseType {
    #[default]
    Course,
    Tutorial,
}

impl CourseType {
    /// Parses the `"type"` value of `course.json`; unknown values fall back to a course.
    fn parse(value: &str) -> CourseType {
        match value.trim().to_ascii_lowercase().as_str() {
            "tutorial" => CourseType::Tutorial,
            "course" => CourseType::Course,
            other => {
                eprintln!("unknown course type '{other}', using 'course'");
                CourseType::Course
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Course {
    pub title: String,
    pub description: String,
    pub kind: CourseType,
    pub image: Option<PathBuf>,
    pub lessons: Vec<Lesson>,
}

#[derive(Debug, Default)]
pub struct Library {
    pub soundfonts: Vec<Soundfont>,
    pub courses: Vec<Course>,
}

impl Library {
    pub fn scan(root: &Path) -> Library {
        Library {
            soundfonts: scan_soundfonts(&root.join("soundfonts")),
            courses: scan_courses(&root.join("videos")),
        }
    }

    pub fn soundfont_index(&self, file_name: &str) -> Option<usize> {
        self.soundfonts.iter().position(|s| s.file_name == file_name)
    }

    pub fn find_lesson(&self, key: &str) -> Option<(usize, usize)> {
        self.courses.iter().enumerate().find_map(|(ci, c)| {
            c.lessons.iter().position(|l| l.key == key).map(|li| (ci, li))
        })
    }
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn stem_of(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

/// Finds `<dir>/<stem>.<image ext>` (case-insensitive extension).
fn find_image(dir: &Path, stem: &str) -> Option<PathBuf> {
    IMAGE_EXT.iter().find_map(|ext| {
        [ext.to_string(), ext.to_ascii_uppercase()].into_iter().find_map(|e| {
            let p = dir.join(format!("{stem}.{e}"));
            p.is_file().then_some(p)
        })
    })
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort_by(|a, b| {
        natural_cmp(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    entries
}

fn scan_soundfonts(dir: &Path) -> Vec<Soundfont> {
    sorted_entries(dir)
        .into_iter()
        .filter(|p| p.is_file() && matches!(ext_of(p).as_str(), "sf2" | "sf3"))
        .filter_map(|path| {
            let presets = match sf2::read_presets(&path) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("skipping {}: {e:#}", path.display());
                    return None;
                }
            };
            let stem = stem_of(&path);
            let image_dir = dir.join(&stem);
            let instruments = presets
                .into_iter()
                .map(|PresetHeader { name, bank, program }| Instrument {
                    image: find_image(&image_dir, &format!("{bank:03}-{program:03}")),
                    name,
                    bank,
                    program,
                })
                .collect();
            Some(Soundfont {
                file_name: path.file_name()?.to_string_lossy().into_owned(),
                title: prettify(&stem),
                size_bytes: fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                image: find_image(dir, &stem),
                instruments,
                path,
            })
        })
        .collect()
}

/// `course.json`: optional course title and the lesson order.
///
/// ```json
/// { "title": "My course", "type": "course", "lessons": ["01 Intro.mp4", { "file": "Part 2/Song.mp4", "title": "Song" }] }
/// ```
/// Paths are relative to the course folder. Lessons that are not listed are appended
/// in natural order, so new files never disappear.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CourseFile {
    pub title: Option<String>,
    /// Short course description shown on the course page.
    pub description: Option<String>,
    /// `"course"` (default) or `"tutorial"`; decides the section on the Learn page.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub lessons: Vec<CourseEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum CourseEntry {
    File(String),
    Detailed { file: String, title: Option<String> },
}

impl CourseEntry {
    fn parts(&self) -> (&str, Option<&str>) {
        match self {
            CourseEntry::File(f) => (f, None),
            CourseEntry::Detailed { file, title } => (file, title.as_deref()),
        }
    }
}

fn read_course_file(course_dir: &Path) -> Option<CourseFile> {
    let path = course_dir.join(COURSE_FILE);
    let text = fs::read_to_string(&path).ok()?;
    match serde_json::from_str(&text) {
        Ok(cf) => Some(cf),
        Err(e) => {
            eprintln!("ignoring broken {}: {e}", path.display());
            None
        }
    }
}

/// Normalizes a relative path for comparison ("a\\b" and "./a/b" become "a/b").
fn normalize_rel(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// Reorders `lessons` as listed in `cf`; unlisted lessons keep their natural order at the end.
fn apply_course_file(course_dir: &Path, cf: &CourseFile, lessons: Vec<Lesson>) -> Vec<Lesson> {
    let rel = |l: &Lesson| {
        normalize_rel(&l.path.strip_prefix(course_dir).unwrap_or(&l.path).to_string_lossy())
    };
    let mut rest: Vec<Option<Lesson>> = lessons.into_iter().map(Some).collect();
    let mut ordered = Vec::with_capacity(rest.len());
    for entry in &cf.lessons {
        let (file, title) = entry.parts();
        let wanted = normalize_rel(file);
        match rest.iter().position(|l| l.as_ref().is_some_and(|l| rel(l) == wanted)) {
            Some(i) => {
                let mut lesson = rest[i].take().unwrap();
                if let Some(t) = title {
                    lesson.title = t.to_string();
                }
                ordered.push(lesson);
            }
            None => eprintln!("{}: '{file}' not found", course_dir.join(COURSE_FILE).display()),
        }
    }
    ordered.extend(rest.into_iter().flatten());
    ordered
}

fn scan_courses(dir: &Path) -> Vec<Course> {
    sorted_entries(dir)
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|course_dir| {
            let mut lessons = Vec::new();
            collect_lessons(dir, &course_dir, &course_dir, &mut lessons);
            let course_file = read_course_file(&course_dir);
            if let Some(cf) = &course_file {
                lessons = apply_course_file(&course_dir, cf, lessons);
            }
            let description = course_file.as_ref().and_then(|cf| cf.description.clone()).unwrap_or_default();
            let kind = course_file.as_ref().and_then(|cf| cf.kind.as_deref()).map(CourseType::parse).unwrap_or_default();
            Course {
                description,
                kind,
                title: course_file
                    .and_then(|cf| cf.title)
                    .unwrap_or_else(|| course_dir.file_name().unwrap_or_default().to_string_lossy().into_owned()),
                image: find_image(&course_dir, "cover"),
                lessons,
            }
        })
        .filter(|c| !c.lessons.is_empty())
        .collect()
}

fn collect_lessons(videos_root: &Path, course_dir: &Path, dir: &Path, out: &mut Vec<Lesson>) {
    let entries = sorted_entries(dir);
    // Stems of video/audio files: images with the same stem are thumbnails, not lessons.
    let media_stems: Vec<String> = entries
        .iter()
        .filter(|p| {
            let ext = ext_of(p);
            p.is_file() && (VIDEO_EXT.contains(&ext.as_str()) || AUDIO_EXT.contains(&ext.as_str()))
        })
        .map(|p| stem_of(p))
        .collect();
    for path in entries {
        if path.is_dir() {
            collect_lessons(videos_root, course_dir, &path, out);
            continue;
        }
        let ext = ext_of(&path);
        let kind = if VIDEO_EXT.contains(&ext.as_str()) {
            LessonKind::Video
        } else if AUDIO_EXT.contains(&ext.as_str()) {
            LessonKind::Audio
        } else if IMAGE_EXT.contains(&ext.as_str())
            && !(dir == course_dir && stem_of(&path) == "cover")
            && !media_stems.contains(&stem_of(&path))
        {
            LessonKind::Image
        } else {
            continue;
        };
        let section = dir
            .strip_prefix(course_dir)
            .map(|rel| {
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(" › ")
            })
            .unwrap_or_default();
        out.push(Lesson {
            key: path
                .strip_prefix(videos_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned(),
            title: stem_of(&path),
            thumb: if kind == LessonKind::Image { None } else { find_image(dir, &stem_of(&path)) },
            section,
            kind,
            path,
        });
    }
}

/// "SGM-v2.01-YamahaGrand-Guit-Bass-v2.7" -> "SGM v2.01 YamahaGrand Guit Bass v2.7"
fn prettify(stem: &str) -> String {
    stem.replace(['_', '-'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Compares strings so that "Part 2" sorts before "Part 10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Stable gradient index derived from a name.
pub fn color_for(name: &str) -> i32 {
    let hash = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    (hash % GRADIENT_COUNT) as i32
}

/// Picks an icon from the preset name, falling back to the General MIDI program family.
pub fn icon_for_instrument(name: &str, bank: u16, program: u16) -> i32 {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if bank >= 120 || has(&["drum", "kit", "perc"]) {
        icon::DRUMS
    } else if has(&["rhodes", "wurli", "e.piano", "epiano", "e-piano", "ep ", "synth", "pad", "lead"]) {
        icon::WAVE
    } else if has(&["piano", "grand", "steinway", "yamaha", "upright", "chateau"]) {
        icon::PIANO
    } else if has(&["organ", "hammond", "b3"]) {
        icon::ORGAN
    } else if has(&["string", "violin", "viola", "cello", "contrabass"]) {
        icon::STRINGS
    } else if has(&["guit", "bass"]) {
        icon::GUITAR
    } else if has(&["choir", "voice", "vox", "aah", "ooh"]) {
        icon::CHOIR
    } else if has(&["bell", "celesta", "vibra", "marimba", "glock", "xylo", "chime"]) {
        icon::BELL
    } else if has(&["trumpet", "horn", "brass", "sax", "trombone", "flute", "clarinet", "oboe"]) {
        icon::BRASS
    } else {
        match program {
            0..=7 => icon::PIANO,
            8..=15 => icon::BELL,
            16..=23 => icon::ORGAN,
            24..=39 => icon::GUITAR,
            40..=51 => icon::STRINGS,
            52..=54 => icon::CHOIR,
            55..=79 => icon::BRASS,
            80..=103 => icon::WAVE,
            112..=119 => icon::DRUMS,
            _ => icon::NOTE,
        }
    }
}

pub fn icon_for_soundfont(sf: &Soundfont) -> i32 {
    let first = sf.instruments.first();
    let by_title = icon_for_instrument(&sf.title, 0, 999);
    if by_title != icon::NOTE {
        by_title
    } else {
        first.map(|i| icon_for_instrument(&i.name, i.bank, i.program)).unwrap_or(icon::NOTE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort() {
        let mut v = vec!["Part 10", "Part 2", "part 1", "00 Intro", "Bonus"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["00 Intro", "Bonus", "part 1", "Part 2", "Part 10"]);
    }

    #[test]
    fn course_file_order() {
        let dir = Path::new("/c");
        let lesson = |p: &str| Lesson {
            key: p.into(),
            title: p.into(),
            section: String::new(),
            path: dir.join(p),
            kind: LessonKind::Video,
            thumb: None,
        };
        let lessons = vec![lesson("a.mp4"), lesson("b/c.mp4"), lesson("d.mp4")];
        let cf: CourseFile = serde_json::from_str(
            r#"{"lessons": [{"file": "./b/c.mp4", "title": "C"}, "d.mp4", "missing.mp4"]}"#,
        )
        .unwrap();
        let out = apply_course_file(dir, &cf, lessons);
        let titles: Vec<&str> = out.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["C", "d.mp4", "a.mp4"]);
    }

    #[test]
    fn course_type() {
        let parse = |json: &str| {
            let cf: CourseFile = serde_json::from_str(json).unwrap();
            cf.kind.as_deref().map(CourseType::parse).unwrap_or_default()
        };
        assert_eq!(parse(r#"{"lessons": []}"#), CourseType::Course);
        assert_eq!(parse(r#"{"type": "course"}"#), CourseType::Course);
        assert_eq!(parse(r#"{"type": "Tutorial"}"#), CourseType::Tutorial);
        assert_eq!(parse(r#"{"type": "something"}"#), CourseType::Course);
    }

    #[test]
    fn icons() {
        assert_eq!(icon_for_instrument("Yamaha Grand", 0, 0), icon::PIANO);
        assert_eq!(icon_for_instrument("Standard", 128, 0), icon::DRUMS);
        assert_eq!(icon_for_instrument("Whatever", 0, 49), icon::STRINGS);
    }
}
