//! AI upscale in the app (DESIGN.md §6.8): each model's download, from the
//! model mirror once the user agrees, and upscaling the image as it shows
//! into a new PNG file. The result is not an edit step: running a model
//! again after every later edit would be far too slow.
//!
//! AI upscale shares the models folder and ONNX Runtime with OCR (`ai.rs`),
//! and is offered only where OCR is ([`offered`]).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use picos_ai::models::{Catalog, Feature, ONNX_RUNTIME, Progress, Status, Store};
use picos_ai::upscale::{self, Scale, UpscaleError, UpscaleModel, UpscaleOptions, Upscaler};
use picos_core::export;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::ai::{self, Ai};
use crate::commands::CommandError;
use crate::edits::Edits;
use crate::grants::PathGrants;
use crate::registry::Registry;

/// Whether AI upscale can be offered here: the mirror has ONNX Runtime
/// and both models for this OS, processor, and macOS version.
pub fn offered() -> bool {
    static OFFERED: LazyLock<bool> = LazyLock::new(|| Catalog::builtin().offers(Feature::Upscale));
    *OFFERED
}

/// The models, loaded on first use and kept, and the running work.
pub struct Upscale(Arc<Inner>);

struct Inner {
    store: Arc<Store>,
    /// Per-job cancel flag for the active download; a newer download replaces
    /// it without un-cancelling an older still-unwinding download.
    download_cancel: Mutex<Arc<AtomicBool>>,
    /// Each model's session, created the first time it runs.
    upscalers: Mutex<HashMap<UpscaleModel, Arc<Upscaler>>>,
    /// Stops the upscale running; a newer one replaces it.
    running: Mutex<Arc<AtomicBool>>,
}

impl Upscale {
    pub fn new(ai: &Ai) -> Self {
        Self(Arc::new(Inner {
            store: ai.store(),
            download_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            upscalers: Mutex::default(),
            running: Mutex::new(Arc::new(AtomicBool::new(false))),
        }))
    }
}

impl Inner {
    /// `model`'s upscaler, loading ONNX Runtime and the model the first time.
    fn upscaler(&self, model: UpscaleModel) -> Result<Arc<Upscaler>, CommandError> {
        let mut upscalers = self
            .upscalers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(upscaler) = upscalers.get(&model) {
            return Ok(Arc::clone(upscaler));
        }
        ai::load_runtime(&self.store)?;
        let files = self.store.installed_files(model.artifact())?;
        let path = ai::file(&files, model.artifact(), model.file_name())?;
        let upscaler = Arc::new(Upscaler::new(path, &UpscaleOptions::default())?);
        upscalers.insert(model, Arc::clone(&upscaler));
        Ok(upscaler)
    }

    /// A cancel flag for a new upscale, cancelling the one before.
    fn begin(&self) -> Arc<AtomicBool> {
        let fresh = Arc::new(AtomicBool::new(false));
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.store(true, Ordering::Relaxed);
        *running = Arc::clone(&fresh);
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
}

/// What is on disk of one model and the runtime it needs.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleModelStatus {
    pub model: UpscaleModel,
    /// The model and ONNX Runtime are downloaded and verified.
    pub installed: bool,
    /// The model's own size in bytes, as Settings lists it.
    pub size: u64,
    /// Bytes a download still fetches: what is missing of the model and of
    /// ONNX Runtime.
    pub remaining: u64,
}

/// `(installed, bytes on disk, total bytes)` of an artifact.
fn on_disk(store: &Store, id: &str) -> Result<(bool, u64, u64), CommandError> {
    Ok(match store.status(id)? {
        Status::Installed { total } => (true, total, total),
        Status::Partial { bytes, total } => (false, bytes, total),
        Status::Missing { total } => (false, 0, total),
    })
}

#[tauri::command]
pub async fn upscale_status(
    upscale: State<'_, Upscale>,
) -> Result<Vec<UpscaleModelStatus>, CommandError> {
    let store = &upscale.0.store;
    let (runtime_installed, runtime_bytes, runtime_total) = on_disk(store, ONNX_RUNTIME)?;
    UpscaleModel::ALL
        .into_iter()
        .map(|model| {
            let (model_installed, bytes, total) = on_disk(store, model.artifact())?;
            let remaining =
                total.saturating_sub(bytes) + runtime_total.saturating_sub(runtime_bytes);
            Ok(UpscaleModelStatus {
                model,
                installed: model_installed && runtime_installed,
                size: total,
                remaining,
            })
        })
        .collect()
}

