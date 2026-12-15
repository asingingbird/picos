//! The editing model (DESIGN.md §5.5, §6.2): a document is its source image
//! plus an ordered list of operations and an undo cursor. Nothing touches
//! the source file; [`apply`] bakes the operations into pixels for a
//! preview or an export.

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageBuffer, Pixel};
use serde::{Deserialize, Serialize};

use crate::adjust::{self, Adjustments};
use crate::annotate::{self, Shape};
use crate::watermark::{self, Watermark};
use crate::{Error, Result};

/// Longest side an operation may produce: JPEG's limit, and far past any
/// camera's.
pub const MAX_SIDE: u32 = 65_535;

/// Most pixels an operation may produce: 1 GiB at 8-bit RGBA.
pub const MAX_PIXELS: u64 = 1 << 28;

/// Largest straightening turn either way, in tenths of a degree.
pub const MAX_STRAIGHTEN: i16 = 450;

/// How `Op::Resize` resamples (DESIGN.md §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    Lanczos3,
    CatmullRom,
    Bilinear,
    /// Copies the nearest pixel, for pixel art.
    Nearest,
}

/// One editing step, applied to the pixels the steps before it produce.
/// Serializes with a `kind` tag, e.g. `{"kind":"rotate90","turns":1}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Op {
    /// Quarter turns clockwise: 1, 2, or 3.
    Rotate90 { turns: u8 },
    /// Mirrors left to right when `horizontal`, else top to bottom.
    Flip { horizontal: bool },
    /// Keeps the rectangle at `x`, `y` of the image so far.
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// Turns by `tenths` tenths of a degree clockwise (negative turns
    /// counterclockwise), up to [`MAX_STRAIGHTEN`] either way, and keeps
    /// the largest centered part with the image's own proportions, so no
    /// corner is left empty.
    Straighten { tenths: i16 },
    /// Scales to exactly `width` × `height`.
    Resize {
        width: u32,
        height: u32,
        filter: Filter,
    },
    /// Draws what the annotate tool drew (DESIGN.md §6.4): redactions and
    /// magnifier discs from `shapes`, then everything else from `svg`, the
    /// SVG document the UI made of them, in pixels of this image. Keeps
    /// the size; a gray image becomes RGB so colors stay colors.
    Annotate { shapes: Vec<Shape>, svg: String },
    /// Changes light and color (DESIGN.md §6.10, "Light adjustments"),
    /// e.g. `{"kind":"adjust","exposure":50,"contrast":0,"saturation":0,
    /// "temperature":0,"tint":0}`. Keeps the size; a gray image becomes
    /// RGB only when the white balance changes.
    Adjust(Adjustments),
    /// Draws a line of text or an image over the image (DESIGN.md §6.10,
    /// "Watermark"), every length a share of this image's size. Keeps the
    /// size; a gray image becomes RGB when the mark has color.
    Watermark(Watermark),
}

impl Op {
    /// The size this operation turns a `width` × `height` image into, or
    /// why it cannot apply to one.
    pub fn output_size(&self, (width, height): (u32, u32)) -> Result<(u32, u32)> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidEdit("the image is empty"));
        }
        match *self {
            Op::Rotate90 { turns: 1 | 3 } => Ok((height, width)),
            Op::Rotate90 { turns: 2 } => Ok((width, height)),
            Op::Rotate90 { .. } => Err(Error::InvalidEdit("a rotation turns 1 to 3 times")),
            Op::Flip { .. } => Ok((width, height)),
            Op::Crop {
                x,
                y,
                width: crop_width,
                height: crop_height,
            } => {
                let inside = |start: u32, length: u32, limit: u32| {
                    length > 0 && start.checked_add(length).is_some_and(|end| end <= limit)
                };
                if inside(x, crop_width, width) && inside(y, crop_height, height) {
                    Ok((crop_width, crop_height))
                } else {
                    Err(Error::InvalidEdit(
                        "the crop must be a non-empty part of the image",
                    ))
                }
            }
            Op::Straighten { tenths } => {
                if tenths != 0 && tenths.unsigned_abs() <= MAX_STRAIGHTEN.unsigned_abs() {
                    Ok(straightened_size((width, height), tenths))
                } else {
                    Err(Error::InvalidEdit(
                        "a straightening turns up to 45° either way",
                    ))
                }
            }
            Op::Resize {
                width: new_width,
                height: new_height,
                ..
            } => {
                let sides =
                    (1..=MAX_SIDE).contains(&new_width) && (1..=MAX_SIDE).contains(&new_height);
                if sides && u64::from(new_width) * u64::from(new_height) <= MAX_PIXELS {
                    Ok((new_width, new_height))
                } else {
                    Err(Error::InvalidEdit("the new size is empty or too large"))
                }
            }
            Op::Annotate {
                ref shapes,
                ref svg,
            } => annotate::validate(shapes, svg).map(|()| (width, height)),
            Op::Adjust(adjustments) => adjustments.validate().map(|()| (width, height)),
            Op::Watermark(ref watermark) => watermark.validate().map(|()| (width, height)),
        }
    }
}

