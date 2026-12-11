//! Colors as picos shows them (DESIGN.md §6.10, "Eyedropper and palette"):
//! a pixel converted from its image's color profile to sRGB, as the
//! viewer's webview converts it for the screen; the HEX, RGB, and HSL forms
//! the color card copies; and palettes by median cut, with their image
//! strip.

use std::borrow::Cow;
use std::sync::Arc;

use image::{DynamicImage, GenericImageView, Rgb, RgbImage, RgbaImage};
use moxcms::{ColorProfile, Layout, Transform8BitExecutor, TransformOptions};

use crate::edit::{self, Filter};
use crate::{Error, Result};

/// The fewest and the most swatches a palette offers.
pub const MIN_SWATCHES: usize = 5;
pub const MAX_SWATCHES: usize = 12;

/// Pixels a palette is computed from at most: a larger image is scaled down
/// to this many first, which keeps median cut quick on any image.
pub const PALETTE_PIXELS: u64 = 1 << 16;

/// Side of each swatch in a palette's image strip, in pixels.
pub const STRIP_SWATCH: u32 = 120;

/// An 8-bit sRGB color with straight (not premultiplied) alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Color {
    pub const fn opaque([red, green, blue]: [u8; 3]) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: u8::MAX,
        }
    }

    pub const fn rgba(self) -> [u8; 4] {
        [self.red, self.green, self.blue, self.alpha]
    }

    pub const fn is_opaque(self) -> bool {
        self.alpha == u8::MAX
    }

    /// `#RRGGBB`, or `#RRGGBBAA` when not opaque.
    pub fn hex(self) -> String {
        let Self {
            red,
            green,
            blue,
            alpha,
        } = self;
        if self.is_opaque() {
            format!("#{red:02X}{green:02X}{blue:02X}")
        } else {
            format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
        }
    }

    /// `rgb(r, g, b)`, or `rgba(r, g, b, a)` with alpha from 0 to 1 when not
    /// opaque.
    pub fn rgb(self) -> String {
        let Self {
            red, green, blue, ..
        } = self;
        if self.is_opaque() {
            format!("rgb({red}, {green}, {blue})")
        } else {
            format!("rgba({red}, {green}, {blue}, {})", alpha_text(self.alpha))
        }
    }

    /// `hsl(h, s%, l%)`, or `hsla(h, s%, l%, a)` when not opaque.
    pub fn hsl(self) -> String {
        let (hue, saturation, lightness) = self.hsl_values();
        if self.is_opaque() {
            format!("hsl({hue}, {saturation}%, {lightness}%)")
        } else {
            format!(
                "hsla({hue}, {saturation}%, {lightness}%, {})",
                alpha_text(self.alpha)
            )
        }
    }

    /// Hue in whole degrees from 0 to 359 (a hue that rounds to 360 is 0),
    /// saturation and lightness in whole percent. Grays have hue and
    /// saturation 0.
    pub fn hsl_values(self) -> (u16, u8, u8) {
        let [red, green, blue] = [self.red, self.green, self.blue].map(|v| f64::from(v) / 255.0);
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let lightness = (max + min) / 2.0;
        let chroma = max - min;
        let percent = |value: f64| (value * 100.0).round().clamp(0.0, 100.0) as u8;
        if chroma == 0.0 {
            return (0, 0, percent(lightness));
        }
        let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
        let sector = if max == red {
            ((green - blue) / chroma).rem_euclid(6.0)
        } else if max == green {
            (blue - red) / chroma + 2.0
        } else {
            (red - green) / chroma + 4.0
        };
        let hue = (sector * 60.0).round() as u16 % 360;
        (hue, percent(saturation), percent(lightness))
    }
}

/// Alpha from 0 to 1 as CSS writes it, with up to three decimals, which
/// tell all 256 values apart: `0.5`, `0.502`, `0`.
fn alpha_text(alpha: u8) -> String {
    let thousandths = (f64::from(alpha) * 1000.0 / 255.0).round() as u32;
    match thousandths {
        1000 => "1".into(),
        0 => "0".into(),
        _ => format!("0.{thousandths:03}").trim_end_matches('0').into(),
    }
}

