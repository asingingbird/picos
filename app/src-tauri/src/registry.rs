//! Opaque IDs for the files the user opened.
//!
//! The `picos://` protocol serves only IDs registered here, so the webview
//! can never request an arbitrary path (DESIGN.md §8.2).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use picos_core::ImageInfo;

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub info: ImageInfo,
}

/// One version of one file. A file that changes on disk gets a new ID, so
/// renditions cached under the old ID can never be served for it.
#[derive(Debug, PartialEq, Eq, Hash)]
struct FileVersion {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
}

#[derive(Debug, Default)]
pub struct Registry {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    last_id: u64,
    ids: HashMap<FileVersion, u64>,
    entries: HashMap<u64, Entry>,
}

impl Registry {
    /// Returns the ID for this version of `path`, registering it if needed.
    pub fn register(&self, path: &Path, info: ImageInfo, modified: Option<SystemTime>) -> u64 {
        let mut inner = self.lock();
        let version = FileVersion {
            path: path.to_owned(),
            modified,
            size: info.file_size,
        };
        if let Some(&id) = inner.ids.get(&version) {
            return id;
        }
        inner.last_id += 1;
        let id = inner.last_id;
        inner.ids.insert(version, id);
        inner.entries.insert(
            id,
            Entry {
                path: path.to_owned(),
                info,
            },
        );
        id
    }

    pub fn get(&self, id: u64) -> Option<Entry> {
        self.lock().entries.get(&id).cloned()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // The map stays consistent even if a holder panicked mid-read.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use picos_core::ImageFormat;

    use super::*;

    fn info(file_size: u64) -> ImageInfo {
        ImageInfo {
            format: ImageFormat::Png,
            width: 1,
            height: 1,
            orientation: 1,
            file_size,
            animated: false,
            icc_profile: false,
        }
    }

    #[test]
    fn same_file_version_keeps_its_id() {
        let registry = Registry::default();
        let when = Some(SystemTime::UNIX_EPOCH);
        let a = registry.register(Path::new("a.png"), info(10), when);
        assert_eq!(registry.register(Path::new("a.png"), info(10), when), a);
        assert_eq!(registry.get(a).unwrap().path, Path::new("a.png"));
    }

    #[test]
    fn changed_file_gets_a_new_id() {
        let registry = Registry::default();
        let before = Some(SystemTime::UNIX_EPOCH);
        let after = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
        let a = registry.register(Path::new("a.png"), info(10), before);
        assert_ne!(registry.register(Path::new("a.png"), info(10), after), a);
        assert_ne!(registry.register(Path::new("a.png"), info(11), before), a);
    }

    #[test]
    fn unknown_ids_resolve_to_nothing() {
        let registry = Registry::default();
        assert!(registry.get(1).is_none());
    }
}