/// The size of the part [`Op::Straighten`] keeps of a `width` × `height`
/// image. A centered `w·s` × `h·s` rectangle turned back by the angle must
/// fit the image, so its bounding box `s·(w·cos + h·sin)` ×
/// `s·(w·sin + h·cos)` must, which bounds the scale `s`.
fn straightened_size((width, height): (u32, u32), tenths: i16) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width, height);
    }
    let (sin, cos) = (f64::from(tenths.unsigned_abs()) / 10.0)
        .to_radians()
        .sin_cos();
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = (w / (w * cos + h * sin)).min(h / (w * sin + h * cos));
    let side = |length: f64| ((length * scale).floor() as u32).max(1);
    (side(w), side(h))
}

/// A rectangle as fractions of an image's width and height, so the UI can
/// name a crop without knowing the exact pixel size it will apply to, and
/// learn where a watermark lands (`watermark::area`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// The [`Op::Crop`] keeping this area of a `width` × `height` image,
    /// rounded to whole pixels and kept inside the image. With an `aspect`
    /// of `(w, h)`, the height is the one nearest `w:h` for the width, and
    /// the crop stays centered where the area was.
    pub fn crop(self, (width, height): (u32, u32), aspect: Option<(u32, u32)>) -> Op {
        let (width, height) = (width.max(1), height.max(1));
        let span = |start: f64, length: f64, limit: u32| {
            let start = if start.is_finite() { start } else { 0.0 };
            let length = if length.is_finite() { length } else { 1.0 };
            let limit = f64::from(limit);
            let first = (start * limit).round().clamp(0.0, limit - 1.0);
            let end = ((start + length) * limit).round().clamp(first + 1.0, limit);
            (first as u32, (end - first) as u32)
        };
        let (mut x, mut crop_width) = span(self.x, self.width, width);
        let (mut y, mut crop_height) = span(self.y, self.height, height);
        if let Some((w, h)) = aspect.filter(|&(w, h)| w > 0 && h > 0) {
            let (w, h) = (f64::from(w), f64::from(h));
            let tall = (f64::from(crop_width) * h / w).round().max(1.0);
            let (new_width, new_height) = if tall <= f64::from(height) {
                (crop_width, tall as u32)
            } else {
                let wide = (f64::from(height) * w / h)
                    .round()
                    .clamp(1.0, f64::from(width));
                (wide as u32, height)
            };
            // Recenter on the area's center, then keep inside the image.
            let recenter = |start: u32, old: u32, new: u32, limit: u32| {
                let center = f64::from(start) + f64::from(old) / 2.0;
                (center - f64::from(new) / 2.0)
                    .round()
                    .clamp(0.0, f64::from(limit - new)) as u32
            };
            x = recenter(x, crop_width, new_width, width);
            y = recenter(y, crop_height, new_height, height);
            (crop_width, crop_height) = (new_width, new_height);
        }
        Op::Crop {
            x,
            y,
            width: crop_width,
            height: crop_height,
        }
    }
}

/// A source image's operations, with an undo cursor through them.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    source: (u32, u32),
    ops: Vec<Op>,
    /// `sizes[i]` is the image's size after `ops[i]`.
    sizes: Vec<(u32, u32)>,
    /// How many of `ops` are in effect; the rest can be redone.
    applied: usize,
}

