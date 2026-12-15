//! Upscaling an image of any size in overlapping tiles (DESIGN.md §6.8).
//!
//! The model runs on square tiles of one size. Neighbouring tiles overlap by
//! at least [`Tiling::overlap`] pixels, and across the middle of each overlap
//! one tile fades out as the other fades in, linearly over [`Tiling::ramp`]
//! pixels, so the weights of the tiles covering a pixel always add up to 1.
//! What a tile computed near its own edges, where the model saw no
//! neighbours, never shows: the fade sits at least `(overlap - ramp) / 2`
//! pixels inside both tiles.
//!
//! Output is blended one row of tiles at a time into a band of rows as wide
//! as the output, and rows no later tile reaches are written out at once, so
//! besides the output only one band and one tile are held.

use std::sync::atomic::{AtomicBool, Ordering};

use image::{DynamicImage, GenericImageView, ImageBuffer, Pixel, Rgb32FImage};
use picos_core::edit::{self, Filter, Op};
use serde::Serialize;

use super::{MODEL_SCALE, Scale, UpscaleError};

/// How an image is cut into tiles, in pixels of the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tiling {
    /// The side of every tile the model runs on. A side of the image
    /// shorter than this is padded by repeating its edge pixels.
    pub tile: u32,
    /// The least overlap between neighbouring tiles; at most
    /// `tile - 2 × ramp`, so each fade ends before the next begins.
    pub overlap: u32,
    /// The width of the fade between neighbouring tiles; more than 0 and
    /// at most `overlap`.
    pub ramp: u32,
}

/// How far an upscale is, in tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

/// Where the tiles along one side of the image start, in input pixels, and
/// where the fades between them sit.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Axis {
    /// The image's length along this side.
    length: u32,
    /// Where each tile starts; tiles are [`Tiling::tile`] long, the last
    /// ending at `length`, or one tile when the side is no longer.
    starts: Vec<u32>,
    /// Twice the middle of each overlap, between tile `i` and `i + 1`.
    middles: Vec<u32>,
    ramp: u32,
}

impl Axis {
    fn new(length: u32, tiling: Tiling) -> Self {
        let Tiling {
            tile,
            overlap,
            ramp,
        } = tiling;
        let starts = if length <= tile {
            vec![0]
        } else {
            // As few tiles as keep every overlap at least `overlap`,
            // spread evenly so the overlaps differ by a pixel at most.
            let count = u64::from((length - overlap).div_ceil(tile - overlap));
            let span = u64::from(length - tile);
            (0..count)
                .map(|i| (span * i / (count - 1)) as u32)
                .collect()
        };
        let middles = starts
            .windows(2)
            .map(|pair| pair[0] + tile + pair[1])
            .collect();
        Self {
            length,
            starts,
            middles,
            ramp,
        }
    }

    /// Where the fade between tile `i` and `i + 1` starts and ends, in
    /// pixels of an output `factor` times as large (an even factor, so
    /// both are whole pixels).
    fn fade(&self, i: usize, factor: u32) -> (u32, u32) {
        let start = factor * (self.middles[i] - self.ramp) / 2;
        (start, start + factor * self.ramp)
    }

    /// The part of the output, `factor` times as large, where tile `i`
    /// weighs anything: from the start of the fade before it to the end of
    /// the fade after it.
    fn reach(&self, i: usize, factor: u32) -> (u32, u32) {
        let start = if i == 0 {
            0
        } else {
            self.fade(i - 1, factor).0
        };
        let end = if i + 1 == self.starts.len() {
            factor * self.length
        } else {
            self.fade(i, factor).1
        };
        (start, end)
    }

    /// Where the output rows or columns that are final once tile `i` is in
    /// end: no later tile reaches them.
    fn settled(&self, i: usize, factor: u32) -> u32 {
        if i + 1 == self.starts.len() {
            factor * self.length
        } else {
            self.fade(i, factor).0
        }
    }

    /// The weight of tile `i` at output pixel `at`, `factor` times as large.
    fn weight(&self, i: usize, at: u32, factor: u32) -> f32 {
        let rising = |(start, end): (u32, u32)| {
            ((at as f32 + 0.5 - start as f32) / (end - start) as f32).clamp(0.0, 1.0)
        };
        let mut weight = 1.0;
        if i > 0 {
            weight *= rising(self.fade(i - 1, factor));
        }
        if i + 1 < self.starts.len() {
            weight *= 1.0 - rising(self.fade(i, factor));
        }
        weight
    }
}

