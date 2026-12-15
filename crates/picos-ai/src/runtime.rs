//! ONNX Runtime (DESIGN.md §6.8), loaded once per process from the library
//! the mirror delivered.
//!
//! `ort` is built with `load-dynamic`: nothing of ONNX Runtime is linked into
//! picos. [`load`] opens the library at the path the model store installed it
//! to and builds the one environment every session of the process is created
//! in (OCR now, AI upscale later). The library cannot be unloaded or swapped
//! while the process runs, so a second call naming another file is an error
//! rather than a silent no-op.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use ort::environment::Environment;

/// Why ONNX Runtime could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    /// The library file could not be opened, or it is not an ONNX Runtime
    /// that `ort` supports (older than 1.31, or not ONNX Runtime at all).
    #[error("could not load ONNX Runtime from {}: {source}", path.display())]
    Library {
        path: PathBuf,
        #[source]
        source: ort::LoadDynamicError,
    },
    /// The library loaded but would not create its environment.
    #[error("ONNX Runtime could not create its environment: {0}")]
    Environment(#[source] ort::Error),
    /// The library path was relative, which would allow OS library search-path hijacking.
    #[error("ONNX Runtime library path must be absolute: {}", .0.display())]
    RelativePath(PathBuf),
    /// Another library is already loaded in this process.
    #[error(
        "ONNX Runtime is already loaded from {}; it cannot be replaced by {} without restarting",
        loaded.display(),
        requested.display()
    )]
    AlreadyLoaded { loaded: PathBuf, requested: PathBuf },
}

/// The process's ONNX Runtime: the library once it is open, and the
/// environment once it is built. They are separate because `ort` keeps a
/// library it opened even when building the environment then fails.
struct State {
    library: Option<PathBuf>,
    environment: Option<Environment>,
}

static STATE: Mutex<State> = Mutex::new(State {
    library: None,
    environment: None,
});

/// Loads ONNX Runtime from `library` (`onnxruntime.dll`,
/// `libonnxruntime.so.1.31.0` or `libonnxruntime.1.31.0.dylib`) and builds the
/// process's environment, with ONNX Runtime's telemetry turned off (Microsoft's
/// builds enable it by default; DESIGN.md §8.3).
///
/// Calling it again with the same path is Ok and does nothing; naming another
/// file after one loaded is [`RuntimeError::AlreadyLoaded`]. Paths compare as
/// given, component by component.
pub fn load(library: &Path) -> Result<(), RuntimeError> {
    if !library.is_absolute() {
        return Err(RuntimeError::RelativePath(library.to_path_buf()));
    }
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    match &state.library {
        Some(loaded) if loaded != library => {
            return Err(RuntimeError::AlreadyLoaded {
                loaded: loaded.clone(),
                requested: library.to_path_buf(),
            });
        }
        Some(_) if state.environment.is_some() => return Ok(()),
        _ => {}
    }
    let builder = ort::init_from(library).map_err(|source| RuntimeError::Library {
        path: library.to_path_buf(),
        source,
    })?;
    state.library = Some(library.to_path_buf());
    let environment = builder
        .with_name("picos")
        .with_telemetry(false)
        .build()
        .map_err(RuntimeError::Environment)?;
    state.environment = Some(environment);
    Ok(())
}

/// Whether [`load`] has succeeded in this process.
pub fn is_loaded() -> bool {
    STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .environment
        .is_some()
}

/// The environment sessions are created in, once [`load`] has succeeded.
pub(crate) fn environment() -> Option<Environment> {
    STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .environment
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The process-wide state makes these one test: a failed load must leave
    // nothing behind, so a later call may still name another file.
    #[test]
    fn a_missing_library_is_an_error_and_loads_nothing() {
        let base = std::env::temp_dir().join("picos-no-such-dir");
        let missing = base.join("onnxruntime-missing.dll");
        assert!(matches!(load(&missing), Err(RuntimeError::Library { .. })));
        assert!(!is_loaded());
        assert!(environment().is_none());
        let other = base.join("another-missing.dll");
        assert!(matches!(load(&other), Err(RuntimeError::Library { .. })));
        // Relative paths are rejected up front to prevent DLL search-order hijacking.
        assert!(matches!(
            load(Path::new("onnxruntime.dll")),
            Err(RuntimeError::RelativePath(_))
        ));
    }
}
