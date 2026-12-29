//! Rust-side path provenance grants (DESIGN.md §8.2, review #8).
//!
//! The webview never gains direct read or write access to arbitrary filesystem
//! paths: every path-taking command checks [`PathGrants`], and grants are
//! issued exclusively from OS-authentic or Rust-owned sources:
//!
//! - Native file/folder/save dialogs invoked through [`dialog_open_files`],
//!   [`dialog_open_folder`], and [`dialog_save_file`] (main window only).
//! - OS drag-and-drop events on the main window (`WindowEvent::DragDrop`).
//! - External launches: CLI arguments, second-instance handoff, macOS Open With.
//! - Rust-owned recent-files history (`recent.json`), saved screenshots, and
//!   benchmark fixtures (`PICOS_BENCH_DIR`).
//!
//! Save-file grants are single-use (`take_write`), so a destination chosen once
//! cannot be overwritten repeatedly after the fact. Folder grants are
//! non-recursive and canonicalized, blocking `..` traversal and symlink escape.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use tauri::{Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

use crate::commands::CommandError;
use crate::window::MAIN;

/// Canonicalized lookup key for [`PathGrants`]. Case-folded on Windows and
/// macOS so casing differences between native dialogs and derived UI paths do
/// not cause spurious denials; exact byte-for-byte `OsString` on Linux.
#[cfg(any(windows, target_os = "macos"))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PathKey(String);

#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PathKey(std::ffi::OsString);

impl PathKey {
    fn from_normalized(path: &Path) -> Self {
        #[cfg(any(windows, target_os = "macos"))]
        {
            Self(path.to_string_lossy().to_lowercase())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Self(path.as_os_str().to_os_string())
        }
    }
}

/// Compares two paths using the same normalization and OS case-folding rules as
/// [`PathGrants`].
pub(crate) fn path_key_eq(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        normalize_path(p)
            .map(|norm| PathKey::from_normalized(&norm))
            .unwrap_or_else(|| PathKey::from_normalized(p))
    };
    key(a) == key(b)
}

/// Session-scoped filesystem grants checked by every path-taking command.
#[derive(Clone, Default)]
pub struct PathGrants(Arc<Mutex<Grants>>);

#[derive(Default)]
struct Grants {
    /// Exact files authorized for reading.
    read_files: HashSet<PathKey>,
    /// Folders authorized for non-recursive listing and reading direct child files.
    read_folders: HashSet<PathKey>,
    /// Single-use destination paths authorized by a native Save dialog.
    write_files: HashSet<PathKey>,
    /// Output folders authorized by a native folder picker (e.g. Batch).
    write_folders: HashSet<PathKey>,
}

