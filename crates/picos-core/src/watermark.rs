//! Watermarks (DESIGN.md §6.10, "Watermark"): a line of text or an image
//! drawn over the image, in a corner, in the center, where the user
//! dragged it, or tiled across it.
//!
//! Every length is a share of the image the operation applies to: the
//! mark's width of the image's width, the margin and the gap between tiles
//! of its shorter side, a dragged mark's center and how far tiles were
//! dragged of its width and height. So one operation draws the same
//! picture on a copy of any size, which `edit_preview` needs to preview on
//! a screen-sized copy.
//!
//! Text is laid out and drawn by `resvg` with the fonts annotations use:
//! the bundled Inter, then the system's fonts for characters Inter lacks.
//! An image is read once, when the user chooses it, and kept here in
//! memory under a hash of its pixels, which the operation names; so the
//! preview and the export draw the same pixels whatever happens to the
//! file in between.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use base64::Engine as _;
use image::{DynamicImage, ImageBuffer, Pixel};
use rayon::prelude::*;
use resvg::tiny_skia::{ColorU8, FilterQuality, Pixmap, PixmapPaint, Rect, Transform};
use resvg::usvg;
use serde::{Deserialize, Serialize};

use crate::annotate::{self, over};
use crate::edit::{self, Area, Channel, Filter, MAX_PIXELS};
use crate::{Error, Result, render};

/// Widths a mark may have, in thousandths of the image's width.
pub const SIZES: RangeInclusive<u16> = 20..=1000;

/// Opacities a mark may have, in percent.
pub const OPACITIES: RangeInclusive<u8> = 1..=100;

/// Widest margin from a corner, in thousandths of the image's shorter side.
pub const MAX_MARGIN: u16 = 200;

/// Most tiled marks turn either way, in degrees.
pub const MAX_ANGLE: i8 = 45;

/// Widest gap between tiled marks, in thousandths of the image's shorter
/// side.
pub const MAX_SPACING: u16 = 500;

/// Farthest tiles may be dragged from the image's center either way, in
/// thousandths of the image's width (sideways) or height (up and down).
pub const MAX_OFFSET: i16 = 1000;

/// Longest text, in characters.
pub const MAX_TEXT: usize = 500;

/// Longest side an image mark is kept at; a larger image is scaled down
/// when chosen. Past any watermark's size on a camera's photo.
pub const MAX_IMAGE_SIDE: u32 = 4096;

/// Most marks a tiled watermark may draw, including the ones that only
/// reach past the image's edges: far past any readable tiling.
const MAX_TILES: i64 = 100_000;

/// The font size text is laid out at, in SVG units, before it is scaled to
/// the mark's width.
const TEXT_SIZE: f32 = 100.0;

/// The families after Inter in the annotate tool's text (`FONT_FAMILY` in
/// `app/src/features/edit/annotate.ts`), so Chinese and other scripts fall
/// back to the same system fonts.
const FALLBACKS: &str =
    "'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";

/// The soft shadow under text, in ems: how far down it falls and how far it
/// spreads (the standard deviation of its Gaussian blur).
const SHADOW_DROP: f32 = 0.03;
const SHADOW_BLUR: f32 = 0.04;

/// How opaque the shadow is at its darkest.
const SHADOW_OPACITY: f32 = 0.5;

/// Image rows each parallel task draws on.
const BAND: usize = 64;

/// One `Op::Watermark`, e.g. `{"kind":"watermark","mark":{"kind":"text",
/// "text":"© 2026 Ada","weight":"regular","color":"#ffffff","shadow":true},
/// "placement":{"kind":"corner","corner":"bottomRight","margin":30},
/// "size":250,"opacity":70}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watermark {
    pub mark: Mark,
    pub placement: Placement,
    /// The mark's width, in thousandths of the image's width ([`SIZES`]).
    /// Its height follows from its proportions.
    pub size: u16,
    /// How opaque the mark is, in percent ([`OPACITIES`]).
    pub opacity: u8,
}

/// What a watermark draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Mark {
    /// One line of text in Inter or a chosen system font, `color` a `#rrggbb`
    /// sRGB value. A shadow keeps it legible on any background: black under
    /// light text, white under dark text.
    Text {
        text: String,
        weight: Weight,
        color: String,
        shadow: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        italic: bool,
    },
    /// An image the user chose, kept by [`load_image`] under `key`; `name`
    /// is its file's name, for the history.
    Image { key: String, name: String },
}

/// The weight of a text mark. Bold is Inter SemiBold, the annotate tool's
/// face, so picos carries two faces of Inter rather than three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Weight {
    Regular,
    Bold,
}

/// Where a watermark goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Placement {
    /// In `corner`, `margin` thousandths of the image's shorter side from
    /// both its edges ([`MAX_MARGIN`]).
    Corner { corner: Corner, margin: u16 },
    /// Centered on the image.
    Center,
    /// Where the user dragged it: centered `x` thousandths of the image's
    /// width from its left edge and `y` thousandths of its height from its
    /// top, each 0 to 1,000, so the center stays on the image.
    Free { x: u16, y: u16 },
    /// Rows of marks across the whole image, turned `angle` degrees
    /// counterclockwise (so text rises to the right; up to [`MAX_ANGLE`]
    /// either way), with gaps of `spacing` thousandths of the image's
    /// shorter side between marks and between rows ([`MAX_SPACING`]). Every
    /// other row is shifted half a mark along. One mark is centered on the
    /// image's center moved `offset_x` thousandths of the image's width to
    /// the right and `offset_y` thousandths of its height down (negative to
    /// the left and up, at most [`MAX_OFFSET`]), where the user dragged the
    /// pattern, and the rows turn about it.
    Tiled {
        angle: i8,
        spacing: u16,
        offset_x: i16,
        offset_y: i16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Watermark {
    /// Checks that the watermark can be drawn: every setting in range, the
    /// text one line that is not blank, the color `#rrggbb`, and an image
    /// mark's image still in memory.
    pub fn validate(&self) -> Result<()> {
        if !SIZES.contains(&self.size) {
            return Err(Error::InvalidEdit(
                "a watermark is 2 % to 100 % of the image's width",
            ));
        }
        if !OPACITIES.contains(&self.opacity) {
            return Err(Error::InvalidEdit("a watermark's opacity is 1 % to 100 %"));
        }
        match self.placement {
            Placement::Corner { margin, .. } if margin > MAX_MARGIN => {
                return Err(Error::InvalidEdit(
                    "a watermark's margin is at most 20 % of the image's shorter side",
                ));
            }
            Placement::Tiled { angle, .. } if angle.unsigned_abs() > MAX_ANGLE.unsigned_abs() => {
                return Err(Error::InvalidEdit(
                    "tiled watermarks turn at most 45° either way",
                ));
            }
            Placement::Tiled { spacing, .. } if spacing > MAX_SPACING => {
                return Err(Error::InvalidEdit(
                    "tiled watermarks are at most 50 % of the image's shorter side apart",
                ));
            }
            Placement::Tiled {
                offset_x, offset_y, ..
            } if offset_x.unsigned_abs().max(offset_y.unsigned_abs())
                > MAX_OFFSET.unsigned_abs() =>
            {
                return Err(Error::InvalidEdit(
                    "tiled watermarks move at most the image's width or height either way",
                ));
            }
            Placement::Free { x, y } if x.max(y) > 1000 => {
                return Err(Error::InvalidEdit("a watermark's center is on the image"));
            }
            _ => {}
        }
        match &self.mark {
            Mark::Text {
                text, color, font, ..
            } => {
                const MAX_FONT: usize = 200;
                let invalid_xml = |c: char| c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}');
                if text.trim().is_empty() {
                    return Err(Error::InvalidEdit("the watermark's text is empty"));
                }
                if text.chars().count() > MAX_TEXT {
                    return Err(Error::InvalidEdit(
                        "the watermark's text is over 500 characters",
                    ));
                }
                if text.chars().any(invalid_xml) {
                    return Err(Error::InvalidEdit(
                        "the watermark's text holds a line break or another control character",
                    ));
                }
                if let Some(font) = font {
                    if font.chars().count() > MAX_FONT {
                        return Err(Error::InvalidEdit("the watermark's font name is too long"));
                    }
                    if font.chars().any(|c| {
                        invalid_xml(c) || matches!(c, '\'' | '"' | '\\' | ';' | ',' | '{' | '}')
                    }) {
                        return Err(Error::InvalidEdit(
                            "the watermark's font name holds an unsupported character",
                        ));
                    }
                }
                rgb(color).map(drop)
            }
            Mark::Image { key, .. } => kept(key).map(drop),
        }
    }
}

