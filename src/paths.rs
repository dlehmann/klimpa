//! Where Klimpa keeps its files: the media folder (SoundFonts, courses, loops, recordings)
//! and the state file with progress and settings.

use std::path::{Path, PathBuf};

/// Folders every media folder gets.
pub const MEDIA_FOLDERS: [&str; 4] = ["soundfonts", "videos", "loops", "recordings"];

/// `Klimpa` in the user's documents folder (home folder if there is none).
pub fn default_media_root() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Klimpa")
}

/// `KLIMPA_STATE`, otherwise `state.json` in the user's config folder
/// (`~/.config/klimpa` on Linux, `%APPDATA%\klimpa` on Windows).
pub fn state_file() -> PathBuf {
    if let Some(path) = std::env::var_os("KLIMPA_STATE") {
        return PathBuf::from(path);
    }
    dirs::config_dir().unwrap_or_default().join("klimpa").join("state.json")
}

/// Earlier versions kept `state.json` inside the media folder. Copies it to `state` if
/// there is no state file yet; true if it did.
pub fn adopt_legacy_state(media_root: &Path, state: &Path) -> bool {
    let legacy = media_root.join("state.json");
    if state.exists() || !legacy.is_file() {
        return false;
    }
    if let Some(dir) = state.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match std::fs::copy(&legacy, state) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("could not copy {} to {}: {e}", legacy.display(), state.display());
            false
        }
    }
}

/// A folder with `soundfonts/` and `videos/` is taken for a media folder.
pub fn looks_like_media_root(root: &Path) -> bool {
    root.join("soundfonts").is_dir() && root.join("videos").is_dir()
}

/// Absolute form of `path` (relative to the working directory), without resolving links.
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Creates the media folder with its sub-folders where they are missing.
pub fn prepare_media_root(root: &Path) -> std::io::Result<()> {
    for folder in MEDIA_FOLDERS {
        std::fs::create_dir_all(root.join(folder))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("klimpa-paths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn legacy_state_is_copied_once() {
        let dir = temp_dir("legacy");
        let media = dir.join("media");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("state.json"), "{\"cats\": 3}").unwrap();
        let state = dir.join("config").join("state.json");
        assert!(adopt_legacy_state(&media, &state));
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "{\"cats\": 3}");
        // An existing state file is never overwritten.
        std::fs::write(media.join("state.json"), "{}").unwrap();
        assert!(!adopt_legacy_state(&media, &state));
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "{\"cats\": 3}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_root_gets_its_folders() {
        let dir = temp_dir("prepare");
        let root = dir.join("Klimpa");
        prepare_media_root(&root).unwrap();
        for folder in MEDIA_FOLDERS {
            assert!(root.join(folder).is_dir());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
