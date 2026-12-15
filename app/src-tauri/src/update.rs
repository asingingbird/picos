//! Updates (DESIGN.md §8.3, §10.4). `update_check` asks the latest
//! release's `latest.json` whether a newer picos is out; `update_install`
//! downloads that release's bundle for this OS, checks its signature against
//! the public key in `tauri.conf.json`, and installs it; `update_cancel`
//! stops the download. `tauri-plugin-updater` does each step in Rust, so the
//! webview needs no network access for updates; a `.deb` or `.rpm` picos
//! installs itself (`package`).

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::async_runtime;
use tauri::ipc::Channel;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub installing: bool,
}

/// Serializes `update_install` and tracks cancellable downloads vs
/// non-cancellable installs.
#[derive(Default)]
pub struct Download(Mutex<DownloadInner>);

#[derive(Default)]
struct DownloadInner {
    next_gen: u64,
    state: DownloadState,
}

#[derive(Default)]
enum DownloadState {
    #[default]
    Idle,
    Downloading {
        generation: u64,
        abort: Option<Box<dyn FnOnce() + Send>>,
    },
    Installing {
        generation: u64,
    },
}

impl Download {
    /// Reserves an update run; rejects overlapping runs while one is already
    /// downloading or installing.
    fn try_begin(&self) -> Result<u64, CommandError> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(inner.state, DownloadState::Idle) {
            return Err(CommandError::Cancelled);
        }
        inner.next_gen = inner.next_gen.wrapping_add(1);
        let generation = inner.next_gen;
        inner.state = DownloadState::Downloading {
            generation,
            abort: None,
        };
        Ok(generation)
    }

    /// Attaches `abort` to `generation`; if that generation was already
    /// cancelled before attaching, invokes `abort` immediately and returns
    /// `false`.
    fn attach_abort(&self, generation: u64, abort: Box<dyn FnOnce() + Send>) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let DownloadState::Downloading {
            generation: active,
            abort: slot,
        } = &mut inner.state
            && *active == generation
        {
            *slot = Some(abort);
            return true;
        }
        drop(inner);
        abort();
        false
    }

    /// Transitions `generation` from `Downloading` to `Installing`. Returns
    /// `false` if it was cancelled before entering the install phase.
    fn begin_install(&self, generation: u64) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(
            inner.state,
            DownloadState::Downloading {
                generation: active,
                ..
            } if active == generation
        ) {
            inner.state = DownloadState::Installing { generation };
            true
        } else {
            false
        }
    }

    /// Resets back to `Idle` when `generation` finishes or unwinds.
    fn finish(&self, generation: u64) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let matches_gen = match inner.state {
            DownloadState::Downloading {
                generation: active, ..
            }
            | DownloadState::Installing { generation: active } => active == generation,
            DownloadState::Idle => false,
        };
        if matches_gen {
            inner.state = DownloadState::Idle;
        }
    }

    /// Aborts the running download; nothing happens once it has entered the
    /// install phase or finished.
    fn cancel(&self) {
        let abort = {
            let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(inner.state, DownloadState::Downloading { .. }) {
                let prev = std::mem::replace(&mut inner.state, DownloadState::Idle);
                match prev {
                    DownloadState::Downloading { abort, .. } => abort,
                    _ => None,
                }
            } else {
                None
            }
        };
        if let Some(abort) = abort {
            abort();
        }
    }
}

struct DownloadGuard<'a> {
    download: &'a Download,
    generation: u64,
}

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        self.download.finish(self.generation);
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
        // The app's folder is not writable, or on Linux the administrator
        // password for a .deb or .rpm was refused (`package`).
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
    if !installable() {
        return Err(CommandError::NoUpdate);
    }
    let generation = download.try_begin()?;
    let _guard = DownloadGuard {
        download: &download,
        generation,
    };

    // Run both `check` (with `CHECK_TIMEOUT`) and `download` (with
    // `DOWNLOAD_TIMEOUT`) inside the abortable task so `update_cancel` stops
    // immediately even during the check phase.
    let app_for_task = app.clone();
    let progress_for_task = on_progress.clone();
    let task = async_runtime::spawn(async move {
        let updater = app_for_task
            .updater_builder()
            .timeout(CHECK_TIMEOUT)
            .build()?;
        // Checked again rather than kept from `update_check`: a release
        // published since is the one to install.
        let mut update = updater.check().await?.ok_or(CommandError::NoUpdate)?;
        update.timeout = Some(DOWNLOAD_TIMEOUT);
        let mut progress = Progress::default();
        let bytes = update
            .download(
                |chunk, total| {
                    progress.done += chunk as u64;
                    progress.total = total.unwrap_or(0);
                    let _ = progress_for_task.send(progress);
                },
                || {},
            )
            .await?;
        Ok::<_, CommandError>((update, bytes, progress))
    });
    let abort = task.inner().abort_handle();
    if !download.attach_abort(generation, Box::new(move || abort.abort())) {
        return Err(CommandError::Cancelled);
    }
    let (update, bytes, final_progress) = match task.await {
        Ok(downloaded) => downloaded?,
        Err(tauri::Error::JoinError(error)) if error.is_cancelled() => {
            return Err(CommandError::Cancelled);
        }
        Err(error) => return Err(error.into()),
    };
    // Too late to cancel from here: an install must not stop halfway.
    if !download.begin_install(generation) {
        return Err(CommandError::Cancelled);
    }
    let _ = on_progress.send(Progress {
        done: final_progress.done,
        total: final_progress.total,
        installing: true,
    });
    async_runtime::spawn_blocking(move || install(&update, bytes)).await??;
    app.restart()
}