impl PathGrants {
    /// Authorizes reading `path` and listing/reading direct siblings in its
    /// logical parent folder (so arrow-key browsing, filmstrip, Compare,
    /// Stitch, PDF, and Batch work on the opened folder).
    pub fn grant_read_file(&self, path: &Path) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(norm) = normalize_path(path) {
            inner.read_files.insert(PathKey::from_normalized(&norm));
        }
        if let Some(parent) = path.parent().and_then(normalize_path) {
            inner.read_folders.insert(PathKey::from_normalized(&parent));
        }
    }

    /// Authorizes non-recursive listing of `folder` and reading its direct
    /// child files.
    pub fn grant_read_folder(&self, folder: &Path) {
        if let Some(norm) = normalize_path(folder) {
            let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            inner.read_folders.insert(PathKey::from_normalized(&norm));
        }
    }

    /// Authorizes opening `path`, whether it is a folder or a file.
    pub fn grant_open_target(&self, path: &Path) {
        if path.is_dir() {
            self.grant_read_folder(path);
        } else {
            self.grant_read_file(path);
        }
    }

    /// Authorizes a single write to `path` (from a native Save dialog).
    pub fn grant_write_file(&self, path: &Path) {
        if let Some(norm) = normalize_path(path) {
            let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            inner.write_files.insert(PathKey::from_normalized(&norm));
        }
    }

    /// Authorizes writing outputs into `folder` (from a native folder dialog).
    pub fn grant_write_folder(&self, folder: &Path) {
        if let Some(norm) = normalize_path(folder) {
            let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            inner.write_folders.insert(PathKey::from_normalized(&norm));
        }
    }

    /// Whether reading `path` is authorized: either the canonical file itself
    /// was granted or its canonical parent directory was granted.
    pub fn require_read(&self, path: &Path) -> Result<(), CommandError> {
        let Some(norm) = normalize_path(path) else {
            return Err(CommandError::PathNotGranted);
        };
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.allows_read(&norm) {
            Ok(())
        } else {
            Err(CommandError::PathNotGranted)
        }
    }

    /// Whether every path in `paths` is authorized for reading.
    pub fn require_read_all(&self, paths: &[PathBuf]) -> Result<(), CommandError> {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for path in paths {
            let Some(norm) = normalize_path(path) else {
                return Err(CommandError::PathNotGranted);
            };
            if !inner.allows_read(&norm) {
                return Err(CommandError::PathNotGranted);
            }
        }
        Ok(())
    }

    /// Whether `list_folder(path)` is authorized: `path` itself when it is a
    /// directory, or `path` / its parent directory when it is a file (including
    /// a file that was just trashed so the viewer can refresh its folder).
    pub fn require_list_folder(&self, path: &Path) -> Result<(), CommandError> {
        let Some(norm) = normalize_path(path) else {
            return Err(CommandError::PathNotGranted);
        };
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let allowed = if norm.is_dir() {
            inner
                .read_folders
                .contains(&PathKey::from_normalized(&norm))
        } else {
            inner.allows_read(&norm)
        };
        if allowed {
            Ok(())
        } else {
            Err(CommandError::PathNotGranted)
        }
    }

    /// Whether `resolve_open(path)` is authorized (either a granted file or a
    /// granted folder).
    pub fn require_open_target(&self, path: &Path) -> Result<(), CommandError> {
        self.require_list_folder(path)
    }

    /// Consumes a single-use write grant for `path`.
    ///
    /// End-to-end test builds (`--features e2e`) also permit writes inside
    /// `std::env::temp_dir()` so WebDriver specs that invoke `export_image`
    /// headlessly without a native OS dialog can run.
    pub fn take_write(&self, path: &Path) -> Result<(), CommandError> {
        let Some(norm) = normalize_path(path) else {
            return Err(CommandError::PathNotGranted);
        };
        let removed = {
            let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            inner.write_files.remove(&PathKey::from_normalized(&norm))
        };
        if removed {
            return Ok(());
        }
        #[cfg(feature = "e2e")]
        if let Some(temp) = normalize_path(&std::env::temp_dir())
            && norm.starts_with(&temp)
            && norm != temp
        {
            return Ok(());
        }
        Err(CommandError::PathNotGranted)
    }

    /// Whether `folder` was authorized as a write output directory.
    pub fn require_write_folder(&self, folder: &Path) -> Result<(), CommandError> {
        let Some(norm) = normalize_path(folder) else {
            return Err(CommandError::PathNotGranted);
        };
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if inner
            .write_folders
            .contains(&PathKey::from_normalized(&norm))
        {
            Ok(())
        } else {
            Err(CommandError::PathNotGranted)
        }
    }
}

impl Grants {
    fn allows_read(&self, norm: &Path) -> bool {
        if self.read_files.contains(&PathKey::from_normalized(norm)) {
            return true;
        }
        norm.parent().is_some_and(|parent| {
            self.read_folders
                .contains(&PathKey::from_normalized(parent))
        })
    }
}

/// Canonicalizes `path`, or when its leaf does not yet exist (e.g. a Save
/// dialog target or a just-deleted file), canonicalizes its deepest existing
/// ancestor and appends the remaining normal components.
///
/// Rejects empty paths, dangling symlinks, relative non-existent paths, and
/// any non-existent path containing `..` components.
fn normalize_path(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    if std::fs::symlink_metadata(path).is_ok() {
        // Rejects dangling symlinks (`canonicalize` returns `Err`) and
        // resolves real symlinks so a link inside a granted folder cannot
        // point outside it.
        return std::fs::canonicalize(path).ok().map(strip_verbatim);
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }
    let mut current = path;
    let mut tail = Vec::new();
    while std::fs::symlink_metadata(current).is_err() {
        let name = current.file_name()?;
        tail.push(name.to_os_string());
        current = current.parent()?;
    }
    let mut base = strip_verbatim(std::fs::canonicalize(current).ok()?);
    for part in tail.into_iter().rev() {
        base.push(part);
    }
    Some(base)
}

#[cfg(windows)]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

#[cfg(not(windows))]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    path
}

/// A file-type filter for native Open and Save dialogs.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

