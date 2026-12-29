//! Opaque IDs for the files the user opened, and for the edited versions
//! of them the edit mode shows.
//!
//! The `picos://` protocol serves only IDs registered here, so the webview
//! can never request an arbitrary path (DESIGN.md §8.2).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::SystemTime;

use picos_core::edit::Op;
use picos_core::{ImageInfo, MotionSource};

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// What the entry shows: for an edited version, its size after the
    /// edits.
    pub info: ImageInfo,
    /// The ID of the file as it is: this entry's own, or the one an edited
    /// version was made from.
    pub source: u64,
    /// Edits applied to the file, oldest first; empty for the file as it is.
    pub ops: Arc<[Op]>,
    /// True for transient `edit_preview` entries (uncached and evicted as newer
    /// preview frames arrive); false for files and committed edit states.
    pub is_preview: bool,
    /// Paired Live Photo or embedded Motion Photo video clip, if any.
    pub motion: Option<MotionSource>,
}

impl Entry {
    /// Whether the webview may show the file itself: nothing is edited, and
    /// the webview shows the file as it should look.
    pub fn shows_original(&self) -> bool {
        self.ops.is_empty() && self.info.webview_native()
    }
}

/// One version of one file. A file that changes on disk (or whose paired
/// Live Photo sidecar changes) gets a new ID, so renditions cached under the
/// old ID can never be served for it.
#[derive(Debug, PartialEq, Eq, Hash)]
struct FileVersion {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
    motion_key: Option<(u64, Option<SystemTime>)>,
}

#[derive(Debug, Default)]
pub struct Registry {
    inner: Mutex<Inner>,
    /// Coordinates `serve_video` file reads against `save_video` in-place renames
    /// (prevents Windows `ERROR_ACCESS_DENIED` sharing violations and stale reads).
    video_io: RwLock<()>,
}

#[derive(Debug, Default)]
struct Inner {
    last_id: u64,
    ids: HashMap<FileVersion, u64>,
    entries: HashMap<u64, Entry>,
}