/// An image chosen as a watermark, as kept: 8-bit RGBA.
struct Source {
    image: DynamicImage,
    /// Whether any pixel has color, rather than only grays.
    colored: bool,
}

/// The images chosen as watermarks, by key, for as long as picos runs: an
/// operation naming one may stay in a document until picos quits.
static IMAGES: LazyLock<Mutex<HashMap<String, Arc<Source>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Reads the image at `path` to use as a watermark and keeps it in memory,
/// returning the key [`Mark::Image`] names it by. Fails as decoding the
/// file does.
pub fn load_image(path: &Path) -> Result<String> {
    keep_image(render::decode_file(path)?.image)
}

/// Keeps `image` in memory as a watermark, as [`load_image`] does: as
/// 8-bit RGBA, scaled down to fit [`MAX_IMAGE_SIDE`] if larger, under a
/// BLAKE3 hash of its size and pixels. Its color profile, if it had one,
/// is not applied: its values are drawn as sRGB, as annotations' are.
pub fn keep_image(image: DynamicImage) -> Result<String> {
    if image.width() == 0 || image.height() == 0 {
        return Err(Error::InvalidEdit("the watermark image is empty"));
    }
    let mut image = DynamicImage::ImageRgba8(image.into_rgba8());
    let (width, height) = (image.width(), image.height());
    let (fit_width, fit_height) = render::fit_within(width, height, MAX_IMAGE_SIDE, MAX_IMAGE_SIDE);
    if (fit_width, fit_height) != (width, height) {
        image = edit::resize(&image, fit_width, fit_height, Filter::Lanczos3)?;
    }
    let pixels = image.as_bytes();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&fit_width.to_le_bytes());
    hasher.update(&fit_height.to_le_bytes());
    hasher.update(pixels);
    let key = hasher.finalize().to_hex()[..32].to_owned();
    let colored = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|[red, green, blue, _]| red != green || green != blue);
    lock()
        .entry(key.clone())
        .or_insert_with(|| Arc::new(Source { image, colored }));
    Ok(key)
}

fn lock() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Source>>> {
    IMAGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The image kept under `key`.
fn kept(key: &str) -> Result<Arc<Source>> {
    lock().get(key).cloned().ok_or(Error::InvalidEdit(
        "the watermark's image is no longer in memory; choose it again",
    ))
}

/// `#rrggbb` as its three values.
fn rgb(color: &str) -> Result<[u8; 3]> {
    let digits = color
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .ok_or(Error::InvalidEdit("a color is not #rrggbb"))?;
    let value = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).unwrap_or(0);
    Ok([value(0), value(2), value(4)])
}

/// Draws `watermark` over `image`, which keeps its size and its pixel type,
/// except that gray becomes RGB of the same depth when the mark has color.
/// Fails as [`Watermark::validate`] does, or when the mark would be too
/// large to draw.
pub fn apply(image: DynamicImage, watermark: &Watermark) -> Result<DynamicImage> {
    watermark.validate()?;
    let (width, height) = (f64::from(image.width()), f64::from(image.height()));
    let mark = prepare(&watermark.mark, width * f64::from(watermark.size) / 1000.0)?;
    let (mark_width, mark_height) = mark.size;
    let at = center(watermark.placement, (width, height), mark.size);

    let (stamp, places) = match watermark.placement {
        Placement::Tiled { angle, spacing, .. } => {
            // Drawn once, turned, around the mark's center at the origin.
            let place = Transform::from_rotate(-f32::from(angle));
            let Some(bounds) = mark.drawing.bounds(place).map(whole) else {
                return Ok(image);
            };
            let stamp = stamp(&mark.drawing, place, bounds, angle != 0)?;
            let gap = width.min(height) * f64::from(spacing) / 1000.0;
            let step = ((mark_width + gap).max(1.0), (mark_height + gap).max(1.0));
            let reach = f64::hypot(
                bounds.0.abs().max(bounds.2.abs()) as f64,
                bounds.1.abs().max(bounds.3.abs()) as f64,
            );
            let (columns, rows) = (stamp.width() as i64, stamp.height() as i64);
            let places = tiles((width, height), at, angle, step, reach)?
                .into_iter()
                .map(|(x, y)| (x.round() as i64 + bounds.0, y.round() as i64 + bounds.1))
                .filter(|&(x, y)| {
                    x + columns > 0 && x < width as i64 && y + rows > 0 && y < height as i64
                })
                .collect();
            (stamp, places)
        }
        _ => {
            let place = Transform::from_translate(at.0 as f32, at.1 as f32);
            let Some((left, top, right, bottom)) = mark.drawing.bounds(place).map(whole) else {
                return Ok(image);
            };
            // Only the part on the image is drawn.
            let area = (
                left.max(0),
                top.max(0),
                right.min(width as i64),
                bottom.min(height as i64),
            );
            if area.0 >= area.2 || area.1 >= area.3 {
                return Ok(image);
            }
            let stamp = stamp(&mark.drawing, place, area, false)?;
            (stamp, vec![(area.0, area.1)])
        }
    };
    let opacity = f32::from(watermark.opacity) / 100.0;
    Ok(paste_on(image, &stamp, &places, opacity, mark.colored))
}

/// Where `watermark` draws its mark on a `width` × `height` image, as
/// fractions of the image: the box of its text's ink or of its image, as
/// [`apply`] lays it out, for the UI to find the mark under the pointer.
/// `None` when tiled, since the marks then cover the image. Fails as
/// [`Watermark::validate`] does.
pub fn area(watermark: &Watermark, (width, height): (u32, u32)) -> Result<Option<Area>> {
    watermark.validate()?;
    if width == 0 || height == 0 {
        return Err(Error::InvalidEdit("the image is empty"));
    }
    if matches!(watermark.placement, Placement::Tiled { .. }) {
        return Ok(None);
    }
    let (width, height) = (f64::from(width), f64::from(height));
    let size = measure(&watermark.mark, width * f64::from(watermark.size) / 1000.0)?;
    let (x, y) = center(watermark.placement, (width, height), size);
    Ok(Some(Area {
        x: (x - size.0 / 2.0) / width,
        y: (y - size.1 / 2.0) / height,
        width: size.0 / width,
        height: size.1 / height,
    }))
}

/// Pre-rendered transparent PNG of just the watermark mark (including font,
/// italic, shadow, and opacity), with its ink size and shadow overhang as
/// fractions of the canvas. Lets the UI drag the mark at 60 fps in lockstep
/// with its selection box without re-compositing the whole image on each move.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub data_url: String,
    pub ink_width: f64,
    pub ink_height: f64,
    pub pad_left: f64,
    pub pad_top: f64,
    pub pad_right: f64,
    pub pad_bottom: f64,
}

