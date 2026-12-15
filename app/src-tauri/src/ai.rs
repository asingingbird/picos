//! Text recognition in the app (DESIGN.md §6.8, §6.9): what it needs from
//! the model mirror, downloading that once the user agrees, reading the text
//! of the image as it shows, and removing the download again. The models
//! folder and ONNX Runtime are shared with AI upscale (`upscale.rs`).
//!
//! OCR is offered only where the mirror has ONNX Runtime for this OS,
//! processor, and macOS version ([`offered`]); the UI hides it elsewhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use picos_ai::models::{
    Catalog, Feature, ModelError, ONNX_RUNTIME, PICODET_LAYOUT, PP_OCRV6_SMALL, Progress, Status,
    Store,
};
use picos_ai::ocr::{OcrDocument, OcrEngine, OcrModels, OcrOptions};
use picos_ai::runtime;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::profile::Profile;
use crate::qr::shown;
use crate::registry::Registry;

/// Left in the models folder when ONNX Runtime is deleted while loaded: it
/// cannot be unloaded, and Windows cannot delete a library in use, so it is
/// deleted at the next launch instead.
const REMOVE_RUNTIME: &str = ".remove-runtime";

/// Whether OCR can be offered here: the mirror has everything it needs for
/// this OS, processor, and macOS version.
pub fn offered() -> bool {
    static OFFERED: LazyLock<bool> = LazyLock::new(|| Catalog::builtin().offers(Feature::Ocr));
    *OFFERED
}

/// The downloaded models and the engine built from them.
pub struct Ai(Arc<Inner>);

struct Inner {
    store: Arc<Store>,
    /// Per-job cancel flag for the active download; a newer download replaces
    /// it without un-cancelling an older still-unwinding download.
    download_cancel: Mutex<Arc<AtomicBool>>,
    /// Built on first use and kept, since building it loads every model.
    engine: Mutex<Option<Arc<OcrEngine>>>,
    /// Stops the recognition running; a newer one replaces it.
    reading: Mutex<Arc<AtomicBool>>,
}

impl Ai {
    /// The models under `<data dir>/models`, finishing a removal of ONNX
    /// Runtime that had to wait for picos to quit.
    pub fn new(profile: &Profile) -> Self {
        let store = Store::new(profile.data.join("models"));
        let marker = store.root().join(REMOVE_RUNTIME);
        if marker.exists() && store.delete(ONNX_RUNTIME).is_ok() {
            let _ = fs::remove_file(marker);
        }
        Self(Arc::new(Inner {
            store: Arc::new(store),
            download_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            engine: Mutex::default(),
            reading: Mutex::new(Arc::new(AtomicBool::new(false))),
        }))
    }

    /// The models folder, which AI upscale shares.
    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.0.store)
    }
}

impl Inner {
    /// The engine, loading ONNX Runtime and building it the first time.
    fn engine(&self) -> Result<Arc<OcrEngine>, CommandError> {
        let mut engine = self.engine.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(engine) = &*engine {
            return Ok(Arc::clone(engine));
        }
        load_runtime(&self.store)?;
        let package = self.store.installed_files(PP_OCRV6_SMALL)?;
        let layout = self.store.installed_files(PICODET_LAYOUT)?;
        let model = |name| file(&package, PP_OCRV6_SMALL, name).map(Path::to_owned);
        let models = OcrModels {
            det: model("ppocrv6_det.onnx")?,
            rec: model("ppocrv6_rec.onnx")?,
            dict: model("ppocrv6_dict.txt")?,
            korean_rec: Some(model("korean_rec.onnx")?),
            korean_dict: Some(model("korean_dict.txt")?),
            layout: Some(file(&layout, PICODET_LAYOUT, "layout_cdla.onnx")?.to_owned()),
        };
        let built = Arc::new(OcrEngine::new(&models, &OcrOptions::default())?);
        *engine = Some(Arc::clone(&built));
        Ok(built)
    }

    /// A cancel flag for a new recognition, cancelling the one before.
    fn begin_reading(&self) -> Arc<AtomicBool> {
        let fresh = Arc::new(AtomicBool::new(false));
        let mut reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        reading.store(true, Ordering::Relaxed);
        *reading = Arc::clone(&fresh);
        fresh
    }

    /// A fresh cancel flag for a new download, cancelling any older one.
    fn begin_download(&self) -> Arc<AtomicBool> {
        let fresh = Arc::new(AtomicBool::new(false));
        let mut active = self
            .download_cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        active.store(true, Ordering::Relaxed);
        *active = Arc::clone(&fresh);
        fresh
    }

    fn cancel_active_download(&self) {
        self.download_cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store(true, Ordering::Relaxed);
    }

    fn delete(&self) -> Result<(), CommandError> {
        // A running download holds the store until it stops.
        self.cancel_active_download();
        self.engine
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        release_with_delete(&self.store, &[PP_OCRV6_SMALL, PICODET_LAYOUT])
    }
}

/// Loads ONNX Runtime from the models folder, once per process.
pub(crate) fn load_runtime(store: &Store) -> Result<(), CommandError> {
    let library = store.verified_installed_files(ONNX_RUNTIME)?;
    runtime::load(file(&library, ONNX_RUNTIME, runtime_name())?)?;
    Ok(())
}