impl Registry {
    /// Returns the ID for this version of `path`, registering it if needed.
    pub fn register(
        &self,
        path: &Path,
        info: ImageInfo,
        modified: Option<SystemTime>,
        motion: Option<MotionSource>,
    ) -> u64 {
        let motion_key = motion.as_ref().map(|source| {
            let sidecar_modified = source
                .sidecar_path()
                .and_then(|sidecar| std::fs::metadata(sidecar).and_then(|m| m.modified()).ok());
            (source.size(), sidecar_modified)
        });
        let mut inner = self.lock();
        let version = FileVersion {
            path: path.to_owned(),
            modified,
            size: info.file_size,
            motion_key,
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
                source: id,
                ops: Arc::new([]),
                is_preview: false,
                motion,
            },
        );
        id
    }

    /// Registers a new ID for `source` with `ops` applied, which turn it
    /// into an image of `width` × `height`. Each call gets a new ID, so
    /// renditions cached for one set of edits are never served for another.
    pub fn register_edit(&self, source: &Entry, ops: Arc<[Op]>, size: (u32, u32)) -> u64 {
        self.insert_edit(source, ops, size, false)
    }

    /// Registers a transient `edit_preview` entry so `Edits::is_preview` never
    /// confuses committed edits with live previews and old previews can be evicted.
    pub fn register_preview(&self, source: &Entry, ops: Arc<[Op]>, size: (u32, u32)) -> u64 {
        self.insert_edit(source, ops, size, true)
    }

    fn insert_edit(
        &self,
        source: &Entry,
        ops: Arc<[Op]>,
        (width, height): (u32, u32),
        is_preview: bool,
    ) -> u64 {
        let mut inner = self.lock();
        inner.last_id += 1;
        let id = inner.last_id;
        let info = ImageInfo {
            width,
            height,
            // The edits work on upright pixels, and keep no animation, motion clip, or video metadata.
            orientation: 1,
            animated: false,
            motion: None,
            video: None,
            ..source.info.clone()
        };
        inner.entries.insert(
            id,
            Entry {
                path: source.path.clone(),
                info,
                source: source.source,
                ops,
                is_preview,
                motion: None,
            },
        );
        id
    }

    /// Acquires a shared guard held while `serve_video` reads a video file.
    pub fn read_video_guard(&self) -> RwLockReadGuard<'_, ()> {
        self.video_io.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Acquires an exclusive guard held while `save_video` invalidates and replaces a video file.
    pub fn write_video_guard(&self) -> RwLockWriteGuard<'_, ()> {
        self.video_io
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops cached file-version mappings for `path` so a subsequent open
    /// always mints a fresh ID even when an in-place save preserves file size
    /// and coarse mtime (e.g. EXIF re-tag on FAT/exFAT/HFS+).
    pub fn invalidate(&self, path: &Path) {
        self.lock()
            .ids
            .retain(|version, _| !crate::grants::path_key_eq(&version.path, path));
    }

    /// Invalidates cached file-version mappings and removes video entries for
    /// `path` so an old video ID can never serve bytes from a newly overwritten
    /// file under `immutable` cache headers.
    pub fn invalidate_video(&self, path: &Path) {
        let mut inner = self.lock();
        inner
            .ids
            .retain(|version, _| !crate::grants::path_key_eq(&version.path, path));
        inner.entries.retain(|_, entry| {
            !(entry.info.format.is_video() && crate::grants::path_key_eq(&entry.path, path))
        });
    }

    /// Removes a transient entry (such as a superseded `edit_preview`).
    pub fn remove(&self, id: u64) {
        self.lock().entries.remove(&id);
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
            motion: None,
            video: None,
        }
    }

    #[test]
    fn same_file_version_keeps_its_id() {
        let registry = Registry::default();
        let when = Some(SystemTime::UNIX_EPOCH);
        let a = registry.register(Path::new("a.png"), info(10), when, None);
        assert_eq!(
            registry.register(Path::new("a.png"), info(10), when, None),
            a
        );
        assert_eq!(registry.get(a).unwrap().path, Path::new("a.png"));
    }

    #[test]
    fn changed_file_gets_a_new_id() {
        let registry = Registry::default();
        let before = Some(SystemTime::UNIX_EPOCH);
        let after = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
        let a = registry.register(Path::new("a.png"), info(10), before, None);
        assert_ne!(
            registry.register(Path::new("a.png"), info(10), after, None),
            a
        );
        assert_ne!(
            registry.register(Path::new("a.png"), info(11), before, None),
            a
        );
    }

    #[test]
    fn unknown_ids_resolve_to_nothing() {
        let registry = Registry::default();
        assert!(registry.get(1).is_none());
    }

    #[test]
    fn edited_versions_get_new_ids_and_never_serve_the_file() {
        let registry = Registry::default();
        let a = registry.register(Path::new("a.png"), info(10), None, None);
        let source = registry.get(a).unwrap();
        assert!(source.shows_original());

        let turn: Arc<[Op]> = Arc::new([Op::Rotate90 { turns: 1 }]);
        let edited = registry.register_edit(&source, Arc::clone(&turn), (1, 1));
        assert_ne!(edited, a);
        assert_ne!(registry.register_edit(&source, turn, (1, 1)), edited);
        let entry = registry.get(edited).unwrap();
        assert_eq!(
            (entry.source, entry.path.as_path()),
            (a, Path::new("a.png"))
        );
        assert!(!entry.shows_original());
        // An edit of an edited version still names the file as its source.
        let again =
            registry.register_edit(&entry, Arc::new([Op::Flip { horizontal: true }]), (1, 1));
        assert_eq!(registry.get(again).unwrap().source, a);
    }

    #[test]
    fn invalidate_mints_new_id_even_with_same_size_and_mtime() {
        let registry = Registry::default();
        let when = Some(SystemTime::UNIX_EPOCH);
        let first = registry.register(Path::new("a.jpg"), info(42), when, None);
        registry.invalidate(Path::new("a.jpg"));
        let second = registry.register(Path::new("a.jpg"), info(42), when, None);
        assert_ne!(first, second);
    }
}
