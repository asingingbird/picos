//! Decoded images kept while their tiles are on screen
//! (`picos_core::tiles`). Each image is decoded once even when the webview
//! asks for many of its tiles at the same moment.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lru::LruCache;
use picos_core::tiles::Pyramid;
use tauri::State;

/// Memory for decoded images, enough for two 24 MP pyramids. The image
/// used most recently stays even when it alone is larger.
const BUDGET_BYTES: usize = 192 * 1024 * 1024;

pub struct TileCache {
    budget: usize,
    slots: Mutex<LruCache<u64, Arc<Slot>>>,
}

/// One image; its lock is held while decoding, so concurrent requests for
/// the same image wait for that decode instead of starting their own.
#[derive(Default)]
struct Slot(Mutex<Option<Arc<Pyramid>>>);

impl Slot {
    /// Memory held, or 0 while the image is still decoding.
    fn bytes(&self) -> usize {
        self.0
            .try_lock()
            .ok()
            .and_then(|pyramid| pyramid.as_ref().map(|pyramid| pyramid.bytes()))
            .unwrap_or(0)
    }
}

impl Default for TileCache {
    fn default() -> Self {
        Self::with_budget(BUDGET_BYTES)
    }
}

impl TileCache {
    fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            slots: Mutex::new(LruCache::unbounded()),
        }
    }

    /// The pyramid for image `id`, decoding `path` the first time.
    pub fn pyramid(&self, id: u64, path: &Path) -> picos_core::Result<Arc<Pyramid>> {
        self.get_or_build(id, || {
            picos_core::render::decode_file(path).map(Pyramid::new)
        })
    }

    /// Forgets image `id`; the UI calls this when it stops showing its tiles.
    pub fn release(&self, id: u64) {
        self.lock().pop(&id);
    }

    fn get_or_build(
        &self,
        id: u64,
        build: impl FnOnce() -> picos_core::Result<Pyramid>,
    ) -> picos_core::Result<Arc<Pyramid>> {
        let slot = Arc::clone(self.lock().get_or_insert(id, Arc::default));
        let mut pyramid = slot.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(pyramid) = pyramid.as_ref() {
            return Ok(Arc::clone(pyramid));
        }
        let built = Arc::new(build()?);
        *pyramid = Some(Arc::clone(&built));
        drop(pyramid);
        self.trim();
        Ok(built)
    }

    /// Evicts the least recently used images while over budget, always
    /// keeping the most recent one.
    fn trim(&self) {
        let mut slots = self.lock();
        while slots.len() > 1
            && slots.iter().map(|(_, slot)| slot.bytes()).sum::<usize>() > self.budget
        {
            slots.pop_lru();
        }
    }

    fn lock(&self) -> MutexGuard<'_, LruCache<u64, Arc<Slot>>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Drops the decoded image behind `id`'s tiles.
#[tauri::command]
pub fn release_tiles(id: u64, cache: State<'_, TileCache>) {
    cache.release(id);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use image::{DynamicImage, RgbImage};
    use picos_core::render::Decoded;

    use super::*;

    /// A pyramid whose `bytes()` is `side * side * 4`.
    fn pyramid(side: u32) -> Pyramid {
        Pyramid::new(Decoded {
            image: DynamicImage::ImageRgb8(RgbImage::new(side, side)),
            icc_profile: None,
        })
    }

    #[test]
    fn concurrent_requests_decode_once() {
        let cache = TileCache::with_budget(usize::MAX);
        let builds = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    cache
                        .get_or_build(1, || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            Ok(pyramid(4))
                        })
                        .unwrap();
                });
            }
        });
        assert_eq!(builds.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_decode_is_retried() {
        let cache = TileCache::with_budget(usize::MAX);
        assert!(
            cache
                .get_or_build(1, || Err(picos_core::Error::UnsupportedFormat))
                .is_err()
        );
        assert!(cache.get_or_build(1, || Ok(pyramid(4))).is_ok());
    }

    #[test]
    fn evicts_older_images_but_keeps_the_newest() {
        // Each 10 × 10 pyramid counts 400 bytes.
        let cache = TileCache::with_budget(900);
        for id in 1..=3 {
            cache.get_or_build(id, || Ok(pyramid(10))).unwrap();
        }
        let ids: Vec<u64> = cache.lock().iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [3, 2]);

        let huge = TileCache::with_budget(10);
        huge.get_or_build(1, || Ok(pyramid(10))).unwrap();
        assert_eq!(huge.lock().len(), 1);

        cache.release(3);
        assert_eq!(cache.lock().len(), 1);
    }
}