/// Converts 8-bit RGBA or RGB pixels from an image's color profile to
/// sRGB, as the webview converts the image for the screen (DESIGN.md §6.1,
/// item 7), so a picked color or a stitched image is the color the viewer
/// shows. moxcms stands in for the webview's color management: both apply
/// the profile's matrix and curves, or its perceptual tables.
pub struct ToSrgb(Option<Arc<Transform8BitExecutor>>);

impl ToSrgb {
    /// For RGBA pixels in `profile` (`render::Decoded::icc_profile`; `None`
    /// is sRGB). A profile moxcms cannot read or convert from counts as
    /// none, as a damaged profile does everywhere else in picos.
    pub fn new(profile: Option<&[u8]>) -> Self {
        Self::for_layout(profile, Layout::Rgba)
    }

    /// As [`ToSrgb::new`], for RGB pixels, without alpha.
    pub fn rgb(profile: Option<&[u8]>) -> Self {
        Self::for_layout(profile, Layout::Rgb)
    }

    fn for_layout(profile: Option<&[u8]>, layout: Layout) -> Self {
        let transform = profile.and_then(|profile| {
            let source = ColorProfile::new_from_slice(profile).ok()?;
            source
                .create_transform_8bit(
                    layout,
                    &ColorProfile::new_srgb(),
                    layout,
                    TransformOptions::default(),
                )
                .ok()
        });
        Self(transform)
    }

    /// Converts `pixels`, samples in the layout this was made for, in
    /// place; alpha stays as it is.
    pub fn convert(&self, pixels: &mut [u8]) {
        if self.0.is_some() {
            let source = pixels.to_vec();
            self.convert_into(&source, pixels);
        }
    }

    /// Writes `source`'s pixels, converted, to `target`, which must be as
    /// long; alpha stays as it is.
    pub fn convert_into(&self, source: &[u8], target: &mut [u8]) {
        // A transform fails only when the lengths differ or are not whole
        // pixels; the pixels are then copied as they are.
        match &self.0 {
            Some(transform) if transform.transform(source, target).is_ok() => {}
            _ => target.copy_from_slice(source),
        }
    }
}

/// Pixel (`x`, `y`) of `image` as the viewer shows it, converted to sRGB
/// by `to_srgb`; `None` outside the image.
pub fn sample(image: &DynamicImage, to_srgb: &ToSrgb, x: u32, y: u32) -> Option<Color> {
    if !image.in_bounds(x, y) {
        return None;
    }
    let mut pixel = image.get_pixel(x, y).0;
    to_srgb.convert(&mut pixel);
    let [red, green, blue, alpha] = pixel;
    Some(Color {
        red,
        green,
        blue,
        alpha,
    })
}

/// What a palette is computed from: `image` scaled down to at most
/// [`PALETTE_PIXELS`] by copying the nearest pixel (the code `Op::Resize`
/// uses), so it holds only colors the image has, then converted to sRGB
/// from `profile`.
pub fn palette_proxy(image: &DynamicImage, profile: Option<&[u8]>) -> Result<RgbaImage> {
    let (width, height) = image.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    let image = if pixels > PALETTE_PIXELS {
        let scale = (PALETTE_PIXELS as f64 / pixels as f64).sqrt();
        let scaled = |length: u32| ((f64::from(length) * scale) as u32).max(1);
        // Rounding a side of a very long image up to 1 could take the other
        // past the budget, so it is held to what the budget leaves it.
        let within = |length: u32, other: u32| {
            let most = u32::try_from(PALETTE_PIXELS / u64::from(other)).unwrap_or(u32::MAX);
            length.min(most).max(1)
        };
        let new_height = within(scaled(height), scaled(width));
        let new_width = within(scaled(width), new_height);
        Cow::Owned(edit::resize(image, new_width, new_height, Filter::Nearest)?)
    } else {
        Cow::Borrowed(image)
    };
    let mut proxy = image.to_rgba8();
    ToSrgb::new(profile).convert(&mut proxy);
    Ok(proxy)
}

/// One color of a palette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swatch {
    pub color: [u8; 3],
    /// The share of the pixels it stands for, from 0 to 1, counting only
    /// pixels that are not fully transparent.
    pub share: f64,
}

