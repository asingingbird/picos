//! Light adjustments (DESIGN.md §6.10): exposure, contrast, saturation,
//! temperature, and tint, baked into an image's pixels.
//!
//! Each pixel goes through three steps, its samples taken as sRGB values
//! from 0 to 1:
//!
//! 1. **White balance and exposure, in linear light.** Each channel is
//!    linearized and multiplied by a gain. Temperature moves red up and
//!    blue down (warmer) or the other way; tint moves green down (toward
//!    magenta) or up (toward green). The three gains are then scaled so a
//!    neutral gray keeps its luminance (Rec. 709 weights), and exposure
//!    multiplies them all by 2^(stops). Light pushed past white clips.
//! 2. **Contrast, in sRGB values.** An S-curve through black, mid-gray
//!    (0.5), and white, `0.5·(2v)^k` below mid-gray and its mirror image
//!    above, whose slope at mid-gray is `k = 2^(contrast / 100)`: +100
//!    doubles the contrast of the midtones and −100 halves it, and neither
//!    end clips.
//! 3. **Saturation, in sRGB values.** Each channel moves away from the
//!    pixel's luma (Rec. 709 weights) by `1 + saturation / 100`, so −100
//!    leaves gray; what passes 0 or 1 clips.
//!
//! The first two steps act on each channel alone, so 8- and 16-bit images
//! look them up in a table of every value, built once per image. Alpha is
//! never touched. A gray image stays gray unless temperature or tint give
//! it a color, which makes it RGB.

use image::{DynamicImage, ImageBuffer, Pixel, Primitive};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::edit::Channel;
use crate::{Error, Result};

/// Most exposure either way, in hundredths of a stop: ±2 EV.
pub const MAX_EXPOSURE: i16 = 200;

/// Most contrast, saturation, temperature, or tint either way.
pub const MAX_LEVEL: i8 = 100;

/// How far full temperature moves the red and blue gains, before they are
/// scaled to keep gray's luminance.
const TEMPERATURE_GAIN: f32 = 0.3;

/// How far full tint moves the green gain, before the gains are scaled.
const TINT_GAIN: f32 = 0.2;

/// Rec. 709 weights of red, green, and blue in luminance and luma.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Pixels each parallel task adjusts.
const BAND: usize = 16_384;

/// The settings of one `Op::Adjust`, whole numbers so a document
/// serializes exactly. 0 leaves a setting as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Adjustments {
    /// Hundredths of a stop, −[`MAX_EXPOSURE`] to [`MAX_EXPOSURE`].
    pub exposure: i16,
    /// −100 (flat) to 100.
    pub contrast: i8,
    /// −100 (gray) to 100.
    pub saturation: i8,
    /// −100 (cooler, bluer) to 100 (warmer, redder).
    pub temperature: i8,
    /// −100 (greener) to 100 (more magenta).
    pub tint: i8,
}

impl Adjustments {
    /// Fails unless every setting is in range and one of them is not 0.
    pub fn validate(&self) -> Result<()> {
        let levels = [self.contrast, self.saturation, self.temperature, self.tint];
        if self.exposure.unsigned_abs() > MAX_EXPOSURE.unsigned_abs()
            || levels
                .iter()
                .any(|level| level.unsigned_abs() > MAX_LEVEL.unsigned_abs())
        {
            return Err(Error::InvalidEdit(
                "exposure goes up to 2 stops either way, the other adjustments up to 100",
            ));
        }
        if *self == Self::default() {
            return Err(Error::InvalidEdit(
                "an adjustment changes at least one setting",
            ));
        }
        Ok(())
    }

    /// Whether the white balance changes, which gives gray a color.
    pub fn colors(&self) -> bool {
        self.temperature != 0 || self.tint != 0
    }
}