/// Renders just the mark of `watermark` for a `width` × `height` canvas into a
/// compact transparent PNG stamp for smooth interactive dragging.
pub fn preview_stamp(watermark: &Watermark, (width, height): (u32, u32)) -> Result<Stamp> {
    const MAX_STAMP_SIDE: f64 = 1200.0;
    watermark.validate()?;
    let (cw, ch) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let mark_width_full = (cw * f64::from(watermark.size) / 1000.0).max(f64::EPSILON);
    // Cap the rasterized stamp at 1200 px on BOTH width and height so even on
    // a 60 MP photo or a tall 30×4096 image mark it stays compact and fast.
    let initial_scale = (MAX_STAMP_SIDE / mark_width_full).min(1.0);
    let mut render_w = (mark_width_full * initial_scale).max(1.0);
    let mut scale = render_w / mark_width_full;
    let mut mark = prepare(&watermark.mark, render_w)?;
    let place = Transform::identity();
    let mut bounds = mark
        .drawing
        .bounds(place)
        .map(whole)
        .ok_or(Error::InvalidEdit("the watermark has nothing to draw"))?;
    let max_dim = ((bounds.2 - bounds.0).max(bounds.3 - bounds.1).max(1)) as f64;
    if max_dim > MAX_STAMP_SIDE {
        let shrink = (MAX_STAMP_SIDE - 2.0) / max_dim;
        render_w = (render_w * shrink).max(1.0);
        scale = render_w / mark_width_full;
        mark = prepare(&watermark.mark, render_w)?;
        bounds = mark
            .drawing
            .bounds(place)
            .map(whole)
            .ok_or(Error::InvalidEdit("the watermark has nothing to draw"))?;
    }
    let pixmap = stamp(&mark.drawing, place, bounds, false)?;
    let opacity = f32::from(watermark.opacity) / 100.0;

    // Convert premultiplied RGBA with opacity to straight RGBA for PNG.
    let (pw, ph) = (pixmap.width(), pixmap.height());
    let byte_len = usize::try_from(pw)
        .ok()
        .and_then(|w| w.checked_mul(usize::try_from(ph).ok()?))
        .and_then(|px| px.checked_mul(4))
        .ok_or(Error::InvalidEdit("the watermark stamp is too large"))?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(byte_len)
        .map_err(|_| Error::InvalidEdit("the watermark stamp is too large"))?;
    for px in pixmap.pixels() {
        let a_f = (f32::from(px.alpha()) * opacity).round().clamp(0.0, 255.0);
        let a = a_f as u8;
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let src_a = f32::from(px.alpha()).max(1.0);
            let r = (f32::from(px.red()) * 255.0 / src_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (f32::from(px.green()) * 255.0 / src_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (f32::from(px.blue()) * 255.0 / src_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, pw, ph);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|_| Error::InvalidEdit("could not encode watermark stamp"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|_| Error::InvalidEdit("could not encode watermark stamp"))?;
    }

    let half_w = mark.size.0 / 2.0;
    let half_h = mark.size.1 / 2.0;
    let pad_left = (-half_w - bounds.0 as f64).max(0.0) / scale / cw;
    let pad_top = (-half_h - bounds.1 as f64).max(0.0) / scale / ch;
    let pad_right = (bounds.2 as f64 - half_w).max(0.0) / scale / cw;
    let pad_bottom = (bounds.3 as f64 - half_h).max(0.0) / scale / ch;

    Ok(Stamp {
        data_url: format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png_bytes)
        ),
        ink_width: (mark.size.0 / scale) / cw,
        ink_height: (mark.size.1 / scale) / ch,
        pad_left,
        pad_top,
        pad_right,
        pad_bottom,
    })
}

/// Where `placement` centers a mark of `mark` pixels on a `width` ×
/// `height` image; for tiles, the mark the rows are laid out from.
fn center(
    placement: Placement,
    (width, height): (f64, f64),
    (mark_width, mark_height): (f64, f64),
) -> (f64, f64) {
    let share = |thousandths: f64, length: f64| length * thousandths / 1000.0;
    match placement {
        Placement::Corner { corner, margin } => {
            let margin = share(f64::from(margin), width.min(height));
            let (left, top) = (margin + mark_width / 2.0, margin + mark_height / 2.0);
            let (right, bottom) = (width - left, height - top);
            match corner {
                Corner::TopLeft => (left, top),
                Corner::TopRight => (right, top),
                Corner::BottomLeft => (left, bottom),
                Corner::BottomRight => (right, bottom),
            }
        }
        Placement::Center => (width / 2.0, height / 2.0),
        Placement::Free { x, y } => (share(f64::from(x), width), share(f64::from(y), height)),
        Placement::Tiled {
            offset_x, offset_y, ..
        } => (
            width / 2.0 + share(f64::from(offset_x), width),
            height / 2.0 + share(f64::from(offset_y), height),
        ),
    }
}

/// A mark ready to draw at its size on one image.
struct Prepared {
    drawing: Drawing,
    /// The mark's width and height in pixels of the image: its text's ink,
    /// or its image.
    size: (f64, f64),
    /// Whether it draws any color, rather than only grays.
    colored: bool,
}

/// How a mark draws, around its center at the origin.
enum Drawing {
    /// Text laid out at [`TEXT_SIZE`]: `to_mark` maps its units to pixels
    /// of the mark with its ink's center at the origin; `region` is what
    /// it draws, its ink and any shadow, in its units.
    Text {
        tree: Box<usvg::Tree>,
        to_mark: Transform,
        region: Rect,
    },
    /// The image at the mark's size.
    Image(Pixmap),
}

impl Drawing {
    /// The area `place` (from the mark's pixels to a pixmap's) draws in.
    fn bounds(&self, place: Transform) -> Option<Rect> {
        match self {
            Drawing::Text {
                to_mark, region, ..
            } => region.transform(place.pre_concat(*to_mark)),
            Drawing::Image(pixmap) => {
                let (width, height) = (pixmap.width() as f32, pixmap.height() as f32);
                Rect::from_xywh(-width / 2.0, -height / 2.0, width, height)?.transform(place)
            }
        }
    }

    /// Draws the mark into `target` through `place`. An image mark is
    /// resampled only when `turned`; otherwise its pixels are copied.
    fn draw(&self, place: Transform, target: &mut Pixmap, turned: bool) {
        match self {
            Drawing::Text { tree, to_mark, .. } => {
                resvg::render(tree, place.pre_concat(*to_mark), &mut target.as_mut());
            }
            Drawing::Image(pixmap) => {
                let paint = PixmapPaint {
                    quality: if turned {
                        FilterQuality::Bicubic
                    } else {
                        FilterQuality::Nearest
                    },
                    ..PixmapPaint::default()
                };
                let (width, height) = (pixmap.width() as f32, pixmap.height() as f32);
                let place = place.pre_translate(-width / 2.0, -height / 2.0);
                target.draw_pixmap(0, 0, pixmap.as_ref(), &paint, place, None);
            }
        }
    }
}

/// `mark` made ready to draw `width` pixels wide.
fn prepare(mark: &Mark, width: f64) -> Result<Prepared> {
    match mark {
        Mark::Text {
            text,
            weight,
            color,
            shadow,
            font,
            italic,
        } => {
            let values = rgb(color)?;
            let (plain, ink) = lay_out(text, *weight, color, font.as_deref(), *italic)?;
            let scale = width as f32 / ink.width();
            let to_mark = Transform::from_scale(scale, scale).pre_translate(
                -(ink.left() + ink.width() / 2.0),
                -(ink.top() + ink.height() / 2.0),
            );
            let (tree, region) = if *shadow {
                // Past three standard deviations the blur is invisible.
                let reach = (3.0 * SHADOW_BLUR + SHADOW_DROP) * TEXT_SIZE;
                let region = Rect::from_ltrb(
                    ink.left() - reach,
                    ink.top() - reach,
                    ink.right() + reach,
                    ink.bottom() + reach,
                )
                .ok_or(Error::InvalidEdit("the watermark is too large to draw"))?;
                let luma = 0.2126 * f32::from(values[0])
                    + 0.7152 * f32::from(values[1])
                    + 0.0722 * f32::from(values[2]);
                let under = if luma >= 127.5 { "#000000" } else { "#ffffff" };
                let svg = text_svg(
                    text,
                    *weight,
                    color,
                    font.as_deref(),
                    *italic,
                    Some((under, region)),
                );
                (annotate::parse_with_fonts(&svg)?, region)
            } else {
                (plain, ink)
            };
            Ok(Prepared {
                drawing: Drawing::Text {
                    tree: Box::new(tree),
                    to_mark,
                    region,
                },
                size: text_size(ink, width),
                colored: values[0] != values[1] || values[1] != values[2],
            })
        }
        Mark::Image { key, .. } => {
            let source = kept(key)?;
            let (source_width, source_height) = (source.image.width(), source.image.height());
            let (pixels_wide, pixels_high) = image_size((source_width, source_height), width);
            if pixels_wide * pixels_high > MAX_PIXELS as f64 {
                return Err(Error::InvalidEdit("the watermark is too large to draw"));
            }
            let (pixels_wide, pixels_high) = (pixels_wide as u32, pixels_high as u32);
            let sized = if (pixels_wide, pixels_high) == (source_width, source_height) {
                Cow::Borrowed(&source.image)
            } else {
                Cow::Owned(edit::resize(
                    &source.image,
                    pixels_wide,
                    pixels_high,
                    Filter::Lanczos3,
                )?)
            };
            let mut pixmap = Pixmap::new(pixels_wide, pixels_high)
                .ok_or(Error::InvalidEdit("the watermark is too large to draw"))?;
            for (pixel, &[red, green, blue, alpha]) in pixmap
                .pixels_mut()
                .iter_mut()
                .zip(sized.as_bytes().as_chunks::<4>().0)
            {
                *pixel = ColorU8::from_rgba(red, green, blue, alpha).premultiply();
            }
            Ok(Prepared {
                drawing: Drawing::Image(pixmap),
                size: (f64::from(pixels_wide), f64::from(pixels_high)),
                colored: source.colored,
            })
        }
    }
}