impl Document {
    /// A document with no operations, for a source of this size.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            source: (width, height),
            ops: Vec::new(),
            sizes: Vec::new(),
            applied: 0,
        }
    }

    /// The operations in effect, oldest first.
    pub fn ops(&self) -> &[Op] {
        &self.ops[..self.applied]
    }

    /// The image's size after the operations in effect.
    pub fn size(&self) -> (u32, u32) {
        self.applied
            .checked_sub(1)
            .map_or(self.source, |last| self.sizes[last])
    }

    /// Adds `op` after the operations in effect, dropping any that were
    /// undone. Fails, changing nothing, when `op` cannot apply at the
    /// current size.
    pub fn push(&mut self, op: Op) -> Result<()> {
        let size = op.output_size(self.size())?;
        self.ops.truncate(self.applied);
        self.sizes.truncate(self.applied);
        self.ops.push(op);
        self.sizes.push(size);
        self.applied += 1;
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }

    pub fn can_redo(&self) -> bool {
        self.applied < self.ops.len()
    }

    /// Takes back the last operation in effect; `false` when there is none.
    pub fn undo(&mut self) -> bool {
        let undone = self.can_undo();
        if undone {
            self.applied -= 1;
        }
        undone
    }

    /// Puts back the last operation undone; `false` when there is none.
    pub fn redo(&mut self) -> bool {
        let redone = self.can_redo();
        if redone {
            self.applied += 1;
        }
        redone
    }

    /// Drops every operation, undone ones included.
    pub fn clear(&mut self) {
        self.ops.clear();
        self.sizes.clear();
        self.applied = 0;
    }
}

/// Applies `ops` to `image` in order. Pixels keep their color type, so a
/// 16-bit image stays 16-bit, except that an annotation, an adjustment of
/// the white balance, or a watermark with color turns gray into RGB. Fails
/// when an operation does not fit the image it receives.
pub fn apply(mut image: DynamicImage, ops: &[Op]) -> Result<DynamicImage> {
    for op in ops {
        let size = match op {
            // Drawing checks all that `output_size` would, so the SVG is
            // parsed once rather than twice.
            Op::Annotate { .. } | Op::Watermark(_) => (image.width(), image.height()),
            _ => op.output_size((image.width(), image.height()))?,
        };
        image = match *op {
            Op::Rotate90 { turns: 1 } => image.rotate90(),
            Op::Rotate90 { turns: 2 } => image.rotate180(),
            Op::Rotate90 { .. } => image.rotate270(),
            Op::Flip { horizontal: true } => image.fliph(),
            Op::Flip { horizontal: false } => image.flipv(),
            Op::Crop {
                x,
                y,
                width,
                height,
            } => image.crop_imm(x, y, width, height),
            Op::Resize {
                width,
                height,
                filter,
            } => resize(&image, width, height, filter)?,
            Op::Straighten { tenths } => straighten(&image, tenths, size),
            Op::Annotate {
                ref shapes,
                ref svg,
            } => annotate::render(image, shapes, svg)?,
            Op::Adjust(adjustments) => adjust::apply(image, adjustments),
            Op::Watermark(ref watermark) => watermark::apply(image, watermark)?,
        };
    }
    Ok(image)
}

/// `image` scaled to exactly `width` × `height` with `filter`, keeping its
/// color type; palettes scale their proxy with it too (`color`).
pub(crate) fn resize(
    image: &DynamicImage,
    width: u32,
    height: u32,
    filter: Filter,
) -> Result<DynamicImage> {
    let algorithm = match filter {
        Filter::Lanczos3 => ResizeAlg::Convolution(FilterType::Lanczos3),
        Filter::CatmullRom => ResizeAlg::Convolution(FilterType::CatmullRom),
        Filter::Bilinear => ResizeAlg::Convolution(FilterType::Bilinear),
        Filter::Nearest => ResizeAlg::Nearest,
    };
    let mut target = DynamicImage::new(width, height, image.color());
    Resizer::new().resize(
        image,
        &mut target,
        &ResizeOptions::new().resize_alg(algorithm),
    )?;
    Ok(target)
}