/// Applies `adjustments` to `image`, which keeps its color type, except
/// that gray becomes RGB when the white balance changes. The settings are
/// not checked here; `Adjustments::validate` does that.
pub fn apply(image: DynamicImage, adjustments: Adjustments) -> DynamicImage {
    let tone = Tone::new(adjustments);
    let image = if adjustments.colors() {
        match image {
            DynamicImage::ImageLuma8(_) => DynamicImage::ImageRgb8(image.to_rgb8()),
            DynamicImage::ImageLumaA8(_) => DynamicImage::ImageRgba8(image.to_rgba8()),
            DynamicImage::ImageLuma16(_) => DynamicImage::ImageRgb16(image.to_rgb16()),
            DynamicImage::ImageLumaA16(_) => DynamicImage::ImageRgba16(image.to_rgba16()),
            other => other,
        }
    } else {
        image
    };
    match image {
        DynamicImage::ImageLuma8(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageLuma8(pixels)
        }
        DynamicImage::ImageLumaA8(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageLumaA8(pixels)
        }
        DynamicImage::ImageRgb8(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageRgb8(pixels)
        }
        DynamicImage::ImageRgba8(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageRgba8(pixels)
        }
        DynamicImage::ImageLuma16(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageLuma16(pixels)
        }
        DynamicImage::ImageLumaA16(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageLumaA16(pixels)
        }
        DynamicImage::ImageRgb16(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageRgb16(pixels)
        }
        DynamicImage::ImageRgba16(mut pixels) => {
            adjust_integer(&mut pixels, &tone);
            DynamicImage::ImageRgba16(pixels)
        }
        DynamicImage::ImageRgb32F(mut pixels) => {
            adjust_float(&mut pixels, &tone);
            DynamicImage::ImageRgb32F(pixels)
        }
        DynamicImage::ImageRgba32F(mut pixels) => {
            adjust_float(&mut pixels, &tone);
            DynamicImage::ImageRgba32F(pixels)
        }
        // `DynamicImage` is non-exhaustive; a future layout adjusts as RGBA.
        other => {
            let mut pixels = other.to_rgba32f();
            adjust_float(&mut pixels, &tone);
            DynamicImage::ImageRgba32F(pixels)
        }
    }
}

/// What the settings do to a sample, worked out once per image.
struct Tone {
    /// Linear gain of red, green, and blue, exposure included.
    gains: [f32; 3],
    /// The contrast curve's slope at mid-gray; `None` for no change.
    contrast: Option<f32>,
    /// How far channels move from the luma; `None` for no change.
    saturation: Option<f32>,
}

impl Tone {
    fn new(adjustments: Adjustments) -> Self {
        let level = |value: i8| f32::from(value) / 100.0;
        let temperature = level(adjustments.temperature);
        let tint = level(adjustments.tint);
        let raw = [
            1.0 + TEMPERATURE_GAIN * temperature,
            1.0 - TINT_GAIN * tint,
            1.0 - TEMPERATURE_GAIN * temperature,
        ];
        let luminance: f32 = raw
            .iter()
            .zip(LUMA)
            .map(|(gain, weight)| gain * weight)
            .sum();
        let exposure = (f32::from(adjustments.exposure) / 100.0).exp2();
        Self {
            gains: raw.map(|gain| gain / luminance * exposure),
            contrast: (adjustments.contrast != 0).then(|| level(adjustments.contrast).exp2()),
            saturation: (adjustments.saturation != 0).then(|| 1.0 + level(adjustments.saturation)),
        }
    }

