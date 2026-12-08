//! Where picos keeps its own files (DESIGN.md §5.7): settings in the OS
//! config directory, recent files in the data directory, thumbnails in the
//! cache directory.
//!
//! Setting `PICOS_PROFILE_DIR` moves all three under one folder, as
//! `{config,data,cache}`, together with the webview's own data (its cache
//! and storage) as `webview` where the platform allows it, and the
//! screenshots picos saves as `screenshots`, so tests, measurements, and
//! end-to-end runs never touch the user's real profile or folders.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, Runtime};

/// Environment variable that replaces the OS directories with one folder.
pub const PROFILE_DIR_ENV: &str = "PICOS_PROFILE_DIR";

/// The directories picos writes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The webview's data directory; `None` keeps the platform's default.
    /// WebView2 and WebKitGTK use it; WKWebView on macOS ignores it.
    pub webview: Option<PathBuf>,
    /// Where screenshots are saved; `None` is the Screenshots folder in the
    /// user's Pictures folder (`capture.rs`).
    pub screenshots: Option<PathBuf>,
}

impl Profile {
    /// The directories under `PICOS_PROFILE_DIR` when it is set and not
    /// empty, otherwise the OS directories Tauri resolves for the app.
    pub fn resolve<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Self> {
        match std::env::var_os(PROFILE_DIR_ENV) {
            Some(root) if !root.is_empty() => Ok(Self::under(&std::path::absolute(root)?)),
            _ => {
                let paths = app.path();
                Ok(Self {
                    config: paths.app_config_dir()?,
                    data: paths.app_data_dir()?,
                    cache: paths.app_cache_dir()?,
                    webview: None,
                    screenshots: None,
                })
            }
        }
    }

    /// The layout used for `PICOS_PROFILE_DIR`.
    pub fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
            webview: Some(root.join("webview")),
            screenshots: Some(root.join("screenshots")),
        }
    }
}

/// Writes `bytes` to `path` through a temporary file in the same folder
/// that is flushed to disk and then renamed over `path`, so readers and a
/// crash see either the old contents or the new ones, never a mix
/// (DESIGN.md §8.4). Creates the folder if needed.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no folder"))?;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_dir_holds_every_directory() {
        let root = Path::new("profile");
        assert_eq!(
            Profile::under(root),
            Profile {
                config: root.join("config"),
                data: root.join("data"),
                cache: root.join("cache"),
                webview: Some(root.join("webview")),
                screenshots: Some(root.join("screenshots")),
            }
        );
    }

    #[test]
    fn atomic_write_creates_folders_and_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("file.json");
        write_atomically(&path, b"first").unwrap();
        write_atomically(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        // No temporary file is left next to it.
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["file.json"]);
    }
}