/// The width and height in pixels of `mark` drawn `width` pixels wide, as
/// [`prepare`] makes it, without drawing it.
fn measure(mark: &Mark, width: f64) -> Result<(f64, f64)> {
    match mark {
        Mark::Text {
            text,
            weight,
            color,
            font,
            italic,
            ..
        } => Ok(text_size(
            lay_out(text, *weight, color, font.as_deref(), *italic)?.1,
            width,
        )),
        Mark::Image { key, .. } => {
            let source = kept(key)?;
            Ok(image_size(
                (source.image.width(), source.image.height()),
                width,
            ))
        }
    }
}

/// `text` laid out at [`TEXT_SIZE`] without a shadow, and its ink.
fn lay_out(
    text: &str,
    weight: Weight,
    color: &str,
    font: Option<&str>,
    italic: bool,
) -> Result<(usvg::Tree, Rect)> {
    let tree = annotate::parse_with_fonts(&text_svg(text, weight, color, font, italic, None))?;
    let ink = ink(tree.root()).ok_or(Error::InvalidEdit(
        "no font has the characters of the watermark's text",
    ))?;
    Ok((tree, ink))
}

/// The size of a text mark whose `ink` is scaled to `width` pixels wide.
fn text_size(ink: Rect, width: f64) -> (f64, f64) {
    (
        width,
        f64::from(ink.height() * (width as f32 / ink.width())),
    )
}

/// The whole pixels an image of `source` pixels takes up scaled to `width`
/// pixels wide, at least one each way.
fn image_size((source_width, source_height): (u32, u32), width: f64) -> (f64, f64) {
    let height = width * f64::from(source_height) / f64::from(source_width);
    (width.round().max(1.0), height.round().max(1.0))
}

/// Escapes a CSS single-quoted font family string, then escapes XML attribute characters.
fn escape_css_attr(value: &str) -> String {
    let mut css = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => css.push_str(r"\\"),
            '\'' => css.push_str(r"\'"),
            _ => css.push(c),
        }
    }
    let mut out = String::with_capacity(css.len());
    for c in css.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// An SVG document of `text` on one line, its baseline starting at the
/// origin, at [`TEXT_SIZE`]; with `shadow`, a drop shadow of that color
/// drawn within that region.
fn text_svg(
    text: &str,
    weight: Weight,
    color: &str,
    font: Option<&str>,
    italic: bool,
    shadow: Option<(&str, Rect)>,
) -> String {
    // Regular is the bundled Inter Regular, under a name of its own; Bold
    // is Inter SemiBold, as annotations name it. The weight picks the
    // fallback faces' weight too.
    let (inter, weight) = match weight {
        Weight::Regular => (annotate::INTER_REGULAR_FAMILY, 400),
        Weight::Bold => ("Inter", 600),
    };
    let custom = font
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("Inter"));
    let family = match custom {
        Some(name) => format!("'{}', '{inter}', {FALLBACKS}", escape_css_attr(name)),
        None => format!("'{inter}', {FALLBACKS}"),
    };
    let style = if italic {
        r#" font-style="italic""#
    } else {
        ""
    };
    // Apply a clean synthetic oblique skew when italic is requested on a family
    // without a real italic face (including bundled Inter and CJK fonts).
    let synthetic_italic = italic && !custom.is_some_and(annotate::family_has_italic);
    let transform = if synthetic_italic {
        r#" transform="skewX(-11)""#
    } else {
        ""
    };
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">"#);
    if let Some((under, region)) = shadow {
        svg.push_str(&format!(
            r#"<filter id="shadow" filterUnits="userSpaceOnUse" x="{}" y="{}" width="{}" height="{}" color-interpolation-filters="sRGB"><feDropShadow dx="0" dy="{}" stdDeviation="{}" flood-color="{under}" flood-opacity="{SHADOW_OPACITY}"/></filter><g filter="url(#shadow)">"#,
            region.left(),
            region.top(),
            region.width(),
            region.height(),
            SHADOW_DROP * TEXT_SIZE,
            SHADOW_BLUR * TEXT_SIZE,
        ));
    }
    // Wrap `<text transform="skewX(-11)">` inside `<g filter="url(#shadow)">`
    // so `feDropShadow` runs in post-skew coordinates matching `region`.
    svg.push_str(&format!(
        r#"<text x="0" y="0" xml:space="preserve" font-family="{family}" font-weight="{weight}"{style} font-size="{TEXT_SIZE}" fill="{color}"{transform}>"#
    ));
    for c in text.chars() {
        match c {
            '&' => svg.push_str("&amp;"),
            '<' => svg.push_str("&lt;"),
            '>' => svg.push_str("&gt;"),
            _ => svg.push(c),
        }
    }
    svg.push_str("</text>");
    if shadow.is_some() {
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    svg
}

/// The bounds of the outlines of the first text in `group`: its ink,
/// unlike the box usvg gives text, which spans its line height and
/// advances. `None` when nothing is drawn.
fn ink(group: &usvg::Group) -> Option<Rect> {
    group.children().iter().find_map(|node| match node {
        usvg::Node::Group(group) => ink(group),
        usvg::Node::Text(text) => text.flattened().abs_bounding_box(),
        usvg::Node::Path(_) | usvg::Node::Image(_) => None,
    })
}

/// `bounds` widened to whole pixels and a pixel more each way, for
/// antialiasing: (left, top, right, bottom).
fn whole(bounds: Rect) -> (i64, i64, i64, i64) {
    (
        bounds.left().floor() as i64 - 1,
        bounds.top().floor() as i64 - 1,
        bounds.right().ceil() as i64 + 1,
        bounds.bottom().ceil() as i64 + 1,
    )
}

/// The mark drawn through `place` into a pixmap covering `area` of
/// `place`'s pixels, (left, top, right, bottom).
fn stamp(
    drawing: &Drawing,
    place: Transform,
    (left, top, right, bottom): (i64, i64, i64, i64),
    turned: bool,
) -> Result<Pixmap> {
    let too_large = Error::InvalidEdit("the watermark is too large to draw");
    let (Ok(width), Ok(height)) = (u32::try_from(right - left), u32::try_from(bottom - top)) else {
        return Err(too_large);
    };
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(too_large);
    }
    let mut pixmap = Pixmap::new(width, height).ok_or(too_large)?;
    drawing.draw(
        place.post_translate(-(left as f32), -(top as f32)),
        &mut pixmap,
        turned,
    );
    Ok(pixmap)
}