pub(crate) fn require_main<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), CommandError> {
    if window.label() == MAIN {
        Ok(())
    } else {
        Err(CommandError::PathNotGranted)
    }
}

fn apply_filters<R: Runtime>(
    mut dialog: FileDialogBuilder<R>,
    filters: &[DialogFilter],
) -> FileDialogBuilder<R> {
    for filter in filters {
        let extensions: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(&filter.name, &extensions);
    }
    dialog
}

fn apply_open_default<R: Runtime>(
    dialog: FileDialogBuilder<R>,
    default_path: Option<&str>,
) -> FileDialogBuilder<R> {
    let Some(raw) = default_path.filter(|value| !value.is_empty()) else {
        return dialog;
    };
    let path = Path::new(raw);
    if path.is_dir() {
        dialog.set_directory(path)
    } else if let Some(parent) = path.parent().filter(|parent| parent.is_dir()) {
        dialog.set_directory(parent)
    } else {
        dialog
    }
}

fn apply_save_default<R: Runtime>(
    mut dialog: FileDialogBuilder<R>,
    default_path: Option<&str>,
) -> FileDialogBuilder<R> {
    let Some(raw) = default_path.filter(|value| !value.is_empty()) else {
        return dialog;
    };
    let path = Path::new(raw);
    if path.is_dir() {
        return dialog.set_directory(path);
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir())
    {
        dialog = dialog.set_directory(parent);
    }
    if let Some(name) = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
    {
        dialog = dialog.set_file_name(name);
    }
    dialog
}

fn into_path_string(file: FilePath) -> Option<(PathBuf, String)> {
    let path = file.into_path().ok()?;
    let display = path.to_string_lossy().into_owned();
    Some((path, display))
}

/// Shows a native Open File dialog attached to the main window and grants read
/// access (plus sibling folder listing) to every file the user picks.
#[tauri::command]
pub async fn dialog_open_files<R: Runtime>(
    window: WebviewWindow<R>,
    grants: State<'_, PathGrants>,
    multiple: bool,
    default_path: Option<String>,
    filters: Vec<DialogFilter>,
    title: Option<String>,
) -> Result<Vec<String>, CommandError> {
    require_main(&window)?;
    let mut dialog = window.app_handle().dialog().file().set_parent(&window);
    if let Some(title) = title.as_deref().filter(|value| !value.is_empty()) {
        dialog = dialog.set_title(title);
    }
    dialog = apply_open_default(dialog, default_path.as_deref());
    dialog = apply_filters(dialog, &filters);

    let (tx, mut rx) = tauri::async_runtime::channel::<Vec<FilePath>>(1);
    if multiple {
        dialog.pick_files(move |picked| {
            let _ = tx.try_send(picked.unwrap_or_default());
        });
    } else {
        dialog.pick_file(move |picked| {
            let _ = tx.try_send(picked.into_iter().collect());
        });
    }
    let picked = rx.recv().await.unwrap_or_default();
    let mut results = Vec::with_capacity(picked.len());
    for file in picked {
        if let Some((path, display)) = into_path_string(file) {
            grants.grant_read_file(&path);
            results.push(display);
        }
    }
    Ok(results)
}

/// Shows a native Open Folder dialog attached to the main window and grants
/// the picked folder for reading (and writing when `for_write` is true).
#[tauri::command]
pub async fn dialog_open_folder<R: Runtime>(
    window: WebviewWindow<R>,
    grants: State<'_, PathGrants>,
    default_path: Option<String>,
    title: Option<String>,
    for_write: bool,
) -> Result<Option<String>, CommandError> {
    require_main(&window)?;
    let mut dialog = window.app_handle().dialog().file().set_parent(&window);
    if let Some(title) = title.as_deref().filter(|value| !value.is_empty()) {
        dialog = dialog.set_title(title);
    }
    dialog = apply_open_default(dialog, default_path.as_deref());

    let (tx, mut rx) = tauri::async_runtime::channel::<Option<FilePath>>(1);
    dialog.pick_folder(move |picked| {
        let _ = tx.try_send(picked);
    });
    let Some(file) = rx.recv().await.flatten() else {
        return Ok(None);
    };
    let Some((path, display)) = into_path_string(file) else {
        return Ok(None);
    };
    grants.grant_read_folder(&path);
    if for_write {
        grants.grant_write_folder(&path);
    }
    Ok(Some(display))
}

