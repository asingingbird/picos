//! The picture as OCR reads it, and the pixels the models take from it
//! (DESIGN.md §6.9): flattening, crops, strips sampled along a line's axis,
//! resizing, and the input tensors.
//!
//! Every resize is nearest-neighbour unless it shrinks a detection tile more
//! than 2×, where blocks are averaged ([`area_resize`]): nearest sampling
//! skips whole rows then, and 14 px text in a 12 MP photo vanished from
//! detection. buddy, the reference, resizes the same way, so the models see
//! the same pixels.

use std::borrow::Cow;

use image::{DynamicImage, RgbImage};

/// A rectangle of a picture, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn of(image: &RgbImage) -> Self {
        Self {
            x: 0,
            y: 0,
            w: image.width(),
            h: image.height(),
        }
    }
}

/// `image` as OCR reads it: 8-bit RGB with its transparency laid over a
/// background its own ink stands out on.
///
/// Every model takes red, green and blue only, and a fully transparent pixel
/// is usually stored black, so black text on a transparent PNG (a logo, a
/// sticker, a design export) would read as black on black. Transparent
/// pixels take white under dark ink and black under light ink, chosen from
/// the mean luma of the pixels at least half opaque. Grey, 16-bit and float
/// pictures become 8-bit RGB. An 8-bit RGB picture is borrowed, not copied.
pub(crate) fn flatten(image: &DynamicImage) -> Cow<'_, RgbImage> {
    if let DynamicImage::ImageRgb8(rgb) = image {
        return Cow::Borrowed(rgb);
    }
    if !image.color().has_alpha() {
        return Cow::Owned(image.to_rgb8());
    }
    let rgba = match image {
        DynamicImage::ImageRgba8(rgba) => Cow::Borrowed(rgba),
        other => Cow::Owned(other.to_rgba8()),
    };
    let pixels = rgba.as_raw().as_chunks::<4>().0;
    let back = if pixels.iter().all(|p| p[3] == 255) {
        255.0
    } else {
        background(pixels)
    };
    let mut out = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        let a = f64::from(p[3]);
        if p[3] == 255 {
            out.extend_from_slice(&p[..3]);
            continue;
        }
        let keep = a / 255.0;
        let under = (255.0 - a) * back / 255.0;
        out.extend(
            p[..3]
                .iter()
                .map(|&c| (f64::from(c) * keep + under).round() as u8),
        );
    }
    Cow::Owned(RgbImage::from_raw(rgba.width(), rgba.height(), out).expect("three bytes a pixel"))
}

/// White (255) under dark ink, black (0) under light: from the mean luma of
/// the straight RGBA `pixels` at least half opaque.
fn background(pixels: &[[u8; 4]]) -> f64 {
    let (mut sum, mut count) = (0.0, 0u64);
    for p in pixels.iter().filter(|p| p[3] >= 128) {
        sum += 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
        count += 1;
    }
    if count == 0 || sum / (count as f64) < 128.0 {
        255.0
    } else {
        0.0
    }
}

/// The `width` × `height` upright strip that `quad` (a line's corners, x
/// then y: top-left, top-right, bottom-right, bottom-left of the strip)
/// covers in `image`, sampled bilinearly at pixel centres. Samples past the
/// picture's edge repeat its edge pixels.
pub(crate) fn crop_strip(image: &RgbImage, quad: &[f64; 8], width: u32, height: u32) -> RgbImage {
    let (ox, oy) = (quad[0], quad[1]);
    let (ax_x, ax_y) = (
        (quad[2] - quad[0]) / f64::from(width),
        (quad[3] - quad[1]) / f64::from(width),
    );
    let (ay_x, ay_y) = (
        (quad[6] - quad[0]) / f64::from(height),
        (quad[7] - quad[1]) / f64::from(height),
    );
    let (w, h) = (image.width() as i64, image.height() as i64);
    let stride = w as usize * 3;
    let raw = image.as_raw();
    let mut out = Vec::with_capacity(width as usize * height as usize * 3);
    for j in 0..height {
        let fj = f64::from(j) + 0.5;
        for i in 0..width {
            let fi = f64::from(i) + 0.5;
            // The source point under this strip pixel's centre, in
            // pixel-centre coordinates for the bilinear weights.
            let x = ox + ax_x * fi + ay_x * fj - 0.5;
            let y = oy + ax_y * fi + ay_y * fj - 0.5;
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let mut sample = [0.0f64; 3];
            for (dx, dy, weight) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ] {
                let px = (x0 + dx).clamp(0, w - 1) as usize;
                let py = (y0 + dy).clamp(0, h - 1) as usize;
                let p = &raw[py * stride + px * 3..][..3];
                for (s, &c) in sample.iter_mut().zip(p) {
                    *s += f64::from(c) * weight;
                }
            }
            out.extend(sample.map(|s| s.round() as u8));
        }
    }
    RgbImage::from_raw(width, height, out).expect("three bytes a pixel")
}