/// The centers of tiled marks on a `width` × `height` image: rows turned
/// `angle` degrees counterclockwise about `origin`, where one mark is
/// centered, with marks `step.0` apart along a row and rows `step.1`
/// apart, every other row shifted half a step along; every mark whose
/// center is within `reach` of the image.
fn tiles(
    (width, height): (f64, f64),
    origin: (f64, f64),
    angle: i8,
    step: (f64, f64),
    reach: f64,
) -> Result<Vec<(f64, f64)>> {
    let (sin, cos) = f64::from(angle).to_radians().sin_cos();
    // Along a row (rightward and up when turned counterclockwise, as y
    // grows downward), and from one row to the next.
    let (along, across) = ((cos, -sin), (sin, cos));
    let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)]
        .map(|(x, y)| (x - origin.0, y - origin.1));
    // The steps along `axis` that cover the image, widened by `reach`.
    let range = |axis: (f64, f64), step: f64, shift: f64| {
        let distances = corners.map(|(x, y)| x * axis.0 + y * axis.1);
        let min = distances.into_iter().fold(f64::INFINITY, f64::min) - reach - shift;
        let max = distances.into_iter().fold(f64::NEG_INFINITY, f64::max) + reach;
        ((min / step).floor() as i64, (max / step).ceil() as i64)
    };
    let (first_row, last_row) = range(across, step.1, 0.0);
    let (first, last) = range(along, step.0, step.0 / 2.0);
    if (last_row - first_row + 1).saturating_mul(last - first + 1) > MAX_TILES {
        return Err(Error::InvalidEdit(
            "the tiled watermark would draw over 100,000 marks",
        ));
    }
    let mut centers = Vec::new();
    for row in first_row..=last_row {
        let shift = if row.rem_euclid(2) == 1 {
            step.0 / 2.0
        } else {
            0.0
        };
        let down = row as f64 * step.1;
        for column in first..=last {
            let on = column as f64 * step.0 + shift;
            centers.push((
                origin.0 + on * along.0 + down * across.0,
                origin.1 + on * along.1 + down * across.1,
            ));
        }
    }
    Ok(centers)
}

/// `image` with `stamp` drawn at each of `places` (its top-left pixel's
/// position), `opacity` times as opaque. Gray becomes RGB when the stamp
/// has color.
fn paste_on(
    image: DynamicImage,
    stamp: &Pixmap,
    places: &[(i64, i64)],
    opacity: f32,
    colored: bool,
) -> DynamicImage {
    let (s, p, o) = (stamp, places, opacity);
    match image {
        DynamicImage::ImageLuma8(_) if colored => {
            DynamicImage::ImageRgb8(paste(image.into_rgb8(), s, p, o))
        }
        DynamicImage::ImageLumaA8(_) if colored => {
            DynamicImage::ImageRgba8(paste(image.into_rgba8(), s, p, o))
        }
        DynamicImage::ImageLuma16(_) if colored => {
            DynamicImage::ImageRgb16(paste(image.into_rgb16(), s, p, o))
        }
        DynamicImage::ImageLumaA16(_) if colored => {
            DynamicImage::ImageRgba16(paste(image.into_rgba16(), s, p, o))
        }
        DynamicImage::ImageLuma8(buffer) => DynamicImage::ImageLuma8(paste(buffer, s, p, o)),
        DynamicImage::ImageLumaA8(buffer) => DynamicImage::ImageLumaA8(paste(buffer, s, p, o)),
        DynamicImage::ImageRgb8(buffer) => DynamicImage::ImageRgb8(paste(buffer, s, p, o)),
        DynamicImage::ImageRgba8(buffer) => DynamicImage::ImageRgba8(paste(buffer, s, p, o)),
        DynamicImage::ImageLuma16(buffer) => DynamicImage::ImageLuma16(paste(buffer, s, p, o)),
        DynamicImage::ImageLumaA16(buffer) => DynamicImage::ImageLumaA16(paste(buffer, s, p, o)),
        DynamicImage::ImageRgb16(buffer) => DynamicImage::ImageRgb16(paste(buffer, s, p, o)),
        DynamicImage::ImageRgba16(buffer) => DynamicImage::ImageRgba16(paste(buffer, s, p, o)),
        DynamicImage::ImageRgb32F(buffer) => DynamicImage::ImageRgb32F(paste(buffer, s, p, o)),
        DynamicImage::ImageRgba32F(buffer) => DynamicImage::ImageRgba32F(paste(buffer, s, p, o)),
        // `DynamicImage` is non-exhaustive; a future layout draws as RGBA.
        other => DynamicImage::ImageRgba32F(paste(other.into_rgba32f(), s, p, o)),
    }
}

