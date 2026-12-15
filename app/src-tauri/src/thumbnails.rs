//! Thumbnails for the filmstrip, served at `picos://…/thumb/{id}`.
//!
//! A thumbnail ID stands for one version of one file (path, size, and
//! modification time). A file that changes gets a new ID the next time its
//! folder is listed, so the webview may cache thumbnails forever. So does a
//! file whose thumbnail failed for want of a codec, which the user may
//! install while picos runs (HEIC without libheif): the filmstrip asks for
//! a failed thumbnail again only under a new ID, while a file that is
//! simply broken keeps its ID, so listing its folder again does not decode
//! it again. Only IDs handed out by [`Thumbnails::register`] are served
//! (DESIGN.md §8.2).
//!
//! Thumbnails fit inside [`SIDE`] × [`SIDE`] pixels, as JPEG for opaque
//! images and PNG for images with alpha
//! (`picos_core::render::render_thumbnail`). They are kept on disk in
//! `<cache dir>/thumbnails/`, one file per version, named by a BLAKE3 hash
//! of the version, the side, and [`FORMAT_VERSION`]. The folder stays
//! within [`BUDGET_BYTES`]: the least recently used files go first, and
//! each file's modification time records its last use, so the order
//! survives a restart.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

use lru::LruCache;
use picos_core::render::{self, Encoded};

use crate::profile;

/// Longest side of a thumbnail in pixels (`THUMB_SIDE` in `protocol.ts`).
pub const SIDE: u32 = 256;

/// Part of every cache key; raise it when thumbnails are rendered
/// differently, so files made the old way are never served again.
const FORMAT_VERSION: u32 = 2;

/// Disk space for cached thumbnails.
const BUDGET_BYTES: u64 = 128 * 1024 * 1024;

/// Eviction deletes files until the folder is this share of the budget, so
/// the next new thumbnails do not each start another eviction.
const LOW_WATER_PERCENT: u64 = 90;

/// Thumbnails rendered at the same time, for a machine with `cores`
/// logical cores. Each one decodes a whole image, often 100 MB of pixels
/// for a 24 MP photo, so a filmstrip full of them must not decode dozens
/// at once.
fn generation_limit(cores: usize) -> usize {
    (cores / 2).clamp(1, 3)
}

/// One version of an image file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Source {
    pub path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

impl Source {
    /// The current version of `path`. A file that cannot be read gets an
    /// empty version; its thumbnail then fails to render.
    pub fn stat(path: PathBuf) -> Self {
        let metadata = fs::metadata(&path).ok();
        Self::new(path, metadata.as_ref())
    }

    /// The current versions of `paths`, files in one folder. One listing of
    /// the folder gives every file's size and time, which on Windows saves
    /// opening each file (about 20 µs apiece). Symbolic links, whose listed
    /// details are the link's own, and files the listing misses fall back
    /// to [`Source::stat`].
    pub fn stat_all(paths: Vec<PathBuf>) -> Vec<Self> {
        let Some(dir) = paths.first().and_then(|path| path.parent()) else {
            return paths.into_iter().map(Self::stat).collect();
        };
        let mut listed: HashMap<OsString, fs::Metadata> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                (!metadata.file_type().is_symlink()).then(|| (entry.file_name(), metadata))
            })
            .collect();
        let dir = dir.to_owned();
        paths
            .into_iter()
            .map(|path| {
                let metadata = path
                    .file_name()
                    .filter(|_| path.parent() == Some(dir.as_path()))
                    .and_then(|name| listed.remove(name));
                match metadata {
                    Some(metadata) => Self::new(path, Some(&metadata)),
                    None => Self::stat(path),
                }
            })
            .collect()
    }

    fn new(path: PathBuf, metadata: Option<&fs::Metadata>) -> Self {
        Self {
            size: metadata.map_or(0, fs::Metadata::len),
            modified: metadata.and_then(|metadata| metadata.modified().ok()),
            path,
        }
    }

    /// Whether the file on disk is still this version.
    fn is_current(&self) -> bool {
        fs::metadata(&self.path).is_ok_and(|metadata| {
            metadata.len() == self.size && metadata.modified().ok() == self.modified
        })
    }
}

/// Names a cached thumbnail: a hash of everything that changes its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key([u8; 32]);