/// Downloads `model` and ONNX Runtime, resuming what an earlier download
/// left. `on_progress` hears how far it is; [`upscale_cancel_download`]
/// stops it.
#[tauri::command]
pub async fn upscale_download(
    model: UpscaleModel,
    on_progress: Channel<Progress>,
    upscale: State<'_, Upscale>,
) -> Result<(), CommandError> {
    let upscale = Arc::clone(&upscale.0);
    let cancel = upscale.begin_download();
    tauri::async_runtime::spawn_blocking(move || {
        let report = |progress| {
            let _ = on_progress.send(progress);
        };
        let store = &upscale.store;
        store.download_with_prepare(
            &[ONNX_RUNTIME, model.artifact()],
            // ONNX Runtime waiting to be deleted is wanted again.
            || ai::keep_runtime(store),
            report,
            &cancel,
        )
    })
    .await??;
    Ok(())
}

#[tauri::command]
pub fn upscale_cancel_download(upscale: State<'_, Upscale>) {
    upscale.0.cancel_active_download();
}

/// Deletes `model`, and ONNX Runtime with it when nothing else uses it.
#[tauri::command]
pub async fn upscale_delete(
    model: UpscaleModel,
    upscale: State<'_, Upscale>,
) -> Result<(), CommandError> {
    let upscale = Arc::clone(&upscale.0);
    tauri::async_runtime::spawn_blocking(move || {
        // A running download holds the store until it stops.
        upscale.cancel_active_download();
        upscale
            .upscalers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&model);
        ai::release_with_delete(&upscale.store, &[model.artifact()])
    })
    .await?
}

/// Upscales the image `id` as it shows, edits included, by `scale` with
/// `model`, and writes it to `path` as PNG with the image's color profile.
/// `on_progress` hears the tiles done. A newer call, or [`upscale_cancel`],
/// stops it before anything is written, the PNG's encoding included.
#[tauri::command]
pub async fn upscale_run<R: Runtime>(
    id: u64,
    model: UpscaleModel,
    scale: Scale,
    path: PathBuf,
    on_progress: Channel<upscale::Progress>,
    upscale: State<'_, Upscale>,
    app: AppHandle<R>,
) -> Result<(), CommandError> {
    let entry = app
        .state::<Registry>()
        .get(id)
        .ok_or(CommandError::UnknownImage(id))?;
    app.state::<PathGrants>().take_write(&path)?;
    let cancel = upscale.0.begin();
    let upscale = Arc::clone(&upscale.0);
    let written = path.clone();
    let app_for_task = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let decoded = app_for_task.state::<Edits>().decode(&entry)?;
        let upscaler = upscale.upscaler(model)?;
        let report = |progress| {
            let _ = on_progress.send(progress);
        };
        let image = upscaler.upscale(&decoded.image, scale, report, &cancel)?;
        // Encoding an 8× result takes seconds; it stops between rows too.
        let bytes = export::encode_png_unless(&image, decoded.icc_profile.as_deref(), &cancel)?
            .ok_or(UpscaleError::Cancelled)?;
        drop(image);
        crate::export::write_image_file(&path, &bytes)?;
        Ok::<(), CommandError>(())
    })
    .await??;
    app.state::<PathGrants>().grant_read_file(&written);
    Ok(())
}

#[tauri::command]
pub fn upscale_cancel(upscale: State<'_, Upscale>) {
    upscale
        .0
        .running
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::{HashMap, Inner, Store};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    fn inner() -> Inner {
        Inner {
            store: Arc::new(Store::new(PathBuf::new())),
            download_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            upscalers: Mutex::new(HashMap::new()),
            running: Mutex::new(Arc::new(AtomicBool::new(false))),
        }
    }

    #[test]
    fn a_new_upscale_cancels_the_previous_job() {
        let inner = inner();
        let old = inner.begin();
        let current = inner.begin();

        assert!(old.load(Ordering::Relaxed));
        assert!(!current.load(Ordering::Relaxed));
    }

    #[test]
    fn a_new_download_does_not_revive_a_cancelling_job() {
        let inner = inner();
        let old = inner.begin_download();
        let current = inner.begin_download();

        assert!(old.load(Ordering::Relaxed));
        assert!(!current.load(Ordering::Relaxed));
        inner.cancel_active_download();
        assert!(old.load(Ordering::Relaxed));
        assert!(current.load(Ordering::Relaxed));
    }
}