/// [`paste_on`] for one pixel type, in bands of rows in parallel. The
/// stamp's colors go over the pixels in the image's own sample type, so
/// deep images keep every bit beneath translucent and antialiased edges;
/// on gray, a gray stamp's value is used.
fn paste<P>(
    mut image: ImageBuffer<P, Vec<P::Subpixel>>,
    stamp: &Pixmap,
    places: &[(i64, i64)],
    opacity: f32,
) -> ImageBuffer<P, Vec<P::Subpixel>>
where
    P: Pixel,
    P::Subpixel: Channel + Send + Sync,
{
    let width = i64::from(image.width());
    let channels = usize::from(P::CHANNEL_COUNT);
    let colors = if channels >= 3 { 3 } else { 1 };
    let row = image.width() as usize * channels;
    if row == 0 {
        return image;
    }
    let (columns, rows) = (i64::from(stamp.width()), i64::from(stamp.height()));
    let drawn = stamp.pixels();
    image
        .par_chunks_mut(row * BAND)
        .enumerate()
        .for_each(|(band, samples)| {
            let top = (band * BAND) as i64;
            let bottom = top + (samples.len() / row) as i64;
            for &(x, y) in places {
                let (first_row, end_row) = (y.max(top), (y + rows).min(bottom));
                let (first_column, end_column) = (x.max(0), (x + columns).min(width));
                for at_y in first_row..end_row {
                    let stamp_row = ((at_y - y) * columns) as usize;
                    let line = (at_y - top) as usize * row;
                    for at_x in first_column..end_column {
                        let color = drawn[stamp_row + (at_x - x) as usize];
                        if color.alpha() == 0 {
                            continue;
                        }
                        // tiny-skia's colors are premultiplied by their alpha.
                        let values = [color.red(), color.green(), color.blue()]
                            .map(|value| f32::from(value) / 255.0 * opacity);
                        let gray = [0.2126 * values[0] + 0.7152 * values[1] + 0.0722 * values[2]];
                        let start = line + at_x as usize * channels;
                        over(
                            &mut samples[start..start + channels],
                            if colors == 3 { &values[..] } else { &gray[..] },
                            f32::from(color.alpha()) / 255.0 * opacity,
                            P::HAS_ALPHA,
                        );
                    }
                }
            }
        });
    image
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Luma, LumaA, Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;
    use crate::edit::Op;

    const WHITE: Rgb<u8> = Rgb([255, 255, 255]);

    fn white(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, WHITE))
    }

    fn text(text: &str, color: &str) -> Mark {
        Mark::Text {
            text: text.to_owned(),
            weight: Weight::Bold,
            color: color.to_owned(),
            shadow: false,
            font: None,
            italic: false,
        }
    }

    /// An image mark of `width` × `height` pixels of `color`.
    fn solid(width: u32, height: u32, color: [u8; 4]) -> Mark {
        let image = RgbaImage::from_pixel(width, height, Rgba(color));
        Mark::Image {
            key: keep_image(DynamicImage::ImageRgba8(image)).unwrap(),
            name: "mark.png".to_owned(),
        }
    }

    fn corner(corner: Corner, margin: u16) -> Placement {
        Placement::Corner { corner, margin }
    }

    /// Tiles turned `angle` degrees with gaps of `spacing`, not dragged.
    fn tiled(angle: i8, spacing: u16) -> Placement {
        Placement::Tiled {
            angle,
            spacing,
            offset_x: 0,
            offset_y: 0,
        }
    }

    /// `mark` `size` thousandths of the image wide at `placement`, opaque.
    fn watermark(mark: Mark, placement: Placement, size: u16) -> Watermark {
        Watermark {
            mark,
            placement,
            size,
            opacity: 100,
        }
    }

    fn drawn(image: DynamicImage, watermark: &Watermark) -> RgbImage {
        apply(image, watermark).unwrap().into_rgb8()
    }

    /// The pixels that are not white, as (left, top, right, bottom),
    /// inclusive.
    fn bounds(image: &RgbImage) -> Option<(u32, u32, u32, u32)> {
        image
            .enumerate_pixels()
            .filter(|(_, _, pixel)| **pixel != WHITE)
            .fold(None, |bounds, (x, y, _)| {
                let (left, top, right, bottom) = bounds.unwrap_or((x, y, x, y));
                Some((left.min(x), top.min(y), right.max(x), bottom.max(y)))
            })
    }

    fn near(actual: u32, expected: u32, tolerance: u32) -> bool {
        actual.abs_diff(expected) <= tolerance
    }

    /// How many pixels are darker than mid-gray.
    fn dark(image: &RgbImage) -> usize {
        image.pixels().filter(|pixel| pixel.0[1] < 128).count()
    }

    #[test]
    fn text_lands_in_each_corner_at_the_margin() {
        // 25 % of 400 is 100 pixels wide; 50 thousandths of 300 is 15.
        for (place, at_left, at_top) in [
            (Corner::TopLeft, true, true),
            (Corner::TopRight, false, true),
            (Corner::BottomLeft, true, false),
            (Corner::BottomRight, false, false),
        ] {
            let mark = watermark(text("Ada", "#000000"), corner(place, 50), 250);
            let (left, top, right, bottom) =
                bounds(&drawn(white(400, 300), &mark)).expect("nothing was drawn");
            let edges = format!("{place:?}: ink at {left}, {top} to {right}, {bottom}");
            assert!(near(right - left + 1, 100, 2), "{edges}");
            if at_left {
                assert!(near(left, 15, 1), "{edges}");
            } else {
                assert!(near(right, 400 - 15 - 1, 1), "{edges}");
            }
            if at_top {
                assert!(near(top, 15, 1), "{edges}");
            } else {
                assert!(near(bottom, 300 - 15 - 1, 1), "{edges}");
            }
        }
    }

    #[test]
    fn a_centered_mark_is_centered() {
        let mark = watermark(text("Ada", "#000000"), Placement::Center, 300);
        let (left, top, right, bottom) = bounds(&drawn(white(400, 300), &mark)).unwrap();
        assert!(near(left + right, 399, 2) && near(top + bottom, 299, 2));
        assert!(near(right - left + 1, 120, 2));
    }

    #[test]
    fn an_image_mark_keeps_its_proportions_and_lands_on_whole_pixels() {
        // 40 × 20 at 25 % of 400 is 100 × 50, 15 pixels in from the corner.
        let mark = watermark(
            solid(40, 20, [255, 0, 0, 255]),
            corner(Corner::BottomRight, 50),
            250,
        );
        let image = drawn(white(400, 300), &mark);
        assert_eq!(bounds(&image), Some((285, 235, 384, 284)));
        assert_eq!(image.get_pixel(285, 235), &Rgb([255, 0, 0]));
        assert_eq!(image.get_pixel(384, 284), &Rgb([255, 0, 0]));
    }

    #[test]
    fn opacity_mixes_the_mark_with_the_image() {
        let mut mark = watermark(solid(10, 10, [0, 0, 255, 255]), Placement::Center, 200);
        mark.opacity = 40;
        let image = drawn(white(100, 100), &mark);
        // 40 % of blue over 60 % of white.
        assert_eq!(image.get_pixel(50, 50), &Rgb([153, 153, 255]));
        assert_eq!(image.get_pixel(5, 5), &WHITE);

        let mut mark = watermark(text("Ada", "#000000"), Placement::Center, 600);
        mark.opacity = 50;
        let image = drawn(white(400, 300), &mark);
        let darkest = image.pixels().map(|pixel| pixel.0[0]).min().unwrap();
        assert!(near(u32::from(darkest), 128, 1), "darkest {darkest}");
    }

    #[test]
    fn tiles_cover_the_image_in_turned_rows_with_the_spacing() {
        // Marks of 50 × 50 with gaps of 25: one every 75 pixels.
        let level = watermark(solid(10, 10, [0, 0, 0, 255]), tiled(0, 50), 100);
        let image = drawn(white(500, 500), &level);
        let black = |x: u32, y: u32| image.get_pixel(x, y).0[0] < 20;
        let clear = |x: u32, y: u32| image.get_pixel(x, y) == &WHITE;
        // One mark centered, the next along a row after a gap.
        assert!(black(250, 250) && clear(287, 250) && black(325, 250) && clear(212, 250));
        assert!(black(250, 225) && black(274, 274) && clear(250, 290));
        // The next row is shifted half a step along.
        assert!(black(288, 325) && clear(250, 325));
        // Every corner of the image has marks.
        for (x, y) in [(0, 0), (440, 0), (0, 440), (440, 440)] {
            let marked = (x..x + 60).any(|x| (y..y + 60).any(|y| black(x, y)));
            assert!(marked, "nothing near {x}, {y}");
        }

        let turned = watermark(solid(10, 10, [0, 0, 0, 255]), tiled(45, 50), 100);
        let image = drawn(white(500, 500), &turned);
        let black = |x: f64, y: f64| image.get_pixel(x as u32, y as u32).0[0] < 20;
        let clear = |x: f64, y: f64| image.get_pixel(x as u32, y as u32) == &WHITE;
        // Rows rise to the right at 45°: along one, a mark every 75 pixels.
        let along = |distance: f64| {
            let step = distance * std::f64::consts::FRAC_1_SQRT_2;
            (250.0 + step, 250.0 - step)
        };
        let (x, y) = along(75.0);
        assert!(black(250.0, 250.0) && black(x, y));
        let (x, y) = along(37.5);
        assert!(clear(x, y));
        // Each mark is turned too: a diamond now, reaching past where a
        // level square's side was, and short of where its corner was.
        assert!(black(250.0 + 33.0, 250.0) && clear(250.0 + 20.0, 250.0 + 20.0));
    }

    #[test]
    fn the_same_watermark_on_a_copy_twice_the_size_is_twice_the_size() {
        let marks = [
            Watermark {
                mark: Mark::Text {
                    text: "© 2026 Ada".to_owned(),
                    weight: Weight::Regular,
                    color: "#203040".to_owned(),
                    shadow: true,
                    font: None,
                    italic: false,
                },
                placement: corner(Corner::BottomRight, 40),
                size: 300,
                opacity: 80,
            },
            watermark(solid(30, 20, [200, 40, 40, 255]), Placement::Center, 450),
            watermark(text("Ada", "#000000"), corner(Corner::TopLeft, 120), 200),
            watermark(
                text("Ada", "#000000"),
                Placement::Free { x: 700, y: 250 },
                200,
            ),
        ];
        for mark in &marks {
            let small = bounds(&drawn(white(300, 200), mark)).unwrap();
            let large = bounds(&drawn(white(600, 400), mark)).unwrap();
            let doubled = [small.0 * 2, small.1 * 2, small.2 * 2 + 1, small.3 * 2 + 1];
            for (side, expected) in [large.0, large.1, large.2, large.3]
                .into_iter()
                .zip(doubled)
            {
                assert!(
                    near(side, expected, 3),
                    "{mark:?}: {small:?} then {large:?}"
                );
            }
        }

        // Tiled, the marks cover the same share of the image.
        let tiled = Watermark {
            mark: text("Ada", "#000000"),
            placement: Placement::Tiled {
                angle: 30,
                spacing: 80,
                offset_x: 130,
                offset_y: -270,
            },
            size: 150,
            opacity: 100,
        };
        let small = dark(&drawn(white(300, 200), &tiled)) as f64;
        let large = dark(&drawn(white(600, 400), &tiled)) as f64;
        assert!(
            small > 0.0 && (large / small / 4.0 - 1.0).abs() < 0.08,
            "{small} then {large}"
        );

        // A dragged pattern moves twice as far: marks of 30 × 30 with gaps
        // of 100, from a mark centered at 210, 80, are marks of 60 × 60
        // with gaps of 200 from 420, 160, every pixel where it was doubled.
        let dragged = watermark(
            solid(10, 10, [0, 0, 0, 255]),
            Placement::Tiled {
                angle: 0,
                spacing: 500,
                offset_x: 200,
                offset_y: -100,
            },
            100,
        );
        let small = drawn(white(300, 200), &dragged);
        let large = drawn(white(600, 400), &dragged);
        assert!(small.get_pixel(210, 80) != &WHITE && small.get_pixel(150, 100) == &WHITE);
        for (x, y, pixel) in small.enumerate_pixels() {
            for (dx, dy) in [(0, 0), (1, 1)] {
                assert_eq!(
                    large.get_pixel(2 * x + dx, 2 * y + dy),
                    pixel,
                    "at {x}, {y}"
                );
            }
        }
    }

    #[test]
    fn a_free_mark_lands_where_asked_and_keeps_its_center_on_the_image() {
        // 40 × 20 at 25 % of 400 is 100 × 50, here centered at 100, 180.
        let at = |x, y| {
            watermark(
                solid(40, 20, [255, 0, 0, 255]),
                Placement::Free { x, y },
                250,
            )
        };
        let image = drawn(white(400, 300), &at(250, 600));
        assert_eq!(bounds(&image), Some((50, 155, 149, 204)));
        assert_eq!(image.get_pixel(50, 155), &Rgb([255, 0, 0]));
        // At the edges the center is on the image, and the rest is cut off.
        assert_eq!(
            bounds(&drawn(white(400, 300), &at(0, 1000))),
            Some((0, 275, 49, 299))
        );
        assert_eq!(
            bounds(&drawn(white(400, 300), &at(1000, 0))),
            Some((350, 0, 399, 24))
        );
        assert!(at(1000, 1000).validate().is_ok());
        assert!(matches!(
            at(1001, 500).validate(),
            Err(Error::InvalidEdit(_))
        ));
        assert!(matches!(
            at(500, 1001).validate(),
            Err(Error::InvalidEdit(_))
        ));

        // Text is centered there by its ink: at 280, 75.
        let mark = watermark(
            text("Ada", "#000000"),
            Placement::Free { x: 700, y: 250 },
            250,
        );
        let (left, top, right, bottom) = bounds(&drawn(white(400, 300), &mark)).unwrap();
        assert!(
            near(left + right, 559, 2) && near(top + bottom, 149, 2),
            "ink at {left}, {top} to {right}, {bottom}"
        );
    }

    #[test]
    fn a_tiled_offset_moves_the_whole_pattern() {
        // 100 thousandths of 500 is 50 pixels right, −40 is 20 pixels up;
        // inside the image, every pixel is where it was, moved that far.
        for angle in [0, 30] {
            let level = watermark(solid(10, 10, [0, 0, 0, 255]), tiled(angle, 50), 100);
            let mut moved = level.clone();
            moved.placement = Placement::Tiled {
                angle,
                spacing: 50,
                offset_x: 100,
                offset_y: -40,
            };
            let (before, after) = (
                drawn(white(500, 500), &level),
                drawn(white(500, 500), &moved),
            );
            assert_ne!(before, after);
            for y in 100..400 {
                for x in 100..400 {
                    assert_eq!(
                        after.get_pixel(x + 50, y - 20),
                        before.get_pixel(x, y),
                        "{angle}°: at {x}, {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_area_is_where_the_mark_is_drawn() {
        for placement in [
            corner(Corner::TopRight, 50),
            Placement::Center,
            Placement::Free { x: 300, y: 800 },
        ] {
            for mark in [text("Ada", "#000000"), solid(40, 20, [0, 0, 0, 255])] {
                let mark = watermark(mark, placement, 250);
                let found = area(&mark, (400, 300)).unwrap().expect("no area");
                let (left, top, right, bottom) = bounds(&drawn(white(400, 300), &mark)).unwrap();
                let edges = [
                    (left, found.x * 400.0),
                    (top, found.y * 300.0),
                    (right + 1, (found.x + found.width) * 400.0),
                    (bottom + 1, (found.y + found.height) * 300.0),
                ];
                for (ink, laid_out) in edges {
                    assert!(
                        near(ink, laid_out.round() as u32, 1),
                        "{mark:?}: drawn to {ink}, laid out to {laid_out}"
                    );
                }
            }
        }
        // Tiles cover the image.
        let pattern = watermark(text("Ada", "#000000"), tiled(30, 100), 250);
        assert_eq!(area(&pattern, (400, 300)).unwrap(), None);
    }

    #[test]
    fn deep_images_keep_their_depth_and_alpha_grows_under_the_mark() {
        let deep =
            DynamicImage::ImageRgb16(ImageBuffer::from_pixel(100, 100, image::Rgb([1000; 3])));
        let mut mark = watermark(solid(10, 10, [255, 255, 255, 255]), Placement::Center, 200);
        mark.opacity = 50;
        let DynamicImage::ImageRgb16(result) = apply(deep, &mark).unwrap() else {
            panic!("16-bit RGB became another type");
        };
        // Half of white over half of 1000, in 16-bit steps.
        assert!(
            result
                .get_pixel(50, 50)
                .0
                .iter()
                .all(|&value| value.abs_diff(33268) <= 1)
        );
        assert_eq!(result.get_pixel(5, 5).0, [1000; 3]);

        let clear = DynamicImage::ImageRgba8(RgbaImage::new(100, 100));
        let mut mark = watermark(solid(10, 10, [255, 0, 0, 255]), Placement::Center, 200);
        mark.opacity = 50;
        let result = apply(clear, &mark).unwrap().into_rgba8();
        assert_eq!(result.get_pixel(50, 50), &Rgba([255, 0, 0, 128]));
        assert_eq!(result.get_pixel(5, 5), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn gray_stays_gray_unless_the_mark_has_color() {
        let gray = || DynamicImage::ImageLuma8(ImageBuffer::from_pixel(200, 100, Luma([100])));
        let light = watermark(text("Ada", "#ffffff"), Placement::Center, 500);
        let DynamicImage::ImageLuma8(result) = apply(gray(), &light).unwrap() else {
            panic!("white text made gray into color");
        };
        assert!(result.pixels().any(|pixel| pixel.0[0] > 200));

        let red = watermark(text("Ada", "#ff0000"), Placement::Center, 500);
        assert!(matches!(
            apply(gray(), &red).unwrap(),
            DynamicImage::ImageRgb8(_)
        ));

        let gray_alpha = DynamicImage::ImageLumaA16(ImageBuffer::from_pixel(50, 50, LumaA([0, 0])));
        let mark = watermark(solid(4, 4, [0, 200, 0, 255]), Placement::Center, 500);
        let DynamicImage::ImageRgba16(result) = apply(gray_alpha, &mark).unwrap() else {
            panic!("16-bit gray with alpha did not become 16-bit RGBA");
        };
        assert_eq!(result.get_pixel(25, 25).0, [0, 200 * 257, 0, 65535]);
    }

    #[test]
    fn bold_is_heavier_and_a_shadow_shows_light_text_on_light_pixels() {
        let weighted = |weight| Watermark {
            mark: Mark::Text {
                text: "Watermark".to_owned(),
                weight,
                color: "#000000".to_owned(),
                shadow: false,
                font: None,
                italic: false,
            },
            placement: Placement::Center,
            size: 800,
            opacity: 100,
        };
        let regular = dark(&drawn(white(400, 200), &weighted(Weight::Regular)));
        let bold = dark(&drawn(white(400, 200), &weighted(Weight::Bold)));
        assert!(
            bold as f64 > regular as f64 * 1.1,
            "regular {regular}, bold {bold}"
        );

        let shadowed = |shadow| Watermark {
            mark: Mark::Text {
                text: "Ada".to_owned(),
                weight: Weight::Bold,
                color: "#ffffff".to_owned(),
                shadow,
                font: None,
                italic: false,
            },
            placement: Placement::Center,
            size: 500,
            opacity: 100,
        };
        assert_eq!(bounds(&drawn(white(300, 200), &shadowed(false))), None);
        let image = drawn(white(300, 200), &shadowed(true));
        let darkest = image.pixels().map(|pixel| pixel.0[0]).min().unwrap();
        assert!(darkest < 220, "the shadow is too faint: {darkest}");
    }

    #[test]
    fn italic_and_preview_stamp_render_cleanly() {
        let mark = Watermark {
            mark: Mark::Text {
                text: "Italic Stamp".to_owned(),
                weight: Weight::Regular,
                color: "#000000".to_owned(),
                shadow: true,
                font: Some("Inter".to_owned()),
                italic: true,
            },
            placement: Placement::Center,
            size: 400,
            opacity: 80,
        };
        let stamp = preview_stamp(&mark, (800, 600)).unwrap();
        assert!(stamp.data_url.starts_with("data:image/png;base64,"));
        assert!(stamp.ink_width > 0.35 && stamp.ink_width < 0.45);
        assert!(stamp.ink_height > 0.0);
    }

    #[test]
    fn chinese_text_falls_back_to_the_systems_fonts() {
        let mark = watermark(text("水印 Ada", "#000000"), Placement::Center, 600);
        let latin = watermark(text("Ada", "#000000"), Placement::Center, 600);
        assert!(bounds(&drawn(white(400, 200), &mark)).is_some());
        // With a font for the Chinese installed, it takes room of its own:
        // "Ada" alone, scaled to the same width, is taller.
        let (_, top, _, bottom) = bounds(&drawn(white(400, 200), &mark)).unwrap();
        let (_, latin_top, _, latin_bottom) = bounds(&drawn(white(400, 200), &latin)).unwrap();
        assert!(bottom - top <= latin_bottom - latin_top, "{top}..{bottom}");
    }

    #[test]
    fn an_image_mark_keeps_its_pixels_when_its_file_changes_or_goes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("logo.png");
        let save = |color: [u8; 4]| {
            RgbaImage::from_pixel(8, 8, Rgba(color))
                .save_with_format(&path, ImageFormat::Png)
                .unwrap();
        };
        save([255, 0, 0, 255]);
        let key = load_image(&path).unwrap();
        let mark = watermark(
            Mark::Image {
                key,
                name: "logo.png".to_owned(),
            },
            Placement::Center,
            500,
        );
        save([0, 0, 255, 255]);
        assert_eq!(
            drawn(white(40, 40), &mark).get_pixel(20, 20),
            &Rgb([255, 0, 0])
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            drawn(white(40, 40), &mark).get_pixel(20, 20),
            &Rgb([255, 0, 0])
        );

        // The same pixels are kept once, under one key.
        let again = RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255]));
        let Mark::Image { key, .. } = &mark.mark else {
            unreachable!()
        };
        assert_eq!(&keep_image(DynamicImage::ImageRgba8(again)).unwrap(), key);
        assert!(matches!(load_image(&path), Err(Error::Io(_))));
    }

    #[test]
    fn an_image_not_in_memory_asks_to_be_chosen_again() {
        let mark = watermark(
            Mark::Image {
                key: "0123456789abcdef0123456789abcdef".to_owned(),
                name: "logo.png".to_owned(),
            },
            Placement::Center,
            500,
        );
        let message = "the watermark's image is no longer in memory; choose it again";
        assert!(matches!(mark.validate(), Err(Error::InvalidEdit(text)) if text == message));
        assert!(
            matches!(apply(white(10, 10), &mark), Err(Error::InvalidEdit(text)) if text == message)
        );
    }

    #[test]
    fn settings_out_of_range_are_refused() {
        let valid = watermark(text("Ada", "#ffffff"), corner(Corner::TopLeft, 30), 250);
        assert!(valid.validate().is_ok());
        let refused = |change: &dyn Fn(&mut Watermark)| {
            let mut mark = valid.clone();
            change(&mut mark);
            matches!(mark.validate(), Err(Error::InvalidEdit(_)))
        };
        assert!(refused(&|mark| mark.mark = text(" \u{3000} ", "#ffffff")));
        assert!(refused(&|mark| mark.mark = text("two\nlines", "#ffffff")));
        assert!(refused(
            &|mark| mark.mark = text(&"a".repeat(501), "#ffffff")
        ));
        assert!(refused(&|mark| mark.mark = text("Ada", "white")));
        assert!(refused(&|mark| mark.size = 19));
        assert!(refused(&|mark| mark.size = 1001));
        assert!(refused(&|mark| mark.opacity = 0));
        assert!(refused(&|mark| mark.opacity = 101));
        assert!(refused(
            &|mark| mark.placement = corner(Corner::TopLeft, 201)
        ));
        assert!(refused(&|mark| mark.placement = tiled(-46, 0)));
        assert!(refused(&|mark| mark.placement = tiled(0, 501)));
        let dragged = |offset_x, offset_y| Placement::Tiled {
            angle: 0,
            spacing: 0,
            offset_x,
            offset_y,
        };
        assert!(!refused(&|mark| mark.placement = dragged(-1000, 1000)));
        assert!(refused(&|mark| mark.placement = dragged(1001, 0)));
        assert!(refused(&|mark| mark.placement = dragged(0, -1001)));
        assert!(refused(
            &|mark| mark.placement = Placement::Free { x: 1001, y: 0 }
        ));
        // Escaped for the SVG, not read as markup.
        assert!(
            watermark(text("<b>&amp;", "#000000"), Placement::Center, 500)
                .validate()
                .is_ok()
        );
        assert!(
            bounds(&drawn(
                white(200, 100),
                &watermark(text("<b>&amp;", "#000000"), Placement::Center, 500)
            ))
            .is_some()
        );
    }

    #[test]
    fn the_operation_reads_as_the_ui_sends_it() {
        let json = r##"{"kind":"watermark","mark":{"kind":"text","text":"© 2026 Ada","weight":"regular","color":"#ffffff","shadow":true},"placement":{"kind":"corner","corner":"bottomRight","margin":30},"size":250,"opacity":70}"##;
        let op: Op = serde_json::from_str(json).unwrap();
        let Op::Watermark(watermark) = &op else {
            panic!("not a watermark: {op:?}");
        };
        assert_eq!(watermark.placement, corner(Corner::BottomRight, 30));
        assert_eq!(op.output_size((640, 480)).unwrap(), (640, 480));
        let back: serde_json::Value = serde_json::to_value(&op).unwrap();
        assert_eq!(
            back,
            serde_json::from_str::<serde_json::Value>(json).unwrap()
        );
        for (json, placement) in [
            (
                r#"{"kind":"tiled","angle":-30,"spacing":100,"offsetX":-250,"offsetY":40}"#,
                Placement::Tiled {
                    angle: -30,
                    spacing: 100,
                    offset_x: -250,
                    offset_y: 40,
                },
            ),
            (
                r#"{"kind":"free","x":620,"y":180}"#,
                Placement::Free { x: 620, y: 180 },
            ),
        ] {
            assert_eq!(serde_json::from_str::<Placement>(json).unwrap(), placement);
            assert_eq!(serde_json::to_string(&placement).unwrap(), json);
        }
    }

    #[test]
    fn preview_stamp_caps_tall_image_mark_height() {
        let tall = RgbaImage::from_pixel(30, 4096, Rgba([255, 0, 0, 255]));
        let key = keep_image(DynamicImage::ImageRgba8(tall)).unwrap();
        let mark = watermark(
            Mark::Image {
                key,
                name: "tall.png".to_owned(),
            },
            Placement::Center,
            500,
        );
        let stamp = preview_stamp(&mark, (4000, 4000)).unwrap();
        let raw_b64 = stamp
            .data_url
            .strip_prefix("data:image/png;base64,")
            .unwrap();
        let decoded_png = base64::engine::general_purpose::STANDARD
            .decode(raw_b64)
            .unwrap();
        let img = image::load_from_memory(&decoded_png).unwrap();
        assert!(
            img.width().max(img.height()) <= 1200,
            "stamp exceeded 1200 px cap: {}x{}",
            img.width(),
            img.height()
        );
    }

    #[test]
    fn watermark_validates_font_and_wraps_shadowed_synthetic_italic_in_group() {
        for bad_font in [
            "Inter', 'Evil",
            r"Inter\",
            "Inter;font-size:99",
            "Inter\u{FFFE}",
            &"A".repeat(201),
        ] {
            let mut mark = watermark(text("Hello", "#ffffff"), Placement::Center, 200);
            if let Mark::Text { font, .. } = &mut mark.mark {
                *font = Some(bad_font.to_owned());
            }
            assert!(mark.validate().is_err(), "accepted bad font {bad_font:?}");
        }
        assert!(
            watermark(text("Bad\u{FFFF}", "#ffffff"), Placement::Center, 200)
                .validate()
                .is_err()
        );

        let region = Rect::from_ltrb(-10.0, -50.0, 200.0, 20.0).unwrap();
        let svg = text_svg(
            "Top",
            Weight::Regular,
            "#ffffff",
            None,
            true,
            Some(("#000000", region)),
        );
        assert!(svg.contains(r#"<g filter="url(#shadow)"><text "#), "{svg}");
        assert!(svg.contains(r#"transform="skewX(-11)""#), "{svg}");
        assert!(svg.contains("</text></g></svg>"), "{svg}");
    }
}
