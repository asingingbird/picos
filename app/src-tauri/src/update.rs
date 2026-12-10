//! Updates (DESIGN.md §8.3, §10.4). `update_check` asks the latest
//! release's `latest.json` whether a newer picos is out; `update_install`
//! downloads that release's bundle for this OS, checks its signature against
//! the public key in `tauri.conf.json`, and installs it; `update_cancel`
//! stops the download. `tauri-plugin-updater` does each step in Rust, so the
//! webview needs no network access for updates.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::async_runtime;
use tauri::ipc::Channel;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_updater::UpdaterExt;

use crate::commands::CommandError;

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The plugin times the whole download, not each read, and the bundle can
/// take minutes on a slow line.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// A newer release than the running one.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    /// Without the tag's `v`, e.g. `0.2.0`.
    pub version: String,
    /// Whether picos can install it itself: only a copy installed from one
    /// of the release's bundles can. A build run from the source tree is
    /// shown the release page instead.
    pub installable: bool,
}

/// How far the download is, in bytes; `total` is 0 while unknown.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// Aborts the running download, which `update_cancel` calls.
#[derive(Default)]
pub struct Download(Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl Download {
    /// Remembers `abort` for the running download, aborting one still running.
    fn start(&self, abort: Box<dyn FnOnce() + Send>) {
        let previous = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(abort);
        if let Some(previous) = previous {
            previous();
        }
    }

    /// Aborts the running download; nothing happens once it has finished.
    fn cancel(&self) {
        if let Some(abort) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            abort();
        }
    }
}

/// Whether the running copy came from a bundle the updater can replace.
/// The bundler stamps the bundle type into the binary it packs (`.msi`,
/// `.exe`, `.AppImage`, `.deb`, `.rpm`); a binary built by `cargo` or `tauri
/// dev` carries none. macOS reports every build as an app bundle, and the
/// updater would replace the folder holding a bare binary, so there the
/// binary must be inside a `.app`.
fn installable() -> bool {
    if cfg!(target_os = "macos") {
        std::env::current_exe().is_ok_and(|exe| {
            exe.ancestors()
                .any(|dir| dir.extension().is_some_and(|extension| extension == "app"))
        })
    } else {
        bundle_type().is_some()
    }
}

/// The `kind` the UI gets for an updater error (`CommandError`).
pub fn error_kind(error: &tauri_plugin_updater::Error) -> &'static str {
    use tauri_plugin_updater::Error;
    match error {
        // GitHub could not be reached, or answered with an error.
        Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => "offline",
        // The download does not match its signature, or is not the kind of
        // bundle it should be.
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::InvalidUpdaterFormat
        | Error::BinaryNotFoundInArchive => "damaged",
        // The app's folder is not writable, or on Linux the password prompt
        // for a .deb or .rpm was refused.
        Error::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied => "denied",
        Error::AuthenticationFailed => "denied",
        Error::Io(_) => "io",
        // No bundle for this system in the release, or one that would not
        // install: the release page still has it.
        _ => "update",
    }
}

/// The newest release, if it is newer than the running picos.
#[tauri::command]
pub async fn update_check<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<Available>, CommandError> {
    let updater = app.updater_builder().timeout(CHECK_TIMEOUT).build()?;
    Ok(updater.check().await?.map(|update| Available {
        version: update.version,
        installable: installable(),
    }))
}

/// Downloads the newest release, checks its signature, and installs it,
/// reporting the download's progress. On Windows the installer takes over
/// and picos exits; on macOS and Linux picos restarts into the new version.
/// Fails with `cancelled` if `update_cancel` stops the download first.
#[tauri::command]
pub async fn update_install<R: Runtime>(
    app: AppHandle<R>,
    on_progress: Channel<Progress>,
    download: State<'_, Download>,
) -> Result<(), CommandError> {
    let updater = app.updater_builder().timeout(DOWNLOAD_TIMEOUT).build()?;
    // Checked again rather than kept from `update_check`: a release
    // published since is the one to install.
    let update = updater.check().await?.ok_or(CommandError::NoUpdate)?;
    let task = async_runtime::spawn(async move {
        let mut progress = Progress::default();
        let bytes = update
            .download(
                |chunk, total| {
                    progress.done += chunk as u64;
                    progress.total = total.unwrap_or(0);
                    let _ = on_progress.send(progress);
                },
                || {},
            )
            .await?;
        Ok::<_, tauri_plugin_updater::Error>((update, bytes))
    });
    let abort = task.inner().abort_handle();
    download.start(Box::new(move || abort.abort()));
    let (update, bytes) = match task.await {
        Ok(downloaded) => downloaded?,
        Err(tauri::Error::JoinError(error)) if error.is_cancelled() => {
            return Err(CommandError::Cancelled);
        }
        Err(error) => return Err(error.into()),
    };
    // Too late to cancel from here: an install must not stop halfway.
    download.cancel();
    // Unpacks the archive and replaces the app, or on Windows starts the
    // installer and exits.
    async_runtime::spawn_blocking(move || update.install(bytes)).await??;
    app.restart()
}

/// Stops the download `update_install` is running.
#[tauri::command]
pub fn update_cancel(download: State<'_, Download>) {
    download.cancel();
}
