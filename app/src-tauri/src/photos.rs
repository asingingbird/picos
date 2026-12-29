//! macOS native Photos Library picker (`PHPickerViewController`, macOS 13+).
//!
//! Selected assets are copied by the picker bridge into a per-pick staging
//! directory under `<profile.cache>/photos-import` so picos's existing
//! file-based viewer, Live Photo pairing, video player, Compare, and Export
//! flows work without requiring Photos Library TCC permissions.

#[cfg(any(target_os = "macos", test))]
use std::io;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::sync::Arc;
#[cfg(any(target_os = "macos", test))]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(any(target_os = "macos", test))]
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{Runtime, State, WebviewWindow};

use crate::commands::CommandError;
use crate::grants::{PathGrants, require_main};

/// Whether the native Photos Library picker can be offered on this system.
pub fn offered() -> bool {
    #[cfg(target_os = "macos")]
    {
        static OFFERED: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(picos_oscodec::photos_picker::available);
        *OFFERED
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Manages temporary staging directories for items imported from Photos.
pub struct PhotosStaging {
    root: PathBuf,
    #[cfg(any(target_os = "macos", test))]
    picking: Arc<AtomicBool>,
    #[cfg(any(target_os = "macos", test))]
    seq: AtomicU64,
}

impl PhotosStaging {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            #[cfg(any(target_os = "macos", test))]
            picking: Arc::new(AtomicBool::new(false)),
            #[cfg(any(target_os = "macos", test))]
            seq: AtomicU64::new(0),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Removes leftover staged imports from previous sessions.
    #[cfg(test)]
    pub fn cleanup_stale(&self) {
        cleanup_stale_root(&self.root);
    }

    /// Creates a unique session directory for one Photos picker invocation,
    /// prefixed with the current PID so startup cleanup never deletes an
    /// active import.
    #[cfg(any(target_os = "macos", test))]
    pub fn new_session_dir(&self) -> io::Result<PathBuf> {
        let pid = std::process::id();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let dir = self.root.join(format!("{pid}-{now_ms}-{seq}"));
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[cfg(any(target_os = "macos", test))]
    fn try_begin(&self) -> Option<PickGuard> {
        self.picking
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| PickGuard(Arc::clone(&self.picking)))
    }
}

/// Removes leftover staged imports under `root` from previous processes,
/// leaving any directories belonging to the current process intact.
pub fn cleanup_stale_root(root: &Path) {
    cleanup_stale_in(root, &format!("{}-", std::process::id()));
}

fn cleanup_stale_in(root: &Path, keep_prefix: &str) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(keep_prefix) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(any(target_os = "macos", test))]
struct PickGuard(Arc<AtomicBool>);

#[cfg(any(target_os = "macos", test))]
impl Drop for PickGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Opens the native macOS Photos picker sheet attached to the main window,
/// copies selected items into a fresh staging directory, grants read access
/// to the staged files and folder, and returns their paths in selection order.
#[tauri::command]
pub async fn dialog_open_photos<R: Runtime>(
    window: WebviewWindow<R>,
    grants: State<'_, PathGrants>,
    staging: State<'_, PhotosStaging>,
) -> Result<Vec<String>, CommandError> {
    require_main(&window)?;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (grants, staging);
        Ok(Vec::new())
    }
    #[cfg(target_os = "macos")]
    {
        if !offered() {
            return Ok(Vec::new());
        }
        let Some(_guard) = staging.try_begin() else {
            return Ok(Vec::new());
        };
        let window_addr = window.ns_window().map_err(CommandError::Task)?.addr();
        let session_dir = staging.new_session_dir()?;
        let (tx, mut rx) = tauri::async_runtime::channel::<Result<Vec<PathBuf>, String>>(1);
        let tx_fallback = tx.clone();
        let dir_for_picker = session_dir.clone();

        let scheduled = window.run_on_main_thread(move || {
            let started =
                picos_oscodec::photos_picker::show(window_addr, &dir_for_picker, move |res| {
                    let _ = tx.try_send(res);
                });
            if !started {
                let _ = tx_fallback.try_send(Ok(Vec::new()));
            }
        });
        if let Err(err) = scheduled {
            let _ = std::fs::remove_dir_all(&session_dir);
            return Err(CommandError::Task(err));
        }

        let outcome = rx.recv().await.unwrap_or_else(|| Ok(Vec::new()));
        match outcome {
            Ok(paths) if paths.is_empty() => {
                let _ = std::fs::remove_dir_all(&session_dir);
                Ok(Vec::new())
            }
            Ok(paths) => {
                grants.grant_read_folder(&session_dir);
                let mut result = Vec::with_capacity(paths.len());
                for path in paths {
                    grants.grant_read_file(&path);
                    result.push(path.to_string_lossy().into_owned());
                }
                Ok(result)
            }
            Err(message) => {
                let _ = std::fs::remove_dir_all(&session_dir);
                Err(CommandError::Io(io::Error::other(message)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_dirs_are_unique_and_stale_cleanup_preserves_current_pid() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("photos-import");
        let staging = PhotosStaging::new(root.clone());

        let first = staging.new_session_dir().unwrap();
        let second = staging.new_session_dir().unwrap();
        assert_ne!(first, second);
        assert!(first.is_dir());
        assert!(second.is_dir());
        assert!(first.starts_with(&root));
        assert!(second.starts_with(&root));
        let pid_prefix = format!("{}-", std::process::id());
        assert!(
            first
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&pid_prefix)
        );

        let stale_dir = root.join("99999999-12345-0");
        let stale_file = root.join("leftover.tmp");
        std::fs::create_dir_all(&stale_dir).unwrap();
        std::fs::write(&stale_file, b"old").unwrap();

        staging.cleanup_stale();
        assert!(!stale_dir.exists());
        assert!(!stale_file.exists());
        assert!(root.is_dir());
        assert!(first.is_dir());
        assert!(second.is_dir());
    }

    #[test]
    fn pick_guard_prevents_overlap_and_releases_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let staging = PhotosStaging::new(dir.path().join("photos-import"));
        let guard = staging.try_begin();
        assert!(guard.is_some());
        assert!(staging.try_begin().is_none());
        drop(guard);
        assert!(staging.try_begin().is_some());
    }
}