/// A distinct color and the number of pixels that have it.
#[derive(Debug, Clone, Copy)]
struct Counted {
    color: [u8; 3],
    count: u64,
}

/// A run of `Counted` colors that median cut treats as one box.
#[derive(Debug, Clone, Copy)]
struct ColorBox {
    start: usize,
    end: usize,
    count: u64,
    /// The channel (0 red, 1 green, 2 blue) whose values spread widest,
    /// and that spread.
    channel: usize,
    spread: u8,
}

impl ColorBox {
    fn new(colors: &[Counted], start: usize, end: usize) -> Self {
        let run = &colors[start..end];
        let spread = |channel: usize| {
            let values = run.iter().map(|counted| counted.color[channel]);
            values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
        };
        let spreads = [spread(0), spread(1), spread(2)];
        // The first widest, so ties go red, green, blue.
        let channel = (0..3)
            .rev()
            .max_by_key(|&channel| spreads[channel])
            .unwrap_or(0);
        Self {
            start,
            end,
            count: run.iter().map(|counted| counted.count).sum(),
            channel,
            spread: spreads[channel],
        }
    }

    /// How much splitting this box improves the palette: its pixels times
    /// its widest spread, so a large box of near-identical colors is left
    /// whole while a smaller one of distinct colors is split.
    fn priority(&self) -> u64 {
        self.count * u64::from(self.spread)
    }
}

/// `pixels` reduced to at most `count` colors by median cut (Heckbert,
/// 1982), ordered by how many pixels each stands for, most first. Fully
/// transparent pixels are left out; other pixels count with their color,
/// whatever their alpha. Each round splits the box with the most pixels
/// times widest spread, along that channel, at the pixels' median, between
/// two different values; a box of one color is never split, so an image
/// with fewer distinct colors gives fewer swatches. Each swatch is its
/// box's average. The result depends on the pixels' colors and counts
/// alone, never on their order, so it is the same every time.
pub fn median_cut(pixels: &RgbaImage, count: usize) -> Vec<Swatch> {
    let mut packed: Vec<u32> = pixels
        .pixels()
        .filter(|pixel| pixel[3] != 0)
        .map(|&image::Rgba([red, green, blue, _])| u32::from_be_bytes([0, red, green, blue]))
        .collect();
    if packed.is_empty() || count == 0 {
        return Vec::new();
    }
    let total = packed.len() as f64;
    packed.sort_unstable();
    let mut colors: Vec<Counted> = Vec::new();
    for value in packed {
        let [_, red, green, blue] = value.to_be_bytes();
        match colors.last_mut() {
            Some(last) if last.color == [red, green, blue] => last.count += 1,
            _ => colors.push(Counted {
                color: [red, green, blue],
                count: 1,
            }),
        }
    }

    let mut boxes = vec![ColorBox::new(&colors, 0, colors.len())];
    while boxes.len() < count {
        // The first box of the highest priority, so ties are settled the
        // same way every time; none when every box holds one color.
        let Some(index) = (0..boxes.len())
            .filter(|&index| boxes[index].spread > 0)
            .rev()
            .max_by_key(|&index| boxes[index].priority())
        else {
            break;
        };
        let (left, right) = split(&mut colors, boxes[index]);
        boxes[index] = left;
        boxes.push(right);
    }

    let mut swatches: Vec<(u64, [u8; 3])> = boxes
        .iter()
        .map(|color_box| {
            (
                color_box.count,
                average(&colors[color_box.start..color_box.end]),
            )
        })
        .collect();
    swatches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    swatches
        .into_iter()
        .map(|(pixels, color)| Swatch {
            color,
            share: pixels as f64 / total,
        })
        .collect()
}