impl Key {
    fn new(source: &Source) -> Self {
        Self::with(source, SIDE, FORMAT_VERSION)
    }

    fn with(source: &Source, side: u32, format_version: u32) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&format_version.to_le_bytes());
        hasher.update(&side.to_le_bytes());
        hasher.update(&source.size.to_le_bytes());
        match source.modified {
            Some(modified) => {
                hasher.update(&[1]);
                hasher.update(&nanos_since_epoch(modified).to_le_bytes());
            }
            None => {
                hasher.update(&[0]);
            }
        }
        // Last, so the fixed-size fields before it cannot run into it.
        hasher.update(source.path.as_os_str().as_encoded_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    /// 64 lowercase hexadecimal digits.
    fn file_name(&self) -> String {
        blake3::Hash::from_bytes(self.0).to_hex().to_string()
    }

    /// The key a cache file was written under, or `None` for any other file.
    fn from_file_name(name: &str) -> Option<Self> {
        let key = Self(*blake3::Hash::from_hex(name).ok()?.as_bytes());
        (key.file_name() == name).then_some(key)
    }
}

/// Signed, so times before 1970 stay distinct.
fn nanos_since_epoch(time: SystemTime) -> i128 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    }
}

/// An encoded thumbnail ready to serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumb {
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
}

impl Thumb {
    /// A thumbnail read back from disk; `None` unless it starts like a
    /// JPEG or PNG file.
    fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        let mime_type = if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "image/jpeg"
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else {
            return None;
        };
        Some(Self { mime_type, bytes })
    }
}

/// The thumbnail files on disk, with their sizes in least-recently-used
/// order. The index is read from the folder on first use.
struct DiskCache {
    dir: PathBuf,
    budget: u64,
    index: OnceLock<Mutex<Index>>,
}

struct Index {
    files: LruCache<Key, u64>,
    bytes: u64,
}

impl Index {
    /// Indexes the cache files in `dir`, oldest modification time as least
    /// recently used, and deletes temporary files a crash left behind.
    fn scan(dir: &Path) -> Self {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with(".tmp") {
                let _ = fs::remove_file(entry.path());
            } else if let Some(key) = Key::from_file_name(name)
                && let Ok(metadata) = entry.metadata()
            {
                let used = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((used, key, metadata.len()));
            }
        }
        found.sort_unstable_by_key(|&(used, _, _)| used);

        let mut index = Self {
            files: LruCache::unbounded(),
            bytes: 0,
        };
        for (_, key, size) in found {
            index.insert(key, size);
        }
        index
    }

    fn insert(&mut self, key: Key, size: u64) {
        if let Some(previous) = self.files.put(key, size) {
            self.bytes -= previous;
        }
        self.bytes += size;
    }

    fn remove(&mut self, key: &Key) {
        if let Some(size) = self.files.pop(key) {
            self.bytes -= size;
        }
    }

    /// When over `budget`, forgets the least recently used files until the
    /// rest fit in [`LOW_WATER_PERCENT`] of it, and returns them.
    fn evict(&mut self, budget: u64) -> Vec<Key> {
        let mut evicted = Vec::new();
        if self.bytes <= budget {
            return evicted;
        }
        let low_water = budget / 100 * LOW_WATER_PERCENT;
        while self.bytes > low_water {
            let Some((key, size)) = self.files.pop_lru() else {
                break;
            };
            self.bytes -= size;
            evicted.push(key);
        }
        evicted
    }
}

impl DiskCache {
    fn new(dir: PathBuf, budget: u64) -> Self {
        Self {
            dir,
            budget,
            index: OnceLock::new(),
        }
    }

