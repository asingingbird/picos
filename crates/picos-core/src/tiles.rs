//! Tiles for viewing an image zoomed past its display rendition
//! (DESIGN.md §6.1). Level 0 is the image itself; each further level halves
//! both sides. Only the tiles on screen are encoded, so the webview holds
//! about a window's worth of pixels whatever the image size.

use std::sync::{Arc, Mutex, PoisonError};

use image::{DynamicImage, GenericImageView};

use crate::Result;
use crate::render::{self, Decoded, Encoded, Encoding};

/// Side of a square tile, in pixels of its level.
pub const TILE_SIZE: u32 = 512;

/// Deepest level served. At 2^16 the largest image any decoder accepts is a
/// single pixel, so no request needs more.
pub const MAX_LEVEL: u32 = 16;

/// Size of `level`: each side halved `level` times, rounded up.
pub fn level_size(width: u32, height: u32, level: u32) -> (u32, u32) {
    let halve = |side: u32| side.div_ceil(1 << level.min(MAX_LEVEL)).max(1);
    (halve(width), halve(height))
}

/// A decoded image with its halved levels, each built the first time a tile
/// of it is requested.
pub struct Pyramid {
    full_bytes: usize,
    /// `levels[0]` is the full-resolution image.
    levels: Mutex<Vec<Arc<DynamicImage>>>,
    /// The profile of the decoded file, embedded in every tile.
    icc_profile: Option<Vec<u8>>,
}

impl Pyramid {
    /// Takes the decoded image; it is converted to 8-bit, which every tile
    /// is encoded as.
    pub fn new(decoded: Decoded) -> Self {
        let full = render::into_8bit(decoded.image);
        Self {
            full_bytes: full.as_bytes().len(),
            levels: Mutex::new(vec![Arc::new(full)]),
            icc_profile: decoded.icc_profile,
        }
    }

    /// Memory of every level once all are built: at most 4/3 of the
    /// full-resolution image.
    pub fn bytes(&self) -> usize {
        self.full_bytes / 3 * 4
    }

    /// The full-resolution image as 8-bit pixels, which level 0's tiles
    /// show and the eyedropper reads (`color::sample`).
    pub fn full(&self) -> Arc<DynamicImage> {
        let levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&levels[0])
    }

    /// The profile the pixels are in; `None` is sRGB.
    pub fn icc_profile(&self) -> Option<&[u8]> {
        self.icc_profile.as_deref()
    }

    /// The tile in column `x` and row `y` of `level`, in `encoding`; the
    /// viewer asks for lossless PNG. `None` when the level has no such tile.
    pub fn tile(&self, level: u32, x: u32, y: u32, encoding: Encoding) -> Result<Option<Encoded>> {
        if level > MAX_LEVEL {
            return Ok(None);
        }
        let image = self.level(level)?;
        let (width, height) = image.dimensions();
        let (Some(left), Some(top)) = (x.checked_mul(TILE_SIZE), y.checked_mul(TILE_SIZE)) else {
            return Ok(None);
        };
        if left >= width || top >= height {
            return Ok(None);
        }
        let tile = image.crop_imm(
            left,
            top,
            TILE_SIZE.min(width - left),
            TILE_SIZE.min(height - top),
        );
        render::encode(&tile, self.icc_profile.as_deref(), encoding).map(Some)
    }

    fn level(&self, level: u32) -> Result<Arc<DynamicImage>> {
        let mut levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
        let (width, height) = levels[0].dimensions();
        while levels.len() <= level as usize {
            let (next_width, next_height) = level_size(width, height, levels.len() as u32);
            let previous = levels.last().expect("level 0 is always present");
            let next = render::resize(previous, next_width, next_height)?;
            levels.push(Arc::new(next));
        }
        Ok(Arc::clone(&levels[level as usize]))
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    /// Each pixel encodes its own position, so a tile shows where it was cut.
    fn gradient(width: u32, height: u32) -> Decoded {
        untagged(DynamicImage::ImageRgb8(RgbImage::from_fn(
            width,
            height,
            |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, (x / 256 + y / 256) as u8]),
        )))
    }

    fn untagged(image: DynamicImage) -> Decoded {
        Decoded {
            image,
            icc_profile: None,
        }
    }

    fn decode(tile: &Encoded) -> RgbImage {
        image::load_from_memory(&tile.bytes).unwrap().to_rgb8()
    }

    #[test]
    fn level_sizes_halve_and_round_up() {
        assert_eq!(level_size(6000, 4000, 0), (6000, 4000));
        assert_eq!(level_size(6001, 4001, 1), (3001, 2001));
        assert_eq!(level_size(6000, 4000, 2), (1500, 1000));
        assert_eq!(level_size(3, 1, MAX_LEVEL), (1, 1));
    }

    #[test]
    fn tiles_cut_the_full_resolution_image_and_clip_at_the_edges() {
        let pyramid = Pyramid::new(gradient(1100, 600));

        let tile = pyramid.tile(0, 1, 0, Encoding::Png).unwrap().unwrap();
        assert_eq!((tile.width, tile.height), (512, 512));
        assert_eq!(tile.mime_type, "image/png");
        assert_eq!(decode(&tile).get_pixel(0, 0), &Rgb([0, 0, 2]));

        let corner = pyramid.tile(0, 2, 1, Encoding::Png).unwrap().unwrap();
        assert_eq!((corner.width, corner.height), (1100 - 1024, 600 - 512));
        assert_eq!(
            decode(&corner).get_pixel(5, 7),
            &Rgb([(1029 % 256) as u8, 7, 6])
        );

        assert!(pyramid.tile(0, 3, 0, Encoding::Png).unwrap().is_none());
        assert!(pyramid.tile(0, 0, 2, Encoding::Png).unwrap().is_none());
        assert!(
            pyramid
                .tile(0, u32::MAX, 0, Encoding::Png)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn deeper_levels_are_halved_copies() {
        let pyramid = Pyramid::new(gradient(1100, 600));

        let tile = pyramid.tile(1, 1, 0, Encoding::Png).unwrap().unwrap();
        assert_eq!((tile.width, tile.height), (550 - 512, 300));

        let whole = pyramid.tile(2, 0, 0, Encoding::Png).unwrap().unwrap();
        assert_eq!((whole.width, whole.height), (275, 150));
        assert!(pyramid.tile(2, 1, 0, Encoding::Png).unwrap().is_none());
        assert!(
            pyramid
                .tile(MAX_LEVEL + 1, 0, 0, Encoding::Png)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn keeps_transparency() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            20,
            10,
            image::Rgba([0, 0, 255, 0]),
        ));
        let tile = Pyramid::new(untagged(image))
            .tile(0, 0, 0, Encoding::Png)
            .unwrap()
            .unwrap();
        let decoded = image::load_from_memory(&tile.bytes).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(3, 3)[3], 0);
    }

    #[test]
    fn every_tile_carries_the_profile_of_the_file() {
        use crate::icc::tests::rgb_profile;
        use crate::render::tests::embedded_profile;

        let icc = rgb_profile("Display P3");
        let pyramid = Pyramid::new(Decoded {
            icc_profile: Some(icc.clone()),
            ..gradient(1100, 600)
        });
        for (level, encoding) in [(0, Encoding::Png), (1, Encoding::Jpeg { quality: 90 })] {
            let tile = pyramid.tile(level, 1, 0, encoding).unwrap().unwrap();
            assert_eq!(embedded_profile(&tile), Some(icc.clone()), "level {level}");
        }
    }
}