    /// Steps 1 and 2 for a sample of `channel` (0 red, 1 green, 2 blue;
    /// gray uses 0, as all gains are equal for it), from 0 to 1.
    fn curve(&self, value: f32, channel: usize) -> f32 {
        let linear = srgb_to_linear(value.clamp(0.0, 1.0)) * self.gains[channel];
        let encoded = linear_to_srgb(linear.min(1.0));
        match self.contrast {
            Some(slope) => contrast(encoded, slope),
            None => encoded,
        }
    }
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// The contrast S-curve with slope `slope` at mid-gray.
fn contrast(value: f32, slope: f32) -> f32 {
    if value <= 0.5 {
        0.5 * (2.0 * value).powf(slope)
    } else {
        1.0 - 0.5 * (2.0 * (1.0 - value)).powf(slope)
    }
}

/// Step 3: moves each channel away from the luma by `factor`, kept
/// inside 0 to 1.
fn saturate(rgb: [f32; 3], factor: f32) -> [f32; 3] {
    let luma: f32 = rgb
        .iter()
        .zip(LUMA)
        .map(|(value, weight)| value * weight)
        .sum();
    rgb.map(|value| (luma + (value - luma) * factor).clamp(0.0, 1.0))
}

/// How many of `P`'s channels hold color: 3 for RGB, 1 for gray.
fn color_channels<P: Pixel>() -> usize {
    if P::CHANNEL_COUNT >= 3 { 3 } else { 1 }
}

/// Runs `change` on every pixel's samples, in parallel over bands.
fn each_pixel<P>(
    pixels: &mut ImageBuffer<P, Vec<P::Subpixel>>,
    change: impl Fn(&mut [P::Subpixel]) + Send + Sync,
) where
    P: Pixel,
    P::Subpixel: Send,
{
    let channels = usize::from(P::CHANNEL_COUNT);
    pixels
        .par_chunks_mut(channels * BAND)
        .for_each(|band| band.chunks_exact_mut(channels).for_each(&change));
}

/// Adjusts 8- or 16-bit pixels: steps 1 and 2 come from a table of every
/// value per channel, and without saturation that table holds the final
/// samples.
fn adjust_integer<P>(pixels: &mut ImageBuffer<P, Vec<P::Subpixel>>, tone: &Tone)
where
    P: Pixel,
    P::Subpixel: Channel + Into<usize> + Send + Sync,
{
    let max = P::Subpixel::DEFAULT_MAX_VALUE.to_f32();
    let colors = color_channels::<P>();
    let curves: Vec<Vec<f32>> = (0..colors)
        .map(|channel| {
            (0..=max as usize)
                .into_par_iter()
                .map(|value| tone.curve(value as f32 / max, channel))
                .collect()
        })
        .collect();
    match tone.saturation.filter(|_| colors == 3) {
        None => {
            let tables: Vec<Vec<P::Subpixel>> = curves
                .iter()
                .map(|curve| {
                    curve
                        .iter()
                        .map(|&value| P::Subpixel::from_f32(value * max))
                        .collect()
                })
                .collect();
            // Zipped with the tables, alpha is left out.
            each_pixel(pixels, |pixel| {
                for (sample, table) in pixel.iter_mut().zip(&tables) {
                    *sample = table[(*sample).into()];
                }
            });
        }
        Some(factor) => each_pixel(pixels, |pixel| {
            let rgb = saturate(
                [0, 1, 2].map(|channel| curves[channel][pixel[channel].into()]),
                factor,
            );
            for (sample, value) in pixel.iter_mut().zip(rgb) {
                *sample = P::Subpixel::from_f32(value * max);
            }
        }),
    }
}

/// Adjusts floating-point pixels, nominally 0 to 1, sample by sample:
/// they have too many values for a table.
fn adjust_float<P>(pixels: &mut ImageBuffer<P, Vec<f32>>, tone: &Tone)
where
    P: Pixel<Subpixel = f32>,
{
    let colors = color_channels::<P>();
    each_pixel(pixels, |pixel| {
        if colors == 1 {
            pixel[0] = tone.curve(pixel[0], 0);
            return;
        }
        let mut rgb = [0, 1, 2].map(|channel| tone.curve(pixel[channel], channel));
        if let Some(factor) = tone.saturation {
            rgb = saturate(rgb, factor);
        }
        pixel[..3].copy_from_slice(&rgb);
    });
}

#[cfg(test)]
mod tests {
    use image::{GrayAlphaImage, GrayImage, Luma, LumaA, Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    const DARK: [u8; 3] = [40, 40, 40];
    const MID: [u8; 3] = [128, 128, 128];
    const BRIGHT: [u8; 3] = [210, 210, 210];
    const ORANGE: [u8; 3] = [190, 110, 50];

    fn settings(change: impl FnOnce(&mut Adjustments)) -> Adjustments {
        let mut adjustments = Adjustments::default();
        change(&mut adjustments);
        adjustments
    }

    /// `pixel` after `adjustments`, in a one-pixel 8-bit RGB image.
    fn adjusted(pixel: [u8; 3], adjustments: Adjustments) -> [i32; 3] {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(1, 1, Rgb(pixel)));
        apply(image, adjustments)
            .to_rgb8()
            .get_pixel(0, 0)
            .0
            .map(i32::from)
    }