/// Runs the model on one tile: the input holds `3 × tile × tile` values,
/// the planes of R, G and B in 0..1, and the result `3 × 4·tile × 4·tile`.
pub(crate) type Infer<'a> = dyn FnMut(&[f32]) -> Result<Vec<f32>, UpscaleError> + 'a;

/// Upscales the RGB of `image` by `scale` in tiles cut as `tiling` says,
/// running each through `infer` (a 4× model) and blending them, in each of
/// the scale's passes in turn ([`Scale::passes`]), a later one on the
/// result of the one before. `progress` hears before the first tile and
/// after each, counting the tiles of every pass in one total known before
/// the first, so it never goes back; `cancel` is checked before each. The
/// result is RGB, 8-bit when the image's channels are 8-bit and 16-bit
/// otherwise, as is what one pass hands the next; transparency is the
/// caller's.
pub(crate) fn upscale_rgb(
    image: &DynamicImage,
    scale: Scale,
    tiling: Tiling,
    infer: &mut Infer<'_>,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<DynamicImage, UpscaleError> {
    let (first, later) = scale
        .passes()
        .split_first()
        .expect("every scale has a pass");
    let (mut width, mut height) = image.dimensions();
    let mut total = 0;
    for &factor in scale.passes() {
        let tiles = Axis::new(width, tiling).starts.len() * Axis::new(height, tiling).starts.len();
        total += tiles as u32;
        (width, height) = (factor * width, factor * height);
    }
    let mut done = 0;
    progress(Progress { done, total });
    let mut tile_done = || {
        done += 1;
        progress(Progress { done, total });
    };
    let mut rgb = upscale_pass(image, *first, tiling, infer, &mut tile_done, cancel)?;
    for &factor in later {
        rgb = upscale_pass(&rgb, factor, tiling, infer, &mut tile_done, cancel)?;
    }
    Ok(rgb)
}

/// One pass of [`upscale_rgb`]: `image` enlarged `factor` times, 2 or 4,
/// with `tile_done` hearing after each tile.
fn upscale_pass(
    image: &DynamicImage,
    factor: u32,
    tiling: Tiling,
    infer: &mut Infer<'_>,
    tile_done: &mut dyn FnMut(),
    cancel: &AtomicBool,
) -> Result<DynamicImage, UpscaleError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(UpscaleError::Cancelled);
    }
    let (width, height) = image.dimensions();
    let columns = Axis::new(width, tiling);
    let rows = Axis::new(height, tiling);
    let out_width = factor * width;
    let color = image.color();
    let mut output = if color.bytes_per_pixel() > color.channel_count() {
        Output::Rgb16(ImageBuffer::new(out_width, factor * height))
    } else {
        Output::Rgb8(ImageBuffer::new(out_width, factor * height))
    };

    let mut input = vec![0.0; 3 * (tiling.tile * tiling.tile) as usize];
    // Output rows from `band_top` on, RGB as blended so far.
    let mut band: Vec<f32> = Vec::new();
    let mut band_top = 0;
    let stride = 3 * out_width as usize;
    for (row, &y) in rows.starts.iter().enumerate() {
        let (top, bottom) = rows.reach(row, factor);
        band.resize((bottom - band_top) as usize * stride, 0.0);
        for (column, &x) in columns.starts.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(UpscaleError::Cancelled);
            }
            let tile_width = tiling.tile.min(width - x);
            let tile_height = tiling.tile.min(height - y);
            fill_input(
                image,
                (x, y, tile_width, tile_height),
                tiling.tile,
                &mut input,
            );
            let planes = infer(&input)?;
            let pixels = tile_output(&planes, tiling.tile, tile_width, tile_height, factor)?;
            let source = pixels.as_raw();
            let source_stride = 3 * pixels.width() as usize;

            let (left, right) = columns.reach(column, factor);
            let weights_x: Vec<f32> = (left..right)
                .map(|at| columns.weight(column, at, factor))
                .collect();
            for out_y in top..bottom {
                let weight_y = rows.weight(row, out_y, factor);
                let source_row = (out_y - factor * y) as usize * source_stride;
                let target_row = (out_y - band_top) as usize * stride;
                for (out_x, weight_x) in (left..right).zip(&weights_x) {
                    let weight = weight_x * weight_y;
                    let from = source_row + 3 * (out_x - factor * x) as usize;
                    let to = target_row + 3 * out_x as usize;
                    for channel in 0..3 {
                        band[to + channel] += source[from + channel] * weight;
                    }
                }
            }
            tile_done();
        }
        let settled = rows.settled(row, factor);
        let finished = (settled - band_top) as usize * stride;
        output.write_rows(band_top, &band[..finished]);
        band.drain(..finished);
        band_top = settled;
    }
    Ok(output.into_image())
}