    fn index(&self) -> MutexGuard<'_, Index> {
        lock(
            self.index
                .get_or_init(|| Mutex::new(Index::scan(&self.dir))),
        )
    }

    fn path(&self, key: &Key) -> PathBuf {
        self.dir.join(key.file_name())
    }

    /// The cached thumbnail for `key`, which becomes the most recently
    /// used. A file that is missing or damaged is forgotten.
    fn read(&self, key: &Key) -> Option<Thumb> {
        if !self.index().files.contains(key) {
            return None;
        }
        let path = self.path(key);
        let thumb = fs::read(&path).ok().and_then(Thumb::from_bytes);
        let mut index = self.index();
        if thumb.is_some() {
            index.files.promote(key);
            drop(index);
            touch(&path);
        } else {
            index.remove(key);
            drop(index);
            let _ = fs::remove_file(&path);
        }
        thumb
    }

    /// Stores `bytes` as the thumbnail for `key`, then deletes the least
    /// recently used files if the folder went over budget.
    fn write(&self, key: Key, bytes: &[u8]) -> io::Result<()> {
        // Index the folder before adding to it, so the scan cannot take
        // this write's temporary file for a leftover.
        drop(self.index());
        profile::write_atomically(&self.path(&key), bytes)?;
        let evicted = {
            let mut index = self.index();
            index.insert(key, bytes.len() as u64);
            index.evict(self.budget)
        };
        for key in evicted {
            let _ = fs::remove_file(self.path(&key));
        }
        Ok(())
    }
}

/// Records a use in the file's modification time, which orders eviction
/// after a restart. Failing only makes the file look older.
fn touch(path: &Path) {
    let _ = fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
}

/// Counts free permits; [`Semaphore::acquire`] waits for one.
struct Semaphore {
    free: Mutex<usize>,
    freed: Condvar,
}

/// Returns its permit when dropped.
struct Permit<'a>(&'a Semaphore);

impl Semaphore {
    fn new(permits: usize) -> Self {
        Self {
            free: Mutex::new(permits),
            freed: Condvar::new(),
        }
    }

    fn acquire(&self) -> Permit<'_> {
        let mut free = lock(&self.free);
        while *free == 0 {
            free = self
                .freed
                .wait(free)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *free -= 1;
        Permit(self)
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *lock(&self.0.free) += 1;
        self.0.freed.notify_one();
    }
}

/// One thumbnail being rendered. Its lock is held while rendering, so
/// concurrent requests for the same thumbnail wait and share the result.
#[derive(Default)]
struct Slot(Mutex<Option<Thumb>>);

/// Thumbnail IDs, the disk cache, and the renders in progress.
pub struct Thumbnails {
    ids: Mutex<Ids>,
    cache: DiskCache,
    rendering: Semaphore,
    in_flight: Mutex<HashMap<Key, Arc<Slot>>>,
}

#[derive(Default)]
struct Ids {
    last_id: u64,
    by_source: HashMap<Source, u64>,
    sources: HashMap<u64, Source>,
}