    fn luma([red, green, blue]: [i32; 3]) -> f32 {
        LUMA[0] * red as f32 + LUMA[1] * green as f32 + LUMA[2] * blue as f32
    }

    #[test]
    fn exposure_brightens_and_darkens() {
        for pixel in [DARK, MID, BRIGHT, ORANGE] {
            let before = pixel.map(i32::from);
            let up = adjusted(pixel, settings(|a| a.exposure = 100));
            let down = adjusted(pixel, settings(|a| a.exposure = -100));
            for channel in 0..3 {
                assert!(up[channel] > before[channel], "{pixel:?} → {up:?}");
                assert!(down[channel] < before[channel], "{pixel:?} → {down:?}");
            }
        }
        // One stop doubles the light: 18% gray (sRGB 118) becomes 36% (162).
        assert_eq!(adjusted([118; 3], settings(|a| a.exposure = 100)), [162; 3]);
        // Past white, light clips.
        assert_eq!(adjusted(BRIGHT, settings(|a| a.exposure = 200)), [255; 3]);
    }

    #[test]
    fn contrast_spreads_or_gathers_around_mid_gray() {
        let more = settings(|a| a.contrast = 60);
        let less = settings(|a| a.contrast = -60);
        assert!(adjusted(DARK, more)[0] < 40 && adjusted(DARK, less)[0] > 40);
        assert!(adjusted(BRIGHT, more)[0] > 210 && adjusted(BRIGHT, less)[0] < 210);
        for adjustments in [more, less] {
            assert_eq!(adjusted(MID, adjustments), [128; 3]);
            // Black and white stay where they are.
            assert_eq!(adjusted([0; 3], adjustments), [0; 3]);
            assert_eq!(adjusted([255; 3], adjustments), [255; 3]);
        }
    }

    #[test]
    fn saturation_moves_colors_from_or_to_gray() {
        let spread =
            |[red, green, blue]: [i32; 3]| red.max(green).max(blue) - red.min(green).min(blue);
        let before = spread(ORANGE.map(i32::from));
        let more = adjusted(ORANGE, settings(|a| a.saturation = 50));
        let less = adjusted(ORANGE, settings(|a| a.saturation = -50));
        assert!(
            spread(more) > before && spread(less) < before,
            "{more:?} {less:?}"
        );
        // The hue stays: red is still the most, blue the least.
        assert!(more[0] > more[1] && more[1] > more[2]);
        let gray = adjusted(ORANGE, settings(|a| a.saturation = -100));
        assert!(spread(gray) <= 1, "{gray:?}");
        assert_eq!(adjusted(MID, settings(|a| a.saturation = 100)), [128; 3]);
    }

    #[test]
    fn temperature_and_tint_tint_gray_and_keep_its_brightness() {
        let warmer = adjusted(MID, settings(|a| a.temperature = 50));
        let cooler = adjusted(MID, settings(|a| a.temperature = -50));
        let magenta = adjusted(MID, settings(|a| a.tint = 50));
        let green = adjusted(MID, settings(|a| a.tint = -50));
        assert!(warmer[0] > 128 && warmer[2] < 128, "{warmer:?}");
        assert!(cooler[0] < 128 && cooler[2] > 128, "{cooler:?}");
        assert!(
            magenta[1] < magenta[0] && magenta[1] < magenta[2],
            "{magenta:?}"
        );
        assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        for pixel in [warmer, cooler, magenta, green] {
            // Within a level or two: luminance is kept in linear light.
            assert!((luma(pixel) - 128.0).abs() < 2.5, "{pixel:?}");
        }
    }

    #[test]
    fn adjustments_that_change_nothing_or_too_much_are_refused() {
        assert!(Adjustments::default().validate().is_err());
        for bad in [
            settings(|a| a.exposure = MAX_EXPOSURE + 1),
            settings(|a| a.exposure = -MAX_EXPOSURE - 1),
            settings(|a| a.contrast = MAX_LEVEL + 1),
            settings(|a| a.saturation = i8::MIN),
            settings(|a| a.tint = -MAX_LEVEL - 1),
        ] {
            assert!(
                matches!(bad.validate(), Err(Error::InvalidEdit(_))),
                "{bad:?}"
            );
        }
        let extremes = Adjustments {
            exposure: -MAX_EXPOSURE,
            contrast: MAX_LEVEL,
            saturation: -MAX_LEVEL,
            temperature: MAX_LEVEL,
            tint: -MAX_LEVEL,
        };
        assert!(extremes.validate().is_ok());
    }

