//! Files the user asks picos to open from outside the app: command-line
//! arguments (which is also how Windows and Linux pass a double-clicked
//! file), a second launch while picos is running, and macOS "Open With".
//!
//! Requests wait here until the UI takes them, so a request that arrives
//! while the window is still loading is not lost.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, Runtime, State, Url};

use crate::commands::CommandError;
use crate::grants::PathGrants;
use crate::window::MAIN;

/// Event telling the UI that a request is waiting in [`PendingOpen`].
pub const OPEN_REQUESTED: &str = "open-requested";

/// The most recent open request; a newer one replaces an older one.
#[derive(Debug, Default)]
pub struct PendingOpen(Mutex<Option<PathBuf>>);

impl PendingOpen {
    pub fn request<R: Runtime>(&self, app: &AppHandle<R>, path: PathBuf) {
        app.state::<PathGrants>().grant_open_target(&path);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
        // The UI also checks once on startup, so a missed event is harmless.
        let _ = app.emit(OPEN_REQUESTED, ());
    }

    fn take(&self) -> Option<PathBuf> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// The first path among `args` (program name already removed). Flags such
/// as macOS's `-psn_…` are skipped, `file://` URLs become paths, and
/// relative paths are resolved against `cwd`, the caller's directory.
pub fn path_from_args<I, S>(args: I, cwd: &Path) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    args.into_iter().map(Into::into).find_map(|arg| {
        if arg.is_empty() {
            return None;
        }
        if let Some(text) = arg.to_str() {
            if text.starts_with('-') {
                return None;
            }
            if text.starts_with("file://") {
                return Url::parse(text).ok()?.to_file_path().ok();
            }
        }
        Some(cwd.join(PathBuf::from(arg)))
    })
}

/// Handles a second launch: queue its file and bring the window forward.
pub fn second_instance<R: Runtime>(app: &AppHandle<R>, argv: Vec<String>, cwd: String) {
    if let Some(path) = path_from_args(argv.into_iter().skip(1), Path::new(&cwd)) {
        app.state::<PendingOpen>().request(app, path);
    }
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Takes the waiting open request, if any.
#[tauri::command]
pub fn take_pending_open(pending: State<'_, PendingOpen>) -> Option<String> {
    pending
        .take()
        .map(|path| path.to_string_lossy().into_owned())
}

/// The file to show for `path`: the file itself, or the first image of a
/// folder. `None` when the folder has no image picos can open.
#[tauri::command]
pub async fn resolve_open(
    path: String,
    grants: State<'_, PathGrants>,
) -> Result<Option<String>, CommandError> {
    grants.require_open_target(Path::new(&path))?;
    let target = tauri::async_runtime::spawn_blocking(move || {
        picos_core::folder::open_target(Path::new(&path))
    })
    .await??;
    Ok(target.map(|path| path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn takes_the_first_path_and_skips_flags() {
        let cwd = Path::new("/home/me/photos");
        assert_eq!(
            path_from_args(args(&["-psn_0_12345", "a.jpg", "b.jpg"]), cwd),
            Some(cwd.join("a.jpg"))
        );
        assert_eq!(path_from_args(args(&["--verbose"]), cwd), None);
        assert_eq!(path_from_args(Vec::<String>::new(), cwd), None);
    }

    #[test]
    fn keeps_absolute_paths_as_they_are() {
        let absolute = std::env::temp_dir().join("x.png");
        let arg = absolute.to_string_lossy().into_owned();
        assert_eq!(
            path_from_args(vec![arg], Path::new("/elsewhere")),
            Some(absolute)
        );
    }

    #[test]
    fn converts_file_urls() {
        let path = std::env::temp_dir().join("photo one.jpg");
        let url = Url::from_file_path(&path).unwrap().to_string();
        assert!(url.contains("%20"), "{url}");
        assert_eq!(path_from_args(vec![url], Path::new("/")), Some(path));
    }
}