impl Thumbnails {
    /// Thumbnails cached in `dir`, normally `<cache dir>/thumbnails`.
    pub fn new(dir: PathBuf) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
        Self::with(dir, BUDGET_BYTES, generation_limit(cores))
    }

    fn with(dir: PathBuf, budget: u64, renders: usize) -> Self {
        Self {
            ids: Mutex::default(),
            cache: DiskCache::new(dir, budget),
            rendering: Semaphore::new(renders),
            in_flight: Mutex::default(),
        }
    }

    /// The ID for this version of a file, registering it if needed.
    pub fn register(&self, source: Source) -> u64 {
        let mut ids = lock(&self.ids);
        if let Some(&id) = ids.by_source.get(&source) {
            return id;
        }
        ids.last_id += 1;
        let id = ids.last_id;
        ids.by_source.insert(source.clone(), id);
        ids.sources.insert(id, source);
        id
    }

    /// The thumbnail for `id`, from disk or rendered now; `None` when `id`
    /// was never registered.
    pub fn get(&self, id: u64) -> Option<picos_core::Result<Thumb>> {
        let source = lock(&self.ids).sources.get(&id).cloned()?;
        Some(self.get_or_render(&source, |path| render::render_thumbnail(path, SIDE)))
    }

    fn get_or_render(
        &self,
        source: &Source,
        render: impl FnOnce(&Path) -> picos_core::Result<Encoded>,
    ) -> picos_core::Result<Thumb> {
        let key = Key::new(source);
        if let Some(thumb) = self.cache.read(&key) {
            return Ok(thumb);
        }
        let slot = Arc::clone(lock(&self.in_flight).entry(key).or_default());
        // Remove the slot from `in_flight` even if `fill` unwinds on panic.
        // Checking the count and dropping this request's reference under the
        // same lock keeps two requests from both seeing the other's reference.
        struct InFlightGuard<'a> {
            in_flight: &'a Mutex<HashMap<Key, Arc<Slot>>>,
            key: Key,
            slot: Option<Arc<Slot>>,
        }
        impl Drop for InFlightGuard<'_> {
            fn drop(&mut self) {
                let mut in_flight = lock(self.in_flight);
                if let Some(slot) = self.slot.take() {
                    if Arc::strong_count(&slot) == 2 {
                        in_flight.remove(&self.key);
                    }
                    drop(slot);
                }
            }
        }
        let guard = InFlightGuard {
            in_flight: &self.in_flight,
            key,
            slot: Some(slot),
        };
        let result = self.fill(guard.slot.as_ref().expect("slot held"), key, source, render);
        drop(guard);
        // The next listing gives this version a new ID, which the filmstrip
        // asks for once the codec is there.
        if let Err(picos_core::Error::CodecMissing(_)) = result {
            lock(&self.ids).by_source.remove(source);
        }
        result
    }

    fn fill(
        &self,
        slot: &Slot,
        key: Key,
        source: &Source,
        render: impl FnOnce(&Path) -> picos_core::Result<Encoded>,
    ) -> picos_core::Result<Thumb> {
        let mut filled = lock(&slot.0);
        if let Some(thumb) = filled.as_ref() {
            return Ok(thumb.clone());
        }
        // A request that finished after this one checked the cache, and
        // removed its slot, left the thumbnail on disk.
        if let Some(thumb) = self.cache.read(&key) {
            return Ok(thumb);
        }
        let encoded = {
            let _permit = self.rendering.acquire();
            render(&source.path)?
        };
        let thumb = Thumb {
            mime_type: encoded.mime_type,
            bytes: encoded.bytes,
        };
        // A file that changed since it was listed would be stored under its
        // old version's key. A thumbnail that cannot be stored is still
        // served; it is rendered again next time.
        if source.is_current() {
            let _ = self.cache.write(key, &thumb.bytes);
        }
        *filled = Some(thumb.clone());
        Ok(thumb)
    }
}