/// Copies the `(x, y, width, height)` part of `image` into `input` as the
/// planes of a `tile × tile` square, repeating its last column and row
/// where the image is smaller than a tile.
fn fill_input(
    image: &DynamicImage,
    (x, y, width, height): (u32, u32, u32, u32),
    tile: u32,
    input: &mut [f32],
) {
    let part = image.crop_imm(x, y, width, height).into_rgb32f();
    let plane = (tile * tile) as usize;
    for ty in 0..tile {
        for tx in 0..tile {
            let pixel = part.get_pixel(tx.min(width - 1), ty.min(height - 1));
            let at = (ty * tile + tx) as usize;
            for (channel, value) in pixel.channels().iter().enumerate() {
                input[channel * plane + at] = *value;
            }
        }
    }
}

/// The model's planes for one tile as RGB pixels in 0..1, cut to the part
/// that holds the image (`width × height` input pixels) and brought to
/// `factor` times that, 2 or 4.
fn tile_output(
    planes: &[f32],
    tile: u32,
    width: u32,
    height: u32,
    factor: u32,
) -> Result<Rgb32FImage, UpscaleError> {
    let side = (MODEL_SCALE * tile) as usize;
    let plane = side * side;
    if planes.len() != 3 * plane {
        return Err(UpscaleError::Output {
            values: planes.len(),
        });
    }
    let pixels = Rgb32FImage::from_fn(MODEL_SCALE * width, MODEL_SCALE * height, |x, y| {
        let at = y as usize * side + x as usize;
        image::Rgb(std::array::from_fn(|channel| {
            planes[channel * plane + at].clamp(0.0, 1.0)
        }))
    });
    if factor == MODEL_SCALE {
        return Ok(pixels);
    }
    // Downscaled as Resize downscales (DESIGN.md §6.3). The tile's edges
    // change at most Lanczos3's 3 output pixels inside them, which weigh
    // nothing.
    let resized = edit::apply(
        DynamicImage::ImageRgb32F(pixels),
        &[Op::Resize {
            width: factor * width,
            height: factor * height,
            filter: Filter::Lanczos3,
        }],
    )?;
    Ok(resized.into_rgb32f())
}

/// The upscaled RGB, at the depth of the source.
enum Output {
    Rgb8(ImageBuffer<image::Rgb<u8>, Vec<u8>>),
    Rgb16(ImageBuffer<image::Rgb<u16>, Vec<u16>>),
}

impl Output {
    /// Writes finished rows, RGB in 0..1, from row `top` down.
    fn write_rows(&mut self, top: u32, rows: &[f32]) {
        match self {
            Output::Rgb8(buffer) => {
                let start = top as usize * buffer.width() as usize * 3;
                write_samples(&mut (**buffer)[start..], rows, |value| {
                    (value * 255.0).round().clamp(0.0, 255.0) as u8
                });
            }
            Output::Rgb16(buffer) => {
                let start = top as usize * buffer.width() as usize * 3;
                write_samples(&mut (**buffer)[start..], rows, |value| {
                    (value * 65535.0).round().clamp(0.0, 65535.0) as u16
                });
            }
        }
    }

    fn into_image(self) -> DynamicImage {
        match self {
            Output::Rgb8(buffer) => DynamicImage::ImageRgb8(buffer),
            Output::Rgb16(buffer) => DynamicImage::ImageRgb16(buffer),
        }
    }
}