/// Installs the downloaded, checked bundle. picos installs a `.deb` or
/// `.rpm` itself (`package`); otherwise the plugin unpacks the archive and
/// replaces the app, or on Windows starts the installer and exits.
fn install(update: &Update, bytes: Vec<u8>) -> Result<(), tauri_plugin_updater::Error> {
    #[cfg(target_os = "linux")]
    if let Some(kind) = package::PackageKind::current() {
        return package::install(&bytes, kind);
    }
    update.install(bytes)
}

/// Stops the download `update_install` is running.
#[tauri::command]
pub fn update_cancel(download: State<'_, Download>) {
    download.cancel();
}

#[cfg(test)]
mod download_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[test]
    fn download_state_serializes_and_protects_install_phase() {
        let download = Download::default();
        let g1 = download.try_begin().unwrap();
        // Overlapping start is rejected.
        assert!(matches!(download.try_begin(), Err(CommandError::Cancelled)));

        let aborted = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&aborted);
        assert!(download.attach_abort(g1, Box::new(move || flag.store(true, Ordering::SeqCst))));
        download.cancel();
        assert!(aborted.load(Ordering::SeqCst));
        assert!(!download.begin_install(g1));

        // After cancel, a new run can begin and enter the non-cancellable install phase.
        let g2 = download.try_begin().unwrap();
        assert!(download.begin_install(g2));
        download.cancel();
        // Still installing, so another run is still rejected until finish.
        assert!(matches!(download.try_begin(), Err(CommandError::Cancelled)));
        download.finish(g2);
        assert!(download.try_begin().is_ok());
    }
}