    #[test]
    fn every_sample_type_gets_the_same_curve() {
        let all = Adjustments {
            exposure: 40,
            contrast: 30,
            saturation: 40,
            temperature: 20,
            tint: -10,
        };
        let colors = RgbImage::from_fn(64, 4, |x, y| {
            Rgb([(x * 4) as u8, (y * 60 + 20) as u8, (255 - x * 3) as u8])
        });
        let eight = apply(DynamicImage::ImageRgb8(colors.clone()), all).to_rgb8();
        let deep = apply(
            DynamicImage::ImageRgb8(colors.clone()).to_rgb16().into(),
            all,
        );
        let float = apply(DynamicImage::ImageRgb8(colors).to_rgb32f().into(), all);
        assert!(matches!(deep, DynamicImage::ImageRgb16(_)));
        assert!(matches!(float, DynamicImage::ImageRgb32F(_)));
        for other in [deep.to_rgb8(), float.to_rgb8()] {
            for (a, b) in eight.as_raw().iter().zip(other.as_raw()) {
                assert!(a.abs_diff(*b) <= 1, "{a} vs {b}");
            }
        }
    }

    #[test]
    fn deep_gray_and_transparent_images_keep_their_layout() {
        let brighter = settings(|a| a.exposure = 50);
        let warmer = settings(|a| a.temperature = 60);

        let deep = DynamicImage::ImageRgb16(ImageBuffer::from_pixel(2, 2, Rgb([30_000u16; 3])));
        let DynamicImage::ImageRgb16(deep) = apply(deep, brighter) else {
            panic!("16-bit RGB changed its color type");
        };
        assert!(deep.get_pixel(1, 1).0.iter().all(|&value| value > 30_000));

        let clear =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, Rgba([100, 150, 200, 77])));
        let DynamicImage::ImageRgba8(clear) = apply(clear, warmer) else {
            panic!("RGBA changed its color type");
        };
        let pixel = clear.get_pixel(0, 1).0;
        assert_eq!(pixel[3], 77);
        assert!(pixel[0] > 100 && pixel[2] < 200, "{pixel:?}");

        // Gray stays gray until the white balance gives it a color.
        let gray = DynamicImage::ImageLuma8(GrayImage::from_pixel(2, 2, Luma([90])));
        let DynamicImage::ImageLuma8(lighter) = apply(gray.clone(), brighter) else {
            panic!("gray changed its color type for exposure");
        };
        assert!(lighter.get_pixel(0, 0).0[0] > 90);
        assert!(matches!(apply(gray, warmer), DynamicImage::ImageRgb8(_)));

        let gray_alpha =
            DynamicImage::ImageLumaA8(GrayAlphaImage::from_pixel(2, 2, LumaA([90, 12])));
        let DynamicImage::ImageLumaA8(kept) = apply(gray_alpha.clone(), brighter) else {
            panic!("gray with alpha changed its color type for exposure");
        };
        assert_eq!(kept.get_pixel(1, 0).0[1], 12);
        let deep_gray_alpha = DynamicImage::ImageLumaA16(gray_alpha.to_luma_alpha16());
        let DynamicImage::ImageRgba16(tinted) = apply(deep_gray_alpha, warmer) else {
            panic!("16-bit gray with alpha did not become 16-bit RGBA");
        };
        assert_eq!(tinted.get_pixel(0, 0).0[3], 12 * 257);

        let float =
            DynamicImage::ImageRgba32F(ImageBuffer::from_pixel(1, 1, Rgba([0.2, 0.2, 0.2, 0.5])));
        let DynamicImage::ImageRgba32F(float) = apply(float, brighter) else {
            panic!("32-bit RGBA changed its color type");
        };
        let pixel = float.get_pixel(0, 0).0;
        assert!(pixel[0] > 0.2 && pixel[3] == 0.5, "{pixel:?}");
    }
}