/// `rect` of `image` shrunk to `width` × `height` by averaging each block of
/// pixels it covers, rounding to the nearest level. For shrinking only.
pub(crate) fn area_resize(image: &RgbImage, rect: Rect, width: u32, height: u32) -> RgbImage {
    let (w, h) = (u64::from(rect.w), u64::from(rect.h));
    let xs: Vec<u32> = (0..=u64::from(width))
        .map(|i| (i * w / u64::from(width)) as u32)
        .collect();
    let ys: Vec<u32> = (0..=u64::from(height))
        .map(|j| (j * h / u64::from(height)) as u32)
        .collect();
    let stride = image.width() as usize * 3;
    let raw = image.as_raw();
    let mut out = Vec::with_capacity(width as usize * height as usize * 3);
    for j in 0..height as usize {
        let (y0, y1) = (ys[j], ys[j + 1].max(ys[j] + 1));
        for i in 0..width as usize {
            let (x0, x1) = (xs[i], xs[i + 1].max(xs[i] + 1));
            let mut sum = [0u64; 3];
            for y in y0..y1 {
                let start = (rect.y + y) as usize * stride + (rect.x + x0) as usize * 3;
                for p in raw[start..start + (x1 - x0) as usize * 3]
                    .as_chunks::<3>()
                    .0
                {
                    sum[0] += u64::from(p[0]);
                    sum[1] += u64::from(p[1]);
                    sum[2] += u64::from(p[2]);
                }
            }
            let n = u64::from((y1 - y0) * (x1 - x0));
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    RgbImage::from_raw(width, height, out).expect("three bytes a pixel")
}

/// The channel order and normalization a model's input takes.
#[derive(Clone, Copy)]
pub(crate) struct Normalize {
    /// Planes in B, G, R order rather than R, G, B.
    bgr: bool,
    mean: [f64; 3],
    std: [f64; 3],
}

const IMAGENET_MEAN: [f64; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f64; 3] = [0.229, 0.224, 0.225];

impl Normalize {
    /// Detection: planes B, G, R, each normalized with ImageNet's mean and
    /// std in that same plane order (PP-OCRv6's exported config).
    pub const DETECTION: Self = Self {
        bgr: true,
        mean: IMAGENET_MEAN,
        std: IMAGENET_STD,
    };
    /// Recognition: planes B, G, R, scaled to -1..1.
    pub const RECOGNITION: Self = Self {
        bgr: true,
        mean: [0.5; 3],
        std: [0.5; 3],
    };
    /// Layout: planes R, G, B with ImageNet's mean and std.
    pub const LAYOUT: Self = Self {
        bgr: false,
        mean: IMAGENET_MEAN,
        std: IMAGENET_STD,
    };
}

/// A model's input, 1 × 3 × `height` × `width` planes, from `rect` of `image`
/// resized to `width` × `height` by nearest neighbour (source pixel
/// `x * rect.w / width`), and turned 180° first when `turned`. Plane `k`
/// holds `(channel / 255 - mean[k]) / std[k]`, from a 256-entry table a plane.
pub(crate) fn tensor(
    image: &RgbImage,
    rect: Rect,
    width: u32,
    height: u32,
    turned: bool,
    n: Normalize,
) -> Vec<f32> {
    let mut table = [[0f32; 256]; 3];
    for (k, plane) in table.iter_mut().enumerate() {
        for (v, entry) in plane.iter_mut().enumerate() {
            *entry = ((v as f64 / 255.0 - n.mean[k]) / n.std[k]) as f32;
        }
    }
    let channels = if n.bgr { [2, 1, 0] } else { [0, 1, 2] };
    let plane = width as usize * height as usize;
    let mut out = vec![0f32; 3 * plane];
    let stride = image.width() as usize * 3;
    let raw = image.as_raw();
    let column: Vec<usize> = (0..u64::from(width))
        .map(|x| {
            let sx = (x * u64::from(rect.w) / u64::from(width)) as u32;
            let sx = if turned { rect.w - 1 - sx } else { sx };
            (rect.x + sx) as usize * 3
        })
        .collect();
    for y in 0..height {
        let sy = (u64::from(y) * u64::from(rect.h) / u64::from(height)) as u32;
        let sy = if turned { rect.h - 1 - sy } else { sy };
        let row = (rect.y + sy) as usize * stride;
        let o = y as usize * width as usize;
        for (x, &c) in column.iter().enumerate() {
            let p = &raw[row + c..row + c + 3];
            for k in 0..3 {
                out[k * plane + o + x] = table[k][usize::from(p[channels[k]])];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use image::{GrayImage, Luma, Rgb, Rgba, RgbaImage};

    use super::*;

    /// A 20 × 10 transparent picture with an opaque 6 × 4 block of `ink`.
    fn sticker(ink: u8) -> RgbaImage {
        RgbaImage::from_fn(20, 10, |x, y| {
            if (2..8).contains(&x) && (3..7).contains(&y) {
                Rgba([ink, ink, ink, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        })
    }

    #[test]
    fn dark_ink_on_transparency_gets_white_and_light_ink_black() {
        let dark = DynamicImage::ImageRgba8(sticker(10));
        let dark = flatten(&dark);
        assert_eq!(
            (dark.get_pixel(15, 1), dark.get_pixel(4, 4)),
            (&Rgb([255; 3]), &Rgb([10; 3]))
        );
        let light = DynamicImage::ImageRgba8(sticker(240));
        let light = flatten(&light);
        assert_eq!(
            (light.get_pixel(15, 1), light.get_pixel(4, 4)),
            (&Rgb([0; 3]), &Rgb([240; 3]))
        );
    }

    #[test]
    fn a_half_transparent_pixel_is_blended_over_the_background() {
        let mut p = sticker(0);
        p.put_pixel(15, 1, Rgba([0, 0, 0, 128]));
        // Half black over white.
        let flat = DynamicImage::ImageRgba8(p);
        let flat = flatten(&flat);
        assert!((i32::from(flat.get_pixel(15, 1)[0]) - 127).abs() <= 1);
    }

    #[test]
    fn an_rgb_picture_is_borrowed_and_an_opaque_rgba_one_keeps_its_colours() {
        let rgb = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 4, Rgb([1, 2, 3])));
        assert!(matches!(flatten(&rgb), Cow::Borrowed(_)));
        let rgba = DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255])));
        assert_eq!(flatten(&rgba).get_pixel(0, 0), &Rgb([1, 2, 3]));
    }

    #[test]
    fn a_grey_picture_becomes_grey_rgb() {
        let grey = DynamicImage::ImageLuma8(GrayImage::from_pixel(4, 4, Luma([90])));
        assert_eq!(flatten(&grey).get_pixel(1, 1), &Rgb([90, 90, 90]));
    }

    /// A 300 × 200 white picture with a dark bar 160 long and 10 thick at
    /// `degrees`, its upper half grey.
    fn tilted_bar(degrees: f64) -> RgbImage {
        let (s, c) = degrees.to_radians().sin_cos();
        RgbImage::from_fn(300, 200, |x, y| {
            let (dx, dy) = (f64::from(x) + 0.5 - 150.0, f64::from(y) + 0.5 - 100.0);
            let (along, across) = (dx * c + dy * s, -dx * s + dy * c);
            if along.abs() <= 80.0 && across.abs() <= 5.0 {
                let v = if across < 0.0 { 128 } else { 0 };
                Rgb([v, v, 0])
            } else {
                Rgb([255; 3])
            }
        })
    }

    #[test]
    fn crop_strip_samples_a_tilted_bar_into_an_upright_strip() {
        let bar = tilted_bar(12.0);
        // The bar's rectangle, corners as the strip reads them.
        let (s, c) = 12f64.to_radians().sin_cos();
        let corner = |a: f64, t: f64| [150.0 + a * c - t * s, 100.0 + a * s + t * c];
        let [tl, tr, br, bl] = [
            corner(-80.0, -5.0),
            corner(80.0, -5.0),
            corner(80.0, 5.0),
            corner(-80.0, 5.0),
        ];
        let quad = [tl[0], tl[1], tr[0], tr[1], br[0], br[1], bl[0], bl[1]];
        let strip = crop_strip(&bar, &quad, 64, 8);
        assert_eq!(strip.dimensions(), (64, 8));
        // Rows run along the bar: the top rows grey, the bottom rows black.
        for x in 4..60 {
            assert!((i32::from(strip.get_pixel(x, 1)[0]) - 128).abs() <= 40);
            assert!(i32::from(strip.get_pixel(x, 6)[0]) <= 40);
        }
    }

    #[test]
    fn area_resize_averages_each_block() {
        let image = RgbImage::from_fn(4, 2, |x, y| {
            Rgb([(x * 40 + y * 20) as u8, 100, (y * 200) as u8])
        });
        let small = area_resize(&image, Rect::of(&image), 2, 1);
        assert_eq!(small.dimensions(), (2, 1));
        // Left block: x 0-1, both rows: (0 + 40 + 20 + 60) / 4.
        assert_eq!(small.get_pixel(0, 0)[0], 30);
        assert_eq!(small.get_pixel(1, 0)[0], 110);
        assert_eq!(small.get_pixel(0, 0)[2], 100);
    }

    #[test]
    fn a_thin_stroke_survives_area_resizing_where_nearest_loses_it() {
        let mut image = RgbImage::from_pixel(40, 40, Rgb([255; 3]));
        for x in 0..40 {
            image.put_pixel(x, 21, Rgb([0; 3]));
        }
        let area = area_resize(&image, Rect::of(&image), 10, 10);
        assert!(area.get_pixel(5, 5)[0] < 200);
        // Nearest takes rows 0, 4, 8, ...: never row 21.
        let nearest = tensor(
            &image,
            Rect::of(&image),
            10,
            10,
            false,
            Normalize::RECOGNITION,
        );
        assert!(nearest.iter().all(|&v| v == 1.0));
    }

    /// Fills a picture with distinct channel values, so a swapped or shifted
    /// channel cannot go unnoticed.
    fn filled(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            let v = (y * width + x) * 7;
            Rgb([
                (v % 256) as u8,
                ((v * 3 + 50) % 256) as u8,
                ((v * 5 + 90) % 256) as u8,
            ])
        })
    }

    #[test]
    fn tensors_hold_each_plane_in_the_models_order_and_normalization() {
        let image = filled(64, 20);
        let rect = Rect {
            x: 9,
            y: 4,
            w: 23,
            h: 7,
        };
        for (n, order, mean, std) in [
            (Normalize::DETECTION, [2, 1, 0], IMAGENET_MEAN, IMAGENET_STD),
            (Normalize::RECOGNITION, [2, 1, 0], [0.5; 3], [0.5; 3]),
            (Normalize::LAYOUT, [0, 1, 2], IMAGENET_MEAN, IMAGENET_STD),
        ] {
            let t = tensor(&image, rect, 23, 7, false, n);
            let plane = 23 * 7;
            for y in 0..7u32 {
                for x in 0..23u32 {
                    let p = image.get_pixel(rect.x + x, rect.y + y);
                    for k in 0..3 {
                        let expected = ((f64::from(p[order[k]]) / 255.0 - mean[k]) / std[k]) as f32;
                        assert_eq!(t[k * plane + (y * 23 + x) as usize], expected);
                    }
                }
            }
        }
    }

    #[test]
    fn a_turned_tensor_reads_the_rect_rotated_then_resized() {
        let image = filled(37, 5);
        let rect = Rect::of(&image);
        let rotated = image::imageops::rotate180(&image);
        for (w, h) in [(37, 5), (16, 48), (80, 3)] {
            assert_eq!(
                tensor(&image, rect, w, h, true, Normalize::RECOGNITION),
                tensor(&rotated, rect, w, h, false, Normalize::RECOGNITION)
            );
        }
    }

    #[test]
    fn nearest_resizing_takes_the_pixel_at_x_times_the_scale() {
        let image = filled(10, 3);
        let t = tensor(&image, Rect::of(&image), 4, 2, false, Normalize::LAYOUT);
        // Columns 0, 2, 5, 7 of rows 0 and 1.
        for (o, (x, y)) in [
            (0, 0),
            (2, 0),
            (5, 0),
            (7, 0),
            (0, 1),
            (2, 1),
            (5, 1),
            (7, 1),
        ]
        .into_iter()
        .enumerate()
        {
            let expected = ((f64::from(image.get_pixel(x, y)[0]) / 255.0 - 0.485) / 0.229) as f32;
            assert_eq!(t[o], expected);
        }
    }
}