/// Turns `image` by `tenths` tenths of a degree clockwise into a centered
/// `size`, sampling bilinearly; the color type stays as it was.
fn straighten(image: &DynamicImage, tenths: i16, size: (u32, u32)) -> DynamicImage {
    let angle = (f64::from(tenths) / 10.0).to_radians();
    match image {
        DynamicImage::ImageLuma8(buffer) => DynamicImage::ImageLuma8(turn(buffer, angle, size)),
        DynamicImage::ImageLumaA8(buffer) => DynamicImage::ImageLumaA8(turn(buffer, angle, size)),
        DynamicImage::ImageRgb8(buffer) => DynamicImage::ImageRgb8(turn(buffer, angle, size)),
        DynamicImage::ImageRgba8(buffer) => DynamicImage::ImageRgba8(turn(buffer, angle, size)),
        DynamicImage::ImageLuma16(buffer) => DynamicImage::ImageLuma16(turn(buffer, angle, size)),
        DynamicImage::ImageLumaA16(buffer) => DynamicImage::ImageLumaA16(turn(buffer, angle, size)),
        DynamicImage::ImageRgb16(buffer) => DynamicImage::ImageRgb16(turn(buffer, angle, size)),
        DynamicImage::ImageRgba16(buffer) => DynamicImage::ImageRgba16(turn(buffer, angle, size)),
        DynamicImage::ImageRgb32F(buffer) => DynamicImage::ImageRgb32F(turn(buffer, angle, size)),
        DynamicImage::ImageRgba32F(buffer) => DynamicImage::ImageRgba32F(turn(buffer, angle, size)),
        // `DynamicImage` is non-exhaustive; a future layout turns as RGBA.
        other => DynamicImage::ImageRgba32F(turn(&other.to_rgba32f(), angle, size)),
    }
}

/// A channel value that bilinear sampling can average.
pub(crate) trait Channel: image::Primitive {
    fn to_f32(self) -> f32;
    fn from_f32(value: f32) -> Self;
}

impl Channel for u8 {
    fn to_f32(self) -> f32 {
        f32::from(self)
    }
    fn from_f32(value: f32) -> Self {
        value.round().clamp(0.0, f32::from(u8::MAX)) as u8
    }
}

impl Channel for u16 {
    fn to_f32(self) -> f32 {
        f32::from(self)
    }
    fn from_f32(value: f32) -> Self {
        value.round().clamp(0.0, f32::from(u16::MAX)) as u16
    }
}

impl Channel for f32 {
    fn to_f32(self) -> f32 {
        self
    }
    fn from_f32(value: f32) -> Self {
        value
    }
}

/// Each output pixel's center, turned back by `angle` about the centers of
/// both images, lands in `source`, which is sampled there bilinearly.
fn turn<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    angle: f64,
    (width, height): (u32, u32),
) -> ImageBuffer<P, Vec<P::Subpixel>>
where
    P: Pixel,
    P::Subpixel: Channel,
{
    let (sin, cos) = angle.sin_cos();
    let (source_x, source_y) = (
        f64::from(source.width()) / 2.0,
        f64::from(source.height()) / 2.0,
    );
    let (center_x, center_y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);

    let mut output = ImageBuffer::<P, Vec<P::Subpixel>>::new(width, height);
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let u = f64::from(x) + 0.5 - center_x;
        let v = f64::from(y) + 0.5 - center_y;
        sample(
            source,
            source_x + u * cos + v * sin - 0.5,
            source_y - u * sin + v * cos - 0.5,
            pixel,
        );
    }
    output
}