/// A copy installed from the release's `.deb` or `.rpm` is updated by the
/// package manager, as root. The plugin runs `pkexec dpkg -i` (or `rpm -U`),
/// and when that fails for any reason, a dismissed password dialog
/// included, asks for the password again with zenity or kdialog, then with
/// `sudo` in a terminal, and reports a refusal as a failed install. picos
/// runs `pkexec` once itself, so a refusal shows as one.
#[cfg(target_os = "linux")]
mod package {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, ExitStatus};

    use tauri::utils::config::BundleType;
    use tauri::utils::platform::bundle_type;
    use tauri_plugin_updater::Error;

    #[derive(Clone, Copy, Debug)]
    pub enum PackageKind {
        Deb,
        Rpm,
    }

    impl PackageKind {
        /// The package this copy was installed from, if any: the bundle type
        /// the bundler stamped into the binary, from which the plugin also
        /// picked the bundle it downloaded. An AppImage is stamped as one,
        /// and the plugin replaces it.
        pub fn current() -> Option<Self> {
            match bundle_type()? {
                BundleType::Deb => Some(Self::Deb),
                BundleType::Rpm => Some(Self::Rpm),
                _ => None,
            }
        }

        /// The package manager and its install option, as the plugin runs
        /// them.
        fn command(self) -> [&'static str; 2] {
            match self {
                Self::Deb => ["dpkg", "-i"],
                Self::Rpm => ["rpm", "-U"],
            }
        }

        fn file_name(self) -> &'static str {
            match self {
                Self::Deb => "package.deb",
                Self::Rpm => "package.rpm",
            }
        }

        /// Whether `bytes` begin as this kind of package does, the plugin's
        /// check (`infer`): a bundle of the wrong kind is refused before the
        /// password is asked for.
        fn matches(self, bytes: &[u8]) -> bool {
            match self {
                Self::Deb => bytes.starts_with(b"!<arch>\ndebian-binary"),
                Self::Rpm => bytes.len() > 96 && bytes.starts_with(&[0xED, 0xAB, 0xEE, 0xDB]),
            }
        }
    }

    /// Why `install_package` did not install the package.
    #[derive(Debug)]
    pub enum InstallFailure {
        /// `pkexec` could not be started, as when it is not installed.
        NoPkexec,
        /// `pkexec`, or the package manager it ran, exited with this status.
        Exit(ExitStatus),
    }

    /// The updater error the UI's message comes from (`super::error_kind`).
    impl From<InstallFailure> for Error {
        fn from(failure: InstallFailure) -> Self {
            match failure {
                // pkexec exits with 126 when the password dialog is
                // dismissed and with 127 when the user is not allowed or
                // could not authenticate. Without pkexec picos cannot ask
                // for the password at all.
                InstallFailure::NoPkexec => Self::AuthenticationFailed,
                InstallFailure::Exit(status) if matches!(status.code(), Some(126 | 127)) => {
                    Self::AuthenticationFailed
                }
                // dpkg or rpm failed, or pkexec was killed.
                InstallFailure::Exit(_) => Self::PackageInstallFailed,
            }
        }
    }

    /// Writes the downloaded package as `package.deb` or `package.rpm` into
    /// a new folder only this user can open, installs it, and deletes the
    /// folder.
    pub fn install(bytes: &[u8], kind: PackageKind) -> Result<(), Error> {
        if !kind.matches(bytes) {
            return Err(Error::InvalidUpdaterFormat);
        }
        let folder = tempfile::Builder::new()
            .prefix("picos-update")
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let path = folder.path().join(kind.file_name());
        std::fs::write(&path, bytes)?;
        install_package(&path, kind).map_err(Error::from)
    }

    /// Installs the package at `path` as root, asking for the administrator
    /// password once, in polkit's dialog (`pkexec`).
    pub fn install_package(path: &Path, kind: PackageKind) -> Result<(), InstallFailure> {
        let status = Command::new("pkexec")
            .args(kind.command())
            .arg(path)
            .status()
            .map_err(|_| InstallFailure::NoPkexec)?;
        if status.success() {
            Ok(())
        } else {
            Err(InstallFailure::Exit(status))
        }
    }

    #[cfg(test)]
    mod tests {
        use std::os::unix::process::ExitStatusExt;

        use super::*;
        use crate::update::error_kind;

        /// The `kind` the UI gets for `failure`.
        fn kind(failure: InstallFailure) -> &'static str {
            error_kind(&failure.into())
        }

        /// The status of a process that exited with `code`.
        fn exited(code: i32) -> ExitStatus {
            ExitStatus::from_raw(code << 8)
        }

        #[test]
        fn a_refused_password_is_denied() {
            // The dialog dismissed; the user not allowed, or the password
            // wrong.
            assert_eq!(kind(InstallFailure::Exit(exited(126))), "denied");
            assert_eq!(kind(InstallFailure::Exit(exited(127))), "denied");
            assert_eq!(kind(InstallFailure::NoPkexec), "denied");
        }

        #[test]
        fn a_failed_install_is_an_update_error() {
            // dpkg's and rpm's own failures, and pkexec killed (SIGKILL).
            assert_eq!(kind(InstallFailure::Exit(exited(1))), "update");
            assert_eq!(kind(InstallFailure::Exit(exited(2))), "update");
            assert_eq!(
                kind(InstallFailure::Exit(ExitStatus::from_raw(9))),
                "update"
            );
        }

        #[test]
        fn only_a_package_of_the_right_kind_is_installed() {
            // The start of a package `dpkg-deb --build` wrote.
            let deb =
                b"!<arch>\ndebian-binary   1796992350  0     0     100644  4         `\n2.0\n";
            // An RPM lead (version 3.0, binary) and the start of its header.
            let mut rpm = vec![0xED, 0xAB, 0xEE, 0xDB, 3, 0, 0, 0];
            rpm.resize(96, 0);
            rpm.extend_from_slice(&[0x8E, 0xAD, 0xE8, 0x01]);
            assert!(PackageKind::Deb.matches(deb));
            assert!(PackageKind::Rpm.matches(&rpm));
            assert!(!PackageKind::Deb.matches(&rpm));
            assert!(!PackageKind::Rpm.matches(deb));
            assert_eq!(
                error_kind(&install(&rpm, PackageKind::Deb).unwrap_err()),
                "damaged"
            );
        }
    }
}