fn write_samples<T>(samples: &mut [T], rows: &[f32], convert: impl Fn(f32) -> T) {
    for (target, value) in samples.iter_mut().zip(rows) {
        *target = convert(*value);
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    const TILING: Tiling = Tiling {
        tile: 64,
        overlap: 16,
        ramp: 8,
    };

    /// One tile holds the whole of the images below.
    const WHOLE: Tiling = Tiling {
        tile: 256,
        overlap: 16,
        ramp: 8,
    };

    /// Every input pixel along a side is in a tile, every tile inside the
    /// image, neighbours overlap by at least the overlap, and each fade ends
    /// before the next begins.
    #[test]
    fn tiles_cover_every_side_with_overlaps() {
        let tile = TILING.tile;
        for length in [1, 2, 63, 64, 65, 112, 113, 200, 1000, 4097] {
            let axis = Axis::new(length, TILING);
            if length <= tile {
                assert_eq!(axis.starts, [0], "{length}");
                continue;
            }
            assert_eq!(axis.starts[0], 0);
            assert_eq!(*axis.starts.last().unwrap() + tile, length, "{length}");
            for pair in axis.starts.windows(2) {
                assert!(
                    pair[0] + tile >= pair[1] + TILING.overlap,
                    "{length}: {pair:?}"
                );
            }
            for i in 1..axis.middles.len() {
                assert!(
                    axis.fade(i - 1, 2).1 <= axis.fade(i, 2).0,
                    "{length}: fade {i}"
                );
            }
        }
    }

    /// The weights of the tiles at any output pixel add up to 1, and a
    /// tile weighs nothing within the margin of an edge it shares.
    #[test]
    fn weights_add_up_to_one_and_spare_tile_edges() {
        let margin = (TILING.overlap - TILING.ramp) / 2;
        for factor in [2, 4] {
            for length in [40, 65, 200, 513] {
                let axis = Axis::new(length, TILING);
                for at in 0..factor * length {
                    let sum: f32 = (0..axis.starts.len())
                        .map(|i| axis.weight(i, at, factor))
                        .sum();
                    assert!((sum - 1.0).abs() < 1e-6, "{length} at {at}: {sum}");
                }
                for (i, &start) in axis.starts.iter().enumerate() {
                    let end = start + TILING.tile;
                    for at in 0..factor * length {
                        let inside = at / factor;
                        let near_start = i > 0 && inside < start + margin;
                        let near_end = i + 1 < axis.starts.len() && inside + margin >= end;
                        if near_start || near_end || inside < start || inside >= end {
                            let weight = axis.weight(i, at, factor);
                            assert_eq!(weight, 0.0, "{length}: tile {i} at {at}");
                        }
                    }
                }
            }
        }
    }

    /// A stand-in for a model: each pixel the mean of its 3 × 3
    /// neighbourhood within the tile, which repeats its edge pixels beyond
    /// itself (so a tile's edges come out wrong unless they are the
    /// image's), then repeated 4 × 4.
    fn blur_model(tile: u32) -> impl FnMut(&[f32]) -> Result<Vec<f32>, UpscaleError> {
        move |input: &[f32]| {
            let side = i64::from(tile);
            let plane = (tile * tile) as usize;
            let out_side = (4 * tile) as usize;
            let mut out = vec![0.0; 3 * out_side * out_side];
            for channel in 0..3 {
                for y in 0..side {
                    for x in 0..side {
                        let mut sum = 0.0;
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                let sx = (x + dx).clamp(0, side - 1);
                                let sy = (y + dy).clamp(0, side - 1);
                                sum += input[channel * plane + (sy * side + sx) as usize];
                            }
                        }
                        for oy in 0..4 {
                            for ox in 0..4 {
                                let at = (4 * y as usize + oy) * out_side + 4 * x as usize + ox;
                                out[channel * out_side * out_side + at] = sum / 9.0;
                            }
                        }
                    }
                }
            }
            Ok(out)
        }
    }

    /// A gradient with a little texture, so a seam would show as a step.
    fn gradient(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            Rgb([
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                ((x * 7 + y * 13) % 64) as u8 + 96,
            ])
        }))
    }

    fn run(image: &DynamicImage, scale: Scale, tiling: Tiling) -> DynamicImage {
        let mut infer = blur_model(tiling.tile);
        upscale_rgb(
            image,
            scale,
            tiling,
            &mut infer,
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    /// The tiled result of a gradient equals running the stand-in model on
    /// the whole image at once: the tiles' wrong edges never show, and the
    /// fades join them without a step, at 4× and at 2× alike.
    #[test]
    fn tiles_join_without_seams() {
        let image = gradient(203, 150);
        for scale in [Scale::X4, Scale::X2] {
            let tiled = run(&image, scale, TILING).into_rgb8();
            let whole = run(&image, scale, WHOLE).into_rgb8();
            let factor = scale.factor();
            assert_eq!(tiled.dimensions(), (factor * 203, factor * 150));
            let worst = tiled
                .as_raw()
                .iter()
                .zip(whole.as_raw())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(worst <= 1, "{scale:?}: differs by up to {worst}");
        }
    }

    /// A tile's own edges are wrong, so the check above would fail if the
    /// fades let them show.
    #[test]
    fn edges_of_a_lone_tile_differ_from_the_whole() {
        let image = gradient(203, 150);
        let mut infer = blur_model(64);
        let mut input = vec![0.0; 3 * 64 * 64];
        fill_input(&image, (64, 64, 64, 64), 64, &mut input);
        let planes = infer(&input).unwrap();
        let whole = run(&image, Scale::X4, WHOLE).into_rgb32f();
        // The tile's left column in blue, the textured channel.
        let plane = 256 * 256;
        let worst = (0..256)
            .map(|y| {
                let edge = planes[2 * plane + y as usize * 256];
                (edge - whole.get_pixel(4 * 64, 4 * 64 + y)[2]).abs()
            })
            .fold(0.0, f32::max);
        assert!(worst > 10.0 / 255.0, "{worst}");
    }

    /// 16-bit images stay 16-bit, also between the two passes of 8×: had
    /// the 2× result been 8-bit, 32768 would come out 32896.
    #[test]
    fn sixteen_bit_images_stay_sixteen_bit() {
        let pixel = Rgb([65535, 0, 32768]);
        let image = DynamicImage::ImageRgb16(ImageBuffer::from_pixel(5, 3, pixel));
        for scale in [Scale::X2, Scale::X8] {
            let DynamicImage::ImageRgb16(result) = run(&image, scale, TILING) else {
                panic!("{scale:?}: not 16-bit");
            };
            let factor = scale.factor();
            assert_eq!(result.dimensions(), (5 * factor, 3 * factor));
            assert!(result.pixels().all(|each| *each == pixel), "{scale:?}");
        }
    }

    /// 8× is the 4× pass run on the 2× pass's result.
    #[test]
    fn eight_times_is_four_times_of_two_times() {
        let image = gradient(100, 70);
        let eight = run(&image, Scale::X8, TILING);
        assert_eq!(eight.dimensions(), (800, 560));
        let two_then_four = run(&run(&image, Scale::X2, TILING), Scale::X4, TILING);
        assert!(eight == two_then_four, "8× differs from 4× of 2×");
    }

    /// 8× counts the tiles of both passes in one total, known before the
    /// first, so progress never goes back; a cancel stops it before the
    /// next tile, in the second pass as in the first.
    #[test]
    fn eight_times_counts_both_passes_in_one_total() {
        // 2 × 2 tiles of 64 at 100 × 70, then 4 × 3 at 2×, 200 × 140.
        let image = gradient(100, 70);
        let mut heard = Vec::new();
        let mut runs = 0;
        let mut model = blur_model(64);
        let mut infer = |input: &[f32]| {
            runs += 1;
            model(input)
        };
        upscale_rgb(
            &image,
            Scale::X8,
            TILING,
            &mut infer,
            &mut |p| heard.push(p),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(runs, 16);
        let expected: Vec<Progress> = (0..=16).map(|done| Progress { done, total: 16 }).collect();
        assert_eq!(heard, expected);

        // As the first pass ends, and 2 tiles into the second.
        for stop in [4, 6] {
            let cancel = AtomicBool::new(false);
            let mut runs = 0;
            let mut model = blur_model(64);
            let mut infer = |input: &[f32]| {
                runs += 1;
                model(input)
            };
            let mut progress = |p: Progress| {
                if p.done == stop {
                    cancel.store(true, Ordering::Relaxed);
                }
            };
            let result = upscale_rgb(
                &image,
                Scale::X8,
                TILING,
                &mut infer,
                &mut progress,
                &cancel,
            );
            assert!(matches!(result, Err(UpscaleError::Cancelled)), "{stop}");
            assert_eq!(runs, stop);
        }
    }

    #[test]
    fn progress_counts_every_tile_and_cancel_stops_before_the_next() {
        // 3 × 3 tiles of 64 with an overlap of 16.
        let image = gradient(150, 130);
        let mut heard = Vec::new();
        let mut runs = 0;
        let mut model = blur_model(64);
        let mut infer = |input: &[f32]| {
            runs += 1;
            model(input)
        };
        let never = AtomicBool::new(false);
        upscale_rgb(
            &image,
            Scale::X4,
            TILING,
            &mut infer,
            &mut |p| heard.push(p),
            &never,
        )
        .unwrap();
        assert_eq!(runs, 9);
        let expected: Vec<Progress> = (0..=9).map(|done| Progress { done, total: 9 }).collect();
        assert_eq!(heard, expected);

        let cancel = AtomicBool::new(false);
        let mut runs = 0;
        let mut model = blur_model(64);
        let mut infer = |input: &[f32]| {
            runs += 1;
            model(input)
        };
        let mut progress = |p: Progress| {
            if p.done == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        };
        let result = upscale_rgb(
            &image,
            Scale::X4,
            TILING,
            &mut infer,
            &mut progress,
            &cancel,
        );
        assert!(matches!(result, Err(UpscaleError::Cancelled)));
        assert_eq!(runs, 2);
    }
}