/// These locks guard plain data that stays consistent even if a holder
/// panicked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    use image::{DynamicImage, RgbImage, RgbaImage};

    use super::*;

    fn source(path: &str, size: u64, modified: Duration) -> Source {
        Source {
            path: PathBuf::from(path),
            size,
            modified: Some(SystemTime::UNIX_EPOCH + modified),
        }
    }

    fn key(n: u64) -> Key {
        Key::new(&source("a.jpg", n, Duration::ZERO))
    }

    /// `size` bytes that read back as a JPEG thumbnail.
    fn jpeg(size: usize) -> Vec<u8> {
        let mut bytes = vec![0; size];
        bytes[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
        bytes
    }

    fn encoded(bytes: Vec<u8>) -> Encoded {
        Encoded {
            width: 1,
            height: 1,
            mime_type: "image/jpeg",
            bytes,
        }
    }

    fn set_modified(path: &Path, time: SystemTime) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// A file standing in for an image, and its version.
    fn file(dir: &Path, name: &str) -> Source {
        let path = dir.join(name);
        fs::write(&path, b"original").unwrap();
        Source::stat(path)
    }

    #[test]
    fn keys_change_with_every_part_of_a_version() {
        let base = source("a.jpg", 10, Duration::from_secs(5));
        let keys = [
            Key::new(&base),
            Key::new(&source("b.jpg", 10, Duration::from_secs(5))),
            Key::new(&source("a.jpg", 11, Duration::from_secs(5))),
            Key::new(&source("a.jpg", 10, Duration::from_secs(6))),
            Key::new(&source("a.jpg", 10, Duration::new(5, 100))),
            Key::new(&Source {
                modified: None,
                ..base.clone()
            }),
            Key::with(&base, SIDE * 2, FORMAT_VERSION),
            Key::with(&base, SIDE, FORMAT_VERSION + 1),
        ];
        assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
        assert_eq!(Key::new(&base.clone()), keys[0]);
    }

    #[test]
    fn key_file_names_are_lowercase_hex_and_parse_back() {
        let name = key(1).file_name();
        assert_eq!(name.len(), 64);
        assert!(
            name.bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(Key::from_file_name(&name), Some(key(1)));
        assert_eq!(Key::from_file_name(&name.to_uppercase()), None);
        assert_eq!(Key::from_file_name("settings.json"), None);
    }

    #[test]
    fn evicts_least_recently_used_down_to_the_low_water_mark() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_owned(), 1000);
        for n in 1..=3 {
            cache.write(key(n), &jpeg(300)).unwrap();
        }
        assert!(cache.read(&key(1)).is_some()); // 1 is now the most recent
        cache.write(key(4), &jpeg(300)).unwrap(); // 1,200 bytes: over budget

        // Deleting 2 alone brings the folder to 900 bytes, 90 % of the budget.
        assert!(!cache.path(&key(2)).exists());
        assert!(cache.read(&key(2)).is_none());
        for n in [1, 3, 4] {
            assert!(cache.path(&key(n)).exists(), "{n} should stay");
        }
        assert_eq!(cache.index().bytes, 900);
    }

    #[test]
    fn eviction_order_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let day = |n: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(n * 86_400);
        // Written in one order, last used in another.
        for (n, used) in [(1, 3), (2, 1), (3, 2)] {
            let path = dir.path().join(key(n).file_name());
            fs::write(&path, jpeg(300)).unwrap();
            set_modified(&path, day(used));
        }
        fs::write(dir.path().join(".tmpAbC123"), b"partial").unwrap();
        fs::write(dir.path().join("notes.txt"), b"not a thumbnail").unwrap();

        let cache = DiskCache::new(dir.path().to_owned(), 1000);
        assert_eq!(cache.index().bytes, 900);
        assert!(!dir.path().join(".tmpAbC123").exists());
        assert!(dir.path().join("notes.txt").exists());

        cache.write(key(4), &jpeg(300)).unwrap();
        assert!(!cache.path(&key(2)).exists(), "2 was used longest ago");
        for n in [1, 3, 4] {
            assert!(cache.path(&key(n)).exists(), "{n} should stay");
        }
    }

    #[test]
    fn a_hit_marks_the_file_as_just_used() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_owned(), 1000);
        cache.write(key(1), &jpeg(10)).unwrap();
        let path = cache.path(&key(1));
        set_modified(&path, SystemTime::UNIX_EPOCH);

        assert_eq!(cache.read(&key(1)).unwrap().mime_type, "image/jpeg");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        assert!(modified > SystemTime::UNIX_EPOCH + Duration::from_secs(86_400));
    }

    #[test]
    fn a_damaged_file_is_a_miss_and_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_owned(), 1000);
        cache.write(key(1), b"neither JPEG nor PNG").unwrap();
        assert!(cache.read(&key(1)).is_none());
        assert!(!cache.path(&key(1)).exists());
        assert_eq!(cache.index().bytes, 0);
    }

    #[test]
    fn render_limit_is_half_the_cores_between_one_and_three() {
        let limits: Vec<usize> = [1, 2, 4, 6, 32].into_iter().map(generation_limit).collect();
        assert_eq!(limits, [1, 1, 2, 3, 3]);
    }

    #[test]
    fn semaphore_never_admits_more_than_its_permits() {
        let semaphore = Semaphore::new(2);
        let active = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _permit = semaphore.acquire();
                    most.fetch_max(active.fetch_add(1, SeqCst) + 1, SeqCst);
                    std::thread::sleep(Duration::from_millis(20));
                    active.fetch_sub(1, SeqCst);
                });
            }
        });
        assert!(most.load(SeqCst) <= 2, "{} at once", most.load(SeqCst));
        assert_eq!(*lock(&semaphore.free), 2, "every permit came back");
    }

    #[test]
    fn acquire_waits_for_a_returned_permit() {
        let semaphore = Semaphore::new(1);
        let first = semaphore.acquire();
        let acquired = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _permit = semaphore.acquire();
                acquired.store(true, SeqCst);
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(!acquired.load(SeqCst), "took a permit that was in use");
            drop(first);
        });
        assert!(acquired.load(SeqCst));
    }

    #[test]
    fn concurrent_requests_render_once() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 3);
        let source = file(dir.path(), "photo.jpg");
        let renders = AtomicUsize::new(0);
        let thumbs: Vec<Thumb> = std::thread::scope(|scope| {
            let requests: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        thumbnails.get_or_render(&source, |_| {
                            renders.fetch_add(1, SeqCst);
                            std::thread::sleep(Duration::from_millis(50));
                            Ok(encoded(jpeg(64)))
                        })
                    })
                })
                .collect();
            requests
                .into_iter()
                .map(|request| request.join().unwrap().unwrap())
                .collect()
        });
        assert_eq!(renders.load(SeqCst), 1);
        assert!(thumbs.iter().all(|thumb| thumb.bytes == jpeg(64)));
        assert!(lock(&thumbnails.in_flight).is_empty());

        let cached = thumbnails.get_or_render(&source, |_| panic!("rendered a cached thumbnail"));
        assert_eq!(cached.unwrap().bytes, jpeg(64));
    }

    #[test]
    fn renders_wait_for_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 2);
        let sources: Vec<Source> = (0..6)
            .map(|n| file(dir.path(), &format!("{n}.jpg")))
            .collect();
        let active = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let (thumbnails, active, most) = (&thumbnails, &active, &most);
        std::thread::scope(|scope| {
            for source in &sources {
                scope.spawn(move || {
                    thumbnails.get_or_render(source, |_| {
                        most.fetch_max(active.fetch_add(1, SeqCst) + 1, SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        active.fetch_sub(1, SeqCst);
                        Ok(encoded(jpeg(8)))
                    })
                });
            }
        });
        assert!(most.load(SeqCst) <= 2, "{} at once", most.load(SeqCst));
    }

    #[test]
    fn a_changed_file_is_served_but_not_stored_under_its_old_version() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 1);
        let old = file(dir.path(), "photo.jpg");
        let id = thumbnails.register(old.clone());
        fs::write(&old.path, b"edited, and longer").unwrap();

        let thumb = thumbnails.get_or_render(&old, |_| Ok(encoded(jpeg(16))));
        assert_eq!(thumb.unwrap().bytes, jpeg(16));
        assert!(!thumbnails.cache.path(&Key::new(&old)).exists());
        assert_ne!(thumbnails.register(Source::stat(old.path.clone())), id);
    }

    #[test]
    fn failed_renders_are_not_stored() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 1);
        let source = file(dir.path(), "photo.jpg");
        let failed =
            thumbnails.get_or_render(&source, |_| Err(picos_core::Error::UnsupportedFormat));
        assert!(failed.is_err());
        assert!(lock(&thumbnails.in_flight).is_empty());
        assert!(
            thumbnails
                .get_or_render(&source, |_| Ok(encoded(jpeg(8))))
                .is_ok()
        );
    }

    #[test]
    fn a_missing_codec_gives_the_file_a_new_id_and_a_broken_file_keeps_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 1);
        let heic = file(dir.path(), "photo.heic");
        let broken = file(dir.path(), "broken.jpg");
        let heic_id = thumbnails.register(heic.clone());
        let broken_id = thumbnails.register(broken.clone());
        let missing = thumbnails.get_or_render(&heic, |_| {
            Err(picos_core::Error::CodecMissing(
                picos_core::CodecHint::Libheif,
            ))
        });
        assert!(missing.is_err());
        let damaged =
            thumbnails.get_or_render(&broken, |_| Err(picos_core::Error::UnsupportedFormat));
        assert!(damaged.is_err());

        // The folder is listed again after libheif was installed.
        let new_id = thumbnails.register(Source::stat(heic.path.clone()));
        assert_ne!(new_id, heic_id);
        assert_eq!(
            thumbnails.register(Source::stat(broken.path.clone())),
            broken_id
        );
        let thumb = thumbnails.get_or_render(&heic, |_| Ok(encoded(jpeg(8))));
        assert_eq!(thumb.unwrap().bytes, jpeg(8));
        assert_eq!(thumbnails.register(heic), new_id);
    }

    #[test]
    fn versions_from_one_listing_match_reading_each_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths: Vec<PathBuf> = (0..5)
            .map(|n| file(dir.path(), &format!("{n}.jpg")).path)
            .collect();
        fs::write(&paths[2], b"a longer file").unwrap();
        set_modified(&paths[3], SystemTime::UNIX_EPOCH + Duration::from_secs(9));
        paths.push(dir.path().join("missing.jpg"));

        let each: Vec<Source> = paths.iter().cloned().map(Source::stat).collect();
        assert_eq!(Source::stat_all(paths), each);
        assert_eq!(each[2].size, 13);
        assert_eq!(each[5].modified, None);
    }

    #[test]
    fn serves_only_registered_ids() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 1);
        assert!(thumbnails.get(1).is_none());
        let source = file(dir.path(), "photo.jpg");
        let id = thumbnails.register(source.clone());
        assert_eq!(thumbnails.register(source), id);
        // Registered, but the file is not an image.
        assert!(matches!(thumbnails.get(id), Some(Err(_))));
        assert!(thumbnails.get(id + 1).is_none());
    }

    #[test]
    fn renders_jpeg_for_opaque_and_png_for_transparent_images() {
        let dir = tempfile::tempdir().unwrap();
        let thumbnails = Thumbnails::with(dir.path().join("cache"), 1 << 20, 1);
        let opaque = dir.path().join("wide.jpg");
        DynamicImage::ImageRgb8(RgbImage::new(1024, 512))
            .save(&opaque)
            .unwrap();
        let transparent = dir.path().join("tall.png");
        DynamicImage::ImageRgba8(RgbaImage::new(100, 400))
            .save(&transparent)
            .unwrap();

        for (path, mime_type, size) in [
            (opaque, "image/jpeg", (256, 128)),
            (transparent, "image/png", (64, 256)),
        ] {
            let id = thumbnails.register(Source::stat(path));
            for _ in 0..2 {
                // Rendered, then read back from disk.
                let thumb = thumbnails.get(id).unwrap().unwrap();
                assert_eq!(thumb.mime_type, mime_type);
                let image = image::load_from_memory(&thumb.bytes).unwrap();
                assert_eq!((image.width(), image.height()), size);
            }
        }
    }

    /// Serves the thumbnails of `photos` the way the filmstrip asks for
    /// them: all at once. Returns when each one arrived.
    fn serve_all(thumbnails: &Thumbnails, photos: &[PathBuf]) -> Vec<Duration> {
        let ids: Vec<u64> = photos
            .iter()
            .map(|photo| thumbnails.register(Source::stat(photo.clone())))
            .collect();
        let started = Instant::now();
        let mut arrivals: Vec<Duration> = std::thread::scope(|scope| {
            let requests: Vec<_> = ids
                .iter()
                .map(|&id| {
                    scope.spawn(move || {
                        thumbnails.get(id).unwrap().unwrap();
                        started.elapsed()
                    })
                })
                .collect();
            requests
                .into_iter()
                .map(|request| request.join().unwrap())
                .collect()
        });
        arrivals.sort();
        arrivals
    }

    /// `cargo test -p picos --release -- --ignored --nocapture measure_`
    /// with `PICOS_THUMB_BENCH_DIR` naming a folder of 20 or more JPEGs
    /// (default: `bench-fixtures/` at the repository root).
    #[test]
    #[ignore = "measurement, run on demand"]
    fn measure_twenty_thumbnails_cold_and_warm() {
        let fixtures = std::env::var_os("PICOS_THUMB_BENCH_DIR").map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench-fixtures"),
            PathBuf::from,
        );
        let mut photos: Vec<PathBuf> = fs::read_dir(&fixtures)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "jpg"))
            .collect();
        photos.sort();
        photos.truncate(20);
        assert_eq!(photos.len(), 20, "{} needs 20 JPEGs", fixtures.display());

        let report = |arrivals: &[Duration]| {
            format!(
                "first {:.0} ms, median {:.0} ms, all {:.0} ms",
                arrivals[0].as_secs_f64() * 1000.0,
                arrivals[arrivals.len() / 2].as_secs_f64() * 1000.0,
                arrivals[arrivals.len() - 1].as_secs_f64() * 1000.0,
            )
        };
        for run in 1..=3 {
            let cache = tempfile::tempdir().unwrap();
            // A fresh instance each time, as after a restart: the warm pass
            // reads the folder's index from disk.
            let cold = serve_all(&Thumbnails::new(cache.path().to_owned()), &photos);
            let warm = serve_all(&Thumbnails::new(cache.path().to_owned()), &photos);
            println!("run {run}: cold {}; warm {}", report(&cold), report(&warm));
        }
    }
}