/// Keeps ONNX Runtime that was waiting to be deleted, since a download
/// wants it again. Called while holding `Store::busy`.
pub(crate) fn keep_runtime(store: &Store) -> std::io::Result<()> {
    match fs::remove_file(store.root().join(REMOVE_RUNTIME)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Deletes `ids` and releases ONNX Runtime atomically under `Store::busy` once
/// no model that runs on it is left on disk: now, or at the next launch when
/// it is loaded.
pub(crate) fn release_with_delete(store: &Store, ids: &[&str]) -> Result<(), CommandError> {
    let marker = store.root().join(REMOVE_RUNTIME);
    store.delete_and_release_runtime(ids, ONNX_RUNTIME, runtime::is_loaded(), &marker)?;
    Ok(())
}

/// The ONNX Runtime library's file name, as Microsoft ships it.
pub(crate) fn runtime_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.1.31.0.dylib"
    } else {
        "libonnxruntime.so.1.31.0"
    }
}

/// The installed file of `id` named `name`.
pub(crate) fn file<'a>(files: &'a [PathBuf], id: &str, name: &str) -> Result<&'a Path, ModelError> {
    files
        .iter()
        .find(|path| path.file_name().is_some_and(|file| file == name))
        .map(PathBuf::as_path)
        .ok_or_else(|| ModelError::NotInstalled { id: id.to_owned() })
}

/// What is on disk of everything OCR needs.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrStatus {
    /// Everything is downloaded and verified.
    pub installed: bool,
    /// Bytes on disk, partial downloads included.
    pub bytes: u64,
    /// Bytes of everything together.
    pub total: u64,
}

#[tauri::command]
pub async fn ocr_status(ai: State<'_, Ai>) -> Result<OcrStatus, CommandError> {
    let mut status = OcrStatus {
        installed: true,
        bytes: 0,
        total: 0,
    };
    for id in Feature::Ocr.artifacts() {
        let (installed, bytes, total) = match ai.0.store.status(id)? {
            Status::Installed { total } => (true, total, total),
            Status::Partial { bytes, total } => (false, bytes, total),
            Status::Missing { total } => (false, 0, total),
        };
        status.installed &= installed;
        status.bytes += bytes;
        status.total += total;
    }
    Ok(status)
}

/// Downloads what OCR needs, resuming what an earlier download left.
/// `on_progress` hears how far it is; [`ocr_cancel_download`] stops it.
#[tauri::command]
pub async fn ocr_download(
    on_progress: Channel<Progress>,
    ai: State<'_, Ai>,
) -> Result<(), CommandError> {
    let ai = Arc::clone(&ai.0);
    let cancel = ai.begin_download();
    tauri::async_runtime::spawn_blocking(move || {
        let report = |progress| {
            let _ = on_progress.send(progress);
        };
        let store = &ai.store;
        store.download_with_prepare(
            Feature::Ocr.artifacts(),
            // ONNX Runtime waiting to be deleted is wanted again.
            || keep_runtime(store),
            report,
            &cancel,
        )
    })
    .await??;
    Ok(())
}

#[tauri::command]
pub fn ocr_cancel_download(ai: State<'_, Ai>) {
    ai.0.cancel_active_download();
}

/// The text in the image `id` as it shows. A newer call, or
/// [`ocr_cancel`], cancels it.
#[tauri::command]
pub async fn ocr_recognize<R: Runtime>(
    id: u64,
    ai: State<'_, Ai>,
    app: AppHandle<R>,
) -> Result<OcrDocument, CommandError> {
    let cancel = ai.0.begin_reading();
    let ai = Arc::clone(&ai.0);
    tauri::async_runtime::spawn_blocking(move || {
        let image = shown(id, &app.state::<Registry>(), &app.state::<Edits>())?;
        let engine = ai.engine()?;
        Ok(engine.recognize(&image, &cancel)?)
    })
    .await?
}

#[tauri::command]
pub fn ocr_cancel(ai: State<'_, Ai>) {
    ai.0.reading
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(true, Ordering::Relaxed);
}

/// Deletes what OCR downloaded, stopping a download that is running.
#[tauri::command]
pub async fn ocr_delete(ai: State<'_, Ai>) -> Result<(), CommandError> {
    let ai = Arc::clone(&ai.0);
    tauri::async_runtime::spawn_blocking(move || ai.delete()).await?
}

#[cfg(test)]
mod tests {
    use super::{Inner, Store};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    fn inner() -> Inner {
        Inner {
            store: Arc::new(Store::new(PathBuf::new())),
            download_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            engine: Mutex::new(None),
            reading: Mutex::new(Arc::new(AtomicBool::new(false))),
        }
    }

    #[test]
    fn a_new_download_cancels_only_the_previous_job() {
        let inner = inner();
        let old = inner.begin_download();
        let current = inner.begin_download();

        assert!(old.load(Ordering::Relaxed));
        assert!(!current.load(Ordering::Relaxed));
        inner.cancel_active_download();
        assert!(current.load(Ordering::Relaxed));
        assert!(old.load(Ordering::Relaxed));
    }

    #[test]
    fn a_new_recognition_cancels_the_previous_job() {
        let inner = inner();
        let old = inner.begin_reading();
        let current = inner.begin_reading();

        assert!(old.load(Ordering::Relaxed));
        assert!(!current.load(Ordering::Relaxed));
    }
}