/// Shows a native Save File dialog attached to the main window and grants a
/// single-use write authorization for the chosen destination.
#[tauri::command]
pub async fn dialog_save_file<R: Runtime>(
    window: WebviewWindow<R>,
    grants: State<'_, PathGrants>,
    default_path: Option<String>,
    filters: Vec<DialogFilter>,
    title: Option<String>,
) -> Result<Option<String>, CommandError> {
    require_main(&window)?;
    let mut dialog = window.app_handle().dialog().file().set_parent(&window);
    if let Some(title) = title.as_deref().filter(|value| !value.is_empty()) {
        dialog = dialog.set_title(title);
    }
    dialog = apply_save_default(dialog, default_path.as_deref());
    dialog = apply_filters(dialog, &filters);

    let (tx, mut rx) = tauri::async_runtime::channel::<Option<FilePath>>(1);
    dialog.save_file(move |picked| {
        let _ = tx.try_send(picked);
    });
    let Some(file) = rx.recv().await.flatten() else {
        return Ok(None);
    };
    let Some((path, display)) = into_path_string(file) else {
        return Ok(None);
    };
    grants.grant_write_file(&path);
    Ok(Some(display))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denies_ungranted_reads_lists_and_writes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("photo.png");
        std::fs::write(&file, b"png").unwrap();

        let grants = PathGrants::default();
        assert!(matches!(
            grants.require_read(&file),
            Err(CommandError::PathNotGranted)
        ));
        assert!(matches!(
            grants.require_list_folder(dir.path()),
            Err(CommandError::PathNotGranted)
        ));
        assert!(matches!(
            grants.require_write_folder(dir.path()),
            Err(CommandError::PathNotGranted)
        ));
        // Unless `e2e` feature allows `temp_dir()`, writes are denied too.
        #[cfg(not(feature = "e2e"))]
        assert!(matches!(
            grants.take_write(&file),
            Err(CommandError::PathNotGranted)
        ));
    }

    #[test]
    fn file_grant_allows_siblings_but_not_nested_or_parent_directories() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("photos");
        let nested = folder.join("private");
        std::fs::create_dir_all(&nested).unwrap();

        let opened = folder.join("a.png");
        let sibling = folder.join("b.png");
        let nested_file = nested.join("secret.png");
        let outside_file = root.path().join("outside.png");
        for path in [&opened, &sibling, &nested_file, &outside_file] {
            std::fs::write(path, b"img").unwrap();
        }

        let grants = PathGrants::default();
        grants.grant_read_file(&opened);

        assert!(grants.require_read(&opened).is_ok());
        assert!(grants.require_read(&sibling).is_ok());
        assert!(grants.require_list_folder(&folder).is_ok());
        assert!(grants.require_list_folder(&opened).is_ok());

        // Non-recursive: subdirectories and parent directories stay denied.
        assert!(grants.require_read(&nested_file).is_err());
        assert!(grants.require_list_folder(&nested).is_err());
        assert!(grants.require_read(&outside_file).is_err());
        assert!(grants.require_list_folder(root.path()).is_err());
    }

    #[test]
    fn write_file_grants_are_single_use_and_block_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("export.png");
        let grants = PathGrants::default();
        grants.grant_write_file(&out);

        assert!(grants.take_write(&out).is_ok());
        #[cfg(not(feature = "e2e"))]
        assert!(grants.take_write(&out).is_err());

        // Parent traversal in a non-existent path is rejected.
        let traversal = dir.path().join("missing").join("..").join("export.png");
        grants.grant_write_file(&out);
        assert!(grants.take_write(&traversal).is_err());
    }

    #[test]
    fn deleted_file_in_granted_folder_still_allows_list_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trashed.png");
        std::fs::write(&file, b"img").unwrap();

        let grants = PathGrants::default();
        grants.grant_read_file(&file);
        std::fs::remove_file(&file).unwrap();

        assert!(grants.require_list_folder(&file).is_ok());
    }

    #[test]
    fn write_folder_grant_is_reusable_and_strict() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("out");
        let other = root.path().join("other");
        std::fs::create_dir_all(&chosen).unwrap();
        std::fs::create_dir_all(&other).unwrap();

        let grants = PathGrants::default();
        grants.grant_write_folder(&chosen);

        assert!(grants.require_write_folder(&chosen).is_ok());
        assert!(grants.require_write_folder(&chosen).is_ok());
        assert!(grants.require_write_folder(&other).is_err());
    }
}