/// Splits `color_box` along its widest channel at the median pixel, so
/// that every value at or below the median's goes left; when the median
/// has the highest value, only values below it go left. The spread is not
/// 0, so both halves hold a color.
fn split(colors: &mut [Counted], color_box: ColorBox) -> (ColorBox, ColorBox) {
    let channel = color_box.channel;
    let run = &mut colors[color_box.start..color_box.end];
    // The whole color breaks ties, so the order is the same every time.
    run.sort_unstable_by_key(|counted| (counted.color[channel], counted.color));
    let half = color_box.count.div_ceil(2);
    let mut seen = 0;
    let median = run
        .iter()
        .find(|counted| {
            seen += counted.count;
            seen >= half
        })
        .map_or(0, |counted| counted.color[channel]);
    let mut cut = run.partition_point(|counted| counted.color[channel] <= median);
    if cut == run.len() {
        cut = run.partition_point(|counted| counted.color[channel] < median);
    }
    let middle = color_box.start + cut;
    (
        ColorBox::new(colors, color_box.start, middle),
        ColorBox::new(colors, middle, color_box.end),
    )
}

/// The average of `colors`, weighted by their pixels, each channel rounded.
fn average(colors: &[Counted]) -> [u8; 3] {
    let pixels: u64 = colors.iter().map(|counted| counted.count).sum();
    let mut sums = [0u64; 3];
    for counted in colors {
        for (sum, value) in sums.iter_mut().zip(counted.color) {
            *sum += u64::from(value) * counted.count;
        }
    }
    sums.map(|sum| ((sum + pixels / 2) / pixels.max(1)) as u8)
}