/// Sets `pixel` to `source` sampled bilinearly at `at_x`, `at_y`, counted
/// in pixels from the first pixel's center and clamped to the image.
pub(crate) fn sample<P>(
    source: &ImageBuffer<P, Vec<P::Subpixel>>,
    at_x: f64,
    at_y: f64,
    pixel: &mut P,
) where
    P: Pixel,
    P::Subpixel: Channel,
{
    let (width, height) = source.dimensions();
    let (columns, rows) = (width as usize, height as usize);
    let channels = usize::from(P::CHANNEL_COUNT);
    let samples = source.as_raw();
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let at_x = at_x.clamp(0.0, f64::from(width - 1));
    let at_y = at_y.clamp(0.0, f64::from(height - 1));
    let (left, top) = (at_x.floor(), at_y.floor());
    let (across, down) = ((at_x - left) as f32, (at_y - top) as f32);
    let (left, top) = (left as usize, top as usize);
    let (right, bottom) = ((left + 1).min(columns - 1), (top + 1).min(rows - 1));
    let index = |column: usize, row: usize| (row * columns + column) * channels;
    let corners = [
        index(left, top),
        index(right, top),
        index(left, bottom),
        index(right, bottom),
    ];
    for (channel, value) in pixel.channels_mut().iter_mut().enumerate() {
        let sample = |corner: usize| samples[corners[corner] + channel].to_f32();
        let upper = lerp(sample(0), sample(1), across);
        let lower = lerp(sample(2), sample(3), across);
        *value = P::Subpixel::from_f32(lerp(upper, lower, down));
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    const ROTATE: Op = Op::Rotate90 { turns: 1 };
    const CROP: Op = Op::Crop {
        x: 10,
        y: 20,
        width: 100,
        height: 50,
    };

    /// Each pixel holds its own position, so moved pixels show where from.
    fn positions(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            Rgb([x as u8, y as u8, 0])
        }))
    }

    #[test]
    fn undo_and_redo_move_through_the_operations() {
        let mut document = Document::new(400, 200);
        assert!(!document.can_undo() && !document.undo());
        document.push(ROTATE).unwrap();
        document.push(CROP).unwrap();
        assert_eq!(document.ops(), &[ROTATE, CROP]);
        assert_eq!(document.size(), (100, 50));

        assert!(document.undo());
        assert_eq!(
            (document.ops(), document.size()),
            (&[ROTATE][..], (200, 400))
        );
        assert!(document.can_redo() && document.redo());
        assert_eq!(document.size(), (100, 50));
        assert!(!document.redo());

        // A new operation after an undo drops the undone one.
        document.undo();
        document.push(Op::Flip { horizontal: true }).unwrap();
        assert_eq!(document.ops(), &[ROTATE, Op::Flip { horizontal: true }]);
        assert!(!document.can_redo());

        document.clear();
        assert_eq!((document.ops(), document.size()), (&[][..], (400, 200)));
        assert!(!document.can_undo() && !document.can_redo());
    }

    #[test]
    fn operations_that_do_not_fit_are_refused_and_change_nothing() {
        let mut document = Document::new(100, 60);
        for op in [
            Op::Rotate90 { turns: 0 },
            Op::Rotate90 { turns: 4 },
            CROP, // 10 + 100 is wider than 100
            Op::Crop {
                x: 0,
                y: 0,
                width: 0,
                height: 10,
            },
            Op::Crop {
                x: u32::MAX,
                y: 0,
                width: 2,
                height: 10,
            },
            Op::Resize {
                width: 0,
                height: 10,
                filter: Filter::Lanczos3,
            },
            Op::Resize {
                width: MAX_SIDE + 1,
                height: 1,
                filter: Filter::Lanczos3,
            },
            Op::Resize {
                width: MAX_SIDE,
                height: MAX_SIDE,
                filter: Filter::Lanczos3,
            },
            // An adjustment that changes nothing.
            Op::Adjust(Adjustments::default()),
        ] {
            let error = document.push(op.clone()).unwrap_err();
            assert!(matches!(error, Error::InvalidEdit(_)), "{op:?}: {error:?}");
        }
        assert_eq!((document.ops(), document.size()), (&[][..], (100, 60)));
        // The crop that did not fit fits once the image is turned.
        document.push(ROTATE).unwrap();
        assert!(
            document
                .push(Op::Crop {
                    x: 0,
                    y: 0,
                    width: 60,
                    height: 100
                })
                .is_ok()
        );
    }

    #[test]
    fn apply_moves_pixels_as_each_operation_says() {
        let image = positions(4, 2);
        let turned = apply(image.clone(), &[ROTATE]).unwrap().to_rgb8();
        assert_eq!(turned.dimensions(), (2, 4));
        // Clockwise: the top-left pixel ends at the top right.
        assert_eq!(turned.get_pixel(1, 0), &Rgb([0, 0, 0]));
        assert_eq!(turned.get_pixel(0, 0), &Rgb([0, 1, 0]));

        let mirrored = apply(image.clone(), &[Op::Flip { horizontal: true }])
            .unwrap()
            .to_rgb8();
        assert_eq!(mirrored.get_pixel(0, 0), &Rgb([3, 0, 0]));
        let flipped = apply(image.clone(), &[Op::Flip { horizontal: false }])
            .unwrap()
            .to_rgb8();
        assert_eq!(flipped.get_pixel(0, 0), &Rgb([0, 1, 0]));

        let crop = Op::Crop {
            x: 1,
            y: 1,
            width: 2,
            height: 1,
        };
        let cropped = apply(image.clone(), &[crop]).unwrap().to_rgb8();
        assert_eq!(cropped.dimensions(), (2, 1));
        assert_eq!(cropped.get_pixel(0, 0), &Rgb([1, 1, 0]));

        // Operations act on what the ones before produced.
        assert!(
            apply(
                image,
                &[
                    ROTATE,
                    Op::Crop {
                        x: 0,
                        y: 3,
                        width: 2,
                        height: 1
                    }
                ]
            )
            .is_ok()
        );
    }

    #[test]
    fn resize_keeps_the_color_type() {
        let deep =
            DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(8, 4, Rgb([60_000, 1, 300])));
        for filter in [
            Filter::Lanczos3,
            Filter::CatmullRom,
            Filter::Bilinear,
            Filter::Nearest,
        ] {
            let op = Op::Resize {
                width: 3,
                height: 5,
                filter,
            };
            let resized = apply(deep.clone(), &[op]).unwrap();
            assert_eq!((resized.width(), resized.height()), (3, 5));
            let DynamicImage::ImageRgb16(pixels) = resized else {
                panic!("{filter:?} changed the color type");
            };
            assert_eq!(pixels.get_pixel(1, 2), &Rgb([60_000, 1, 300]), "{filter:?}");
        }
    }

    #[test]
    fn operations_serialize_with_a_kind_tag() {
        let json = |op: Op| serde_json::to_string(&op).unwrap();
        assert_eq!(json(ROTATE), r#"{"kind":"rotate90","turns":1}"#);
        assert_eq!(
            json(Op::Flip { horizontal: false }),
            r#"{"kind":"flip","horizontal":false}"#
        );
        assert_eq!(
            json(CROP),
            r#"{"kind":"crop","x":10,"y":20,"width":100,"height":50}"#
        );
        let resize = Op::Resize {
            width: 3,
            height: 5,
            filter: Filter::CatmullRom,
        };
        let text = json(resize.clone());
        assert_eq!(
            text,
            r#"{"kind":"resize","width":3,"height":5,"filter":"catmullRom"}"#
        );
        assert_eq!(serde_json::from_str::<Op>(&text).unwrap(), resize);
        assert_eq!(
            json(Op::Straighten { tenths: -15 }),
            r#"{"kind":"straighten","tenths":-15}"#
        );
        let adjust = Op::Adjust(Adjustments {
            exposure: -50,
            tint: 7,
            ..Adjustments::default()
        });
        let text = json(adjust.clone());
        assert_eq!(
            text,
            r#"{"kind":"adjust","exposure":-50,"contrast":0,"saturation":0,"temperature":0,"tint":7}"#
        );
        assert_eq!(serde_json::from_str::<Op>(&text).unwrap(), adjust);
    }

    /// The edit tools preview an operation on a copy fitted to the screen
    /// (DESIGN.md §6.10): that must look like the result, scaled down.
    #[test]
    fn adjusting_a_scaled_copy_looks_like_the_adjusted_image_scaled() {
        // Smooth gradients with a ripple fine enough to cross a few pixels
        // of the copy, as in a photo.
        let photo = DynamicImage::ImageRgb8(RgbImage::from_fn(1200, 800, |x, y| {
            let ripple = 30.0 * (f64::from(x + y) / 9.0).sin();
            let channel = |base: f64| (base + ripple).clamp(0.0, 255.0) as u8;
            Rgb([
                channel(f64::from(x) / 5.0 + 20.0),
                channel(f64::from(y) / 4.0 + 10.0),
                channel(f64::from(x + y) / 9.0 + 30.0),
            ])
        }));
        let fit = Op::Resize {
            width: 300,
            height: 200,
            filter: Filter::Lanczos3,
        };
        let adjust = Op::Adjust(Adjustments {
            exposure: 70,
            contrast: 40,
            saturation: 30,
            temperature: -25,
            tint: 15,
        });
        let exported = apply(photo.clone(), &[adjust.clone(), fit.clone()])
            .unwrap()
            .to_rgb8();
        let previewed = apply(photo, &[fit, adjust]).unwrap().to_rgb8();
        let differences: Vec<u8> = exported
            .as_raw()
            .iter()
            .zip(previewed.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .collect();
        let mean =
            differences.iter().map(|&d| f64::from(d)).sum::<f64>() / differences.len() as f64;
        let most = differences.iter().max().copied().unwrap_or(0);
        assert!(mean < 1.0 && most <= 12, "mean {mean}, most {most}");
    }

    #[test]
    fn straightening_keeps_the_largest_part_with_the_same_proportions() {
        // At 45° a square keeps the square inscribed in its diamond: 1/√2.
        let square = Op::Straighten { tenths: 450 };
        assert_eq!(square.output_size((1000, 1000)).unwrap(), (707, 707));
        // Either way turns the same amount.
        for tenths in [50, -50] {
            let (width, height) = Op::Straighten { tenths }.output_size((4000, 3000)).unwrap();
            assert_eq!((width, height), (3595, 2696));
        }
        for tenths in [0, MAX_STRAIGHTEN + 1, -MAX_STRAIGHTEN - 1] {
            let error = Op::Straighten { tenths }.output_size((40, 30)).unwrap_err();
            assert!(
                matches!(error, Error::InvalidEdit(_)),
                "{tenths}: {error:?}"
            );
        }
        assert_eq!(
            Op::Straighten { tenths: 450 }.output_size((1, 1)).unwrap(),
            (1, 1)
        );
    }

    #[test]
    fn straightening_turns_clockwise_and_keeps_the_color_type() {
        // Each pixel's value grows to the right.
        let ramp = DynamicImage::ImageLuma16(image::ImageBuffer::from_fn(201, 201, |x, _| {
            image::Luma([x as u16 * 100])
        }));
        let turned = apply(ramp, &[Op::Straighten { tenths: 100 }]).unwrap();
        let DynamicImage::ImageLuma16(turned) = turned else {
            panic!("the color type changed: {:?}", turned.color());
        };
        let (width, height) = turned.dimensions();
        let value = |x: u32, y: u32| i32::from(turned.get_pixel(x, y).0[0]);
        // The center stays; turned clockwise, what was left of it rises to
        // the top and what was right of it sinks to the bottom.
        let middle = value(width / 2, height / 2);
        assert!((middle - 10_000).abs() <= 100, "{middle}");
        assert!(value(width / 2, 0) < middle - 1_000);
        assert!(value(width / 2, height - 1) > middle + 1_000);
    }

    #[test]
    fn areas_become_whole_pixel_crops_inside_the_image() {
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        let crop = |x, y, width, height| Op::Crop {
            x,
            y,
            width,
            height,
        };
        assert_eq!(
            area(0.0, 0.0, 1.0, 1.0).crop((400, 300), None),
            crop(0, 0, 400, 300)
        );
        assert_eq!(
            area(0.1, 0.25, 0.5, 0.5).crop((400, 300), None),
            crop(40, 75, 200, 150)
        );
        // Past the edges, and empty, still leaves a pixel inside.
        assert_eq!(
            area(-0.5, 0.9, 2.0, 0.0).crop((400, 300), None),
            crop(0, 270, 400, 1)
        );
        // A square stays square, centered where the area was.
        assert_eq!(
            area(0.25, 0.0, 0.5, 1.0).crop((400, 300), Some((1, 1))),
            crop(100, 50, 200, 200)
        );
        // Too tall for the image: the width gives way, still centered.
        assert_eq!(
            area(0.0, 0.0, 1.0, 1.0).crop((400, 300), Some((1, 1))),
            crop(50, 0, 300, 300)
        );
        assert_eq!(
            area(0.0, 0.0, 1.0, 1.0).crop((4000, 3000), Some((16, 9))),
            crop(0, 375, 4000, 2250)
        );
        // Non-finite or zero-dimension inputs must not panic.
        assert_eq!(
            area(f64::NAN, f64::INFINITY, f64::NAN, f64::NEG_INFINITY).crop((0, 0), None),
            crop(0, 0, 1, 1)
        );
        assert!(Op::Rotate90 { turns: 1 }.output_size((0, 10)).is_err());
    }
}