/// A palette's image strip: `colors` side by side, each a square of
/// [`STRIP_SWATCH`] pixels. Takes 1 to [`MAX_SWATCHES`] colors.
pub fn strip(colors: &[[u8; 3]]) -> Result<RgbImage> {
    if colors.is_empty() || colors.len() > MAX_SWATCHES {
        return Err(Error::Encode(format!(
            "a palette strip holds 1 to {MAX_SWATCHES} colors, not {}",
            colors.len()
        )));
    }
    let width = STRIP_SWATCH * colors.len() as u32;
    Ok(RgbImage::from_fn(width, STRIP_SWATCH, |x, _| {
        Rgb(colors[(x / STRIP_SWATCH) as usize])
    }))
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::edit::Op;
    use crate::render::{self, tests::write_tagged_png};
    use crate::tiles::Pyramid;

    fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Color {
        Color {
            red,
            green,
            blue,
            alpha,
        }
    }

    /// An ICC `XYZType` holding one XYZ value as s15Fixed16 numbers.
    fn xyz_tag(xyz: [f64; 3]) -> Vec<u8> {
        let mut tag = b"XYZ \0\0\0\0".to_vec();
        for part in xyz {
            tag.extend_from_slice(&((part * 65536.0).round() as i32).to_be_bytes());
        }
        tag
    }

    /// The end-to-end suite's profile (`swappedProfile` in
    /// `e2e/fixtures.ts`): a version 2.1 display profile like sRGB, but
    /// with the red and blue colorants swapped and a plain 2.2 gamma. The
    /// viewer shows pure red under it as pure blue.
    fn swapped_profile() -> Vec<u8> {
        const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
        const RED: [f64; 3] = [0.436066, 0.222488, 0.013916];
        const GREEN: [f64; 3] = [0.385147, 0.716873, 0.097076];
        const BLUE: [f64; 3] = [0.143066, 0.060608, 0.714096];
        let name = b"picos red-blue swap\0";
        let mut desc = b"desc\0\0\0\0".to_vec();
        desc.extend_from_slice(&(name.len() as u32).to_be_bytes());
        desc.extend_from_slice(name);
        desc.extend_from_slice(&[0; 8 + 3 + 67]);
        // 2.2 as u8Fixed8.
        let gamma = b"curv\0\0\0\0\0\0\0\x01\x02\x33".to_vec();
        let tags: [(&[u8; 4], Vec<u8>); 9] = [
            (b"desc", desc),
            (b"cprt", b"text\0\0\0\0No copyright\0".to_vec()),
            (b"wtpt", xyz_tag(D50)),
            (b"rXYZ", xyz_tag(BLUE)),
            (b"gXYZ", xyz_tag(GREEN)),
            (b"bXYZ", xyz_tag(RED)),
            (b"rTRC", gamma.clone()),
            (b"gTRC", gamma.clone()),
            (b"bTRC", gamma),
        ];
        let mut table = (tags.len() as u32).to_be_bytes().to_vec();
        let mut data = Vec::new();
        let mut offset = 128 + 4 + 12 * tags.len();
        for (signature, mut tag) in tags {
            // Each tag starts on a 4-byte boundary.
            tag.resize(tag.len().div_ceil(4) * 4, 0);
            table.extend_from_slice(signature);
            table.extend_from_slice(&(offset as u32).to_be_bytes());
            table.extend_from_slice(&(tag.len() as u32).to_be_bytes());
            offset += tag.len();
            data.extend(tag);
        }
        let mut header = vec![0; 128];
        header[..4].copy_from_slice(&(offset as u32).to_be_bytes());
        header[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
        header[12..24].copy_from_slice(b"mntrRGB XYZ ");
        header[36..40].copy_from_slice(b"acsp");
        header[68..80].copy_from_slice(&xyz_tag(D50)[8..]);
        [header, table, data].concat()
    }

    fn near(color: Color, expected: [u8; 4]) -> bool {
        color
            .rgba()
            .iter()
            .zip(expected)
            .all(|(&got, want)| got.abs_diff(want) <= 2)
    }

    #[test]
    fn copies_hex_rgb_and_hsl_with_alpha_only_when_not_opaque() {
        let blue = Color::opaque([30, 144, 255]);
        assert_eq!(blue.hex(), "#1E90FF");
        assert_eq!(blue.rgb(), "rgb(30, 144, 255)");
        assert_eq!(blue.hsl(), "hsl(210, 100%, 56%)");

        let half = rgba(255, 0, 0, 128);
        assert_eq!(half.hex(), "#FF000080");
        assert_eq!(half.rgb(), "rgba(255, 0, 0, 0.502)");
        assert_eq!(half.hsl(), "hsla(0, 100%, 50%, 0.502)");
        assert_eq!(rgba(0, 0, 0, 0).rgb(), "rgba(0, 0, 0, 0)");
        assert_eq!(rgba(10, 20, 30, 51).rgb(), "rgba(10, 20, 30, 0.2)");
        // Every alpha but opaque reads as less than 1, and every one apart.
        assert_eq!(rgba(10, 20, 30, 254).rgb(), "rgba(10, 20, 30, 0.996)");
        assert_eq!(rgba(10, 20, 30, 1).rgb(), "rgba(10, 20, 30, 0.004)");
    }

    #[test]
    fn hues_round_to_whole_degrees_below_360() {
        assert_eq!(Color::opaque([255, 0, 0]).hsl_values(), (0, 100, 50));
        assert_eq!(Color::opaque([255, 255, 0]).hsl_values(), (60, 100, 50));
        assert_eq!(Color::opaque([0, 255, 0]).hsl_values(), (120, 100, 50));
        assert_eq!(Color::opaque([0, 0, 255]).hsl_values(), (240, 100, 50));
        assert_eq!(Color::opaque([255, 0, 255]).hsl_values(), (300, 100, 50));
        // 359.76° rounds to 360°, which is 0°; 359.06° stays below.
        assert_eq!(Color::opaque([255, 0, 1]).hsl_values(), (0, 100, 50));
        assert_eq!(Color::opaque([255, 0, 4]).hsl_values(), (359, 100, 50));
        assert_eq!(Color::opaque([255, 0, 1]).hsl(), "hsl(0, 100%, 50%)");
        // Grays have no hue or saturation.
        assert_eq!(Color::opaque([128, 128, 128]).hsl_values(), (0, 0, 50));
        assert_eq!(Color::opaque([0, 0, 0]).hsl_values(), (0, 0, 0));
        assert_eq!(Color::opaque([255, 255, 255]).hsl_values(), (0, 0, 100));
    }

    #[test]
    fn samples_reach_the_edges_and_nothing_beyond() {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(3, 2, |x, y| {
            Rgba([x as u8 * 100, y as u8 * 100, 7, 200 + x as u8])
        }));
        let srgb = ToSrgb::new(None);
        assert_eq!(sample(&image, &srgb, 0, 0), Some(rgba(0, 0, 7, 200)));
        assert_eq!(sample(&image, &srgb, 2, 1), Some(rgba(200, 100, 7, 202)));
        assert_eq!(sample(&image, &srgb, 3, 0), None);
        assert_eq!(sample(&image, &srgb, 0, 2), None);
        assert_eq!(sample(&image, &srgb, u32::MAX, u32::MAX), None);
    }

    #[test]
    fn samples_after_an_edit_read_the_edited_pixels() {
        let image = DynamicImage::ImageRgb8(RgbImage::from_fn(4, 2, |x, y| {
            Rgb([x as u8 * 60, y as u8 * 100, 0])
        }));
        let srgb = ToSrgb::new(None);
        let ops = [
            Op::Rotate90 { turns: 1 },
            Op::Crop {
                x: 0,
                y: 1,
                width: 2,
                height: 3,
            },
        ];
        // Turned clockwise to 2 × 4, then the top row cut off: the
        // original's top right pixel is now the bottom right one.
        let edited = edit::apply(image, &ops).unwrap();
        assert_eq!(edited.dimensions(), (2, 3));
        assert_eq!(
            sample(&edited, &srgb, 1, 2),
            Some(Color::opaque([180, 0, 0]))
        );
        assert_eq!(
            sample(&edited, &srgb, 0, 0),
            Some(Color::opaque([60, 100, 0]))
        );
        assert_eq!(sample(&edited, &srgb, 2, 0), None);
    }

    #[test]
    fn picked_pixels_take_the_profile_the_viewer_applies() {
        // Decoded and kept as the loupe's tiles are: what the viewer shows.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("swapped.png");
        let pixels = RgbaImage::from_fn(3, 1, |x, _| match x {
            0 => Rgba([255, 0, 0, 255]),
            1 => Rgba([128, 0, 0, 255]),
            _ => Rgba([255, 0, 0, 64]),
        });
        write_tagged_png(&path, DynamicImage::ImageRgba8(pixels), swapped_profile());
        let pyramid = Pyramid::new(render::decode_file(&path).unwrap());
        assert!(pyramid.icc_profile().is_some(), "the profile is read");
        let srgb = ToSrgb::new(pyramid.icc_profile());
        let full = pyramid.full();
        let picked = |x| sample(&full, &srgb, x, 0).unwrap();
        // Pure red shows as pure blue, as the end-to-end suite sees on
        // screen; half red is linearized with the profile's 2.2 gamma and
        // encoded with sRGB's curve, 129; alpha stays.
        assert!(near(picked(0), [0, 0, 255, 255]), "{:?}", picked(0));
        assert!(near(picked(1), [0, 0, 129, 255]), "{:?}", picked(1));
        assert!(near(picked(2), [0, 0, 255, 64]), "{:?}", picked(2));
        assert_eq!(picked(2).alpha, 64);
    }

    #[test]
    fn untagged_and_unreadable_profiles_leave_colors_as_they_are() {
        let mut pixel = [12, 34, 56, 78];
        ToSrgb::new(None).convert(&mut pixel);
        assert_eq!(pixel, [12, 34, 56, 78]);
        ToSrgb::new(Some(b"not a profile")).convert(&mut pixel);
        assert_eq!(pixel, [12, 34, 56, 78]);
    }

    /// Vertical bands of `colors`, each `width` pixels wide, `height` tall.
    fn bands(colors: &[([u8; 4], u32)], height: u32) -> RgbaImage {
        let width = colors.iter().map(|(_, width)| width).sum();
        RgbaImage::from_fn(width, height, |x, _| {
            let mut left = x;
            for &(color, band) in colors {
                if left < band {
                    return Rgba(color);
                }
                left -= band;
            }
            unreachable!("x is inside the image")
        })
    }

    fn colors(swatches: &[Swatch]) -> Vec<[u8; 3]> {
        swatches.iter().map(|swatch| swatch.color).collect()
    }

    #[test]
    fn flat_colors_come_back_exactly_ordered_by_coverage() {
        let image = bands(
            &[
                ([20, 200, 40, 255], 20),
                ([250, 250, 250, 255], 40),
                ([200, 30, 30, 255], 10),
                ([30, 30, 200, 255], 30),
            ],
            10,
        );
        let palette = median_cut(&image, 4);
        assert_eq!(
            colors(&palette),
            [[250, 250, 250], [30, 30, 200], [20, 200, 40], [200, 30, 30]]
        );
        let shares: Vec<f64> = palette.iter().map(|swatch| swatch.share).collect();
        assert_eq!(shares, [0.4, 0.3, 0.2, 0.1]);
        // More swatches than colors gives each color once.
        assert_eq!(colors(&median_cut(&image, 12)), colors(&palette));
        // Fewer: each swatch stands for some, and all pixels are counted.
        let two = median_cut(&image, 2);
        assert_eq!(two.len(), 2);
        assert!((two.iter().map(|swatch| swatch.share).sum::<f64>() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_large_image_is_scaled_without_inventing_colors() {
        let image = bands(
            &[
                ([255, 0, 0, 255], 300),
                ([0, 255, 0, 255], 200),
                ([0, 0, 255, 255], 100),
            ],
            400,
        );
        let proxy = palette_proxy(&DynamicImage::ImageRgba8(image), None).unwrap();
        let (width, height) = proxy.dimensions();
        assert!(u64::from(width) * u64::from(height) <= PALETTE_PIXELS);
        let palette = median_cut(&proxy, 6);
        assert_eq!(colors(&palette), [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        assert!((palette[0].share - 0.5).abs() < 0.01, "{palette:?}");

        // A very long image stays within the budget too.
        let long = DynamicImage::ImageRgb8(RgbImage::new(200_000, 1));
        let (width, height) = palette_proxy(&long, None).unwrap().dimensions();
        assert!(u64::from(width) * u64::from(height) <= PALETTE_PIXELS);
        assert_eq!(height, 1);
    }

    #[test]
    fn palettes_depend_on_the_colors_alone() {
        // A noisy image, and the same pixels in another order.
        let mut seed = 12_345_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        let noisy = RgbaImage::from_fn(64, 64, |_, _| Rgba([next(), next(), next(), 255]));
        let mut mirrored = noisy.clone();
        image::imageops::flip_horizontal_in_place(&mut mirrored);
        image::imageops::flip_vertical_in_place(&mut mirrored);
        for count in MIN_SWATCHES..=MAX_SWATCHES {
            let palette = median_cut(&noisy, count);
            assert_eq!(palette.len(), count);
            assert_eq!(palette, median_cut(&noisy, count));
            assert_eq!(palette, median_cut(&mirrored, count));
            assert!(
                palette
                    .windows(2)
                    .all(|pair| pair[0].share >= pair[1].share)
            );
        }
    }

    #[test]
    fn fully_transparent_pixels_are_left_out() {
        let image = bands(
            &[
                ([255, 255, 0, 0], 50),
                ([0, 0, 0, 255], 30),
                ([0, 128, 255, 100], 20),
            ],
            4,
        );
        let palette = median_cut(&image, 6);
        assert_eq!(colors(&palette), [[0, 0, 0], [0, 128, 255]]);
        assert_eq!(palette[0].share, 0.6);
        let clear = RgbaImage::from_pixel(8, 8, Rgba([9, 9, 9, 0]));
        assert!(median_cut(&clear, 6).is_empty());
    }

    #[test]
    fn strips_put_swatches_side_by_side() {
        let strip = strip(&[[255, 0, 0], [0, 255, 0], [0, 0, 255]]).unwrap();
        assert_eq!(strip.dimensions(), (3 * STRIP_SWATCH, STRIP_SWATCH));
        assert_eq!(strip.get_pixel(0, 0), &Rgb([255, 0, 0]));
        assert_eq!(
            strip.get_pixel(STRIP_SWATCH - 1, STRIP_SWATCH - 1),
            &Rgb([255, 0, 0])
        );
        assert_eq!(strip.get_pixel(STRIP_SWATCH, 0), &Rgb([0, 255, 0]));
        assert_eq!(strip.get_pixel(3 * STRIP_SWATCH - 1, 60), &Rgb([0, 0, 255]));
        assert!(super::strip(&[]).is_err());
        assert!(super::strip(&[[0; 3]; MAX_SWATCHES + 1]).is_err());
    }
}
