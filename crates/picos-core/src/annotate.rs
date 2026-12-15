//! Annotations (DESIGN.md §6.4): what the annotate tool drew, baked into
//! an image's pixels.
//!
//! Redactions and magnifier discs replace pixels, so they are done here
//! from the shapes. Everything else is drawn from the SVG document the UI
//! made of the shapes, the same text the webview shows, rendered with
//! `resvg`; so Rust needs no second drawing of every shape kind, and only
//! checks them.

use std::ops::RangeInclusive;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use image::{DynamicImage, ImageBuffer, Pixel, Primitive};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, FontResolver, fontdb};
use serde::{Deserialize, Serialize};
use skrifa::{FontRef, MetadataProvider, Tag};

use crate::edit::{Channel, sample};
use crate::{Error, Result};

/// Most shapes one annotation may hold, far past what anyone draws.
pub const MAX_SHAPES: usize = 10_000;

/// Most points the pen and highlighter strokes of one annotation may hold
/// together.
pub const MAX_POINTS: usize = 1_000_000;

/// Longest text shape, in characters.
pub const MAX_TEXT: usize = 10_000;

/// Largest SVG document, in bytes: room for [`MAX_POINTS`] points at about
/// 30 bytes each.
pub const MAX_SVG: usize = 32 << 20;

/// Sizes a redaction's cells may have, in pixels. One-pixel cells would
/// pixelate nothing.
pub const CELL_SIZES: RangeInclusive<u32> = 2..=1024;

/// How many times a magnifier may enlarge.
pub const ZOOMS: RangeInclusive<f64> = 1.0..=16.0;

/// A position in pixels of the image an annotation is drawn on, from its
/// top-left corner; fractions are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A rectangle in pixels of the image, like [`Point`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How a redaction replaces the pixels it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RedactMode {
    /// Opaque black, the default: nothing of what was there survives.
    Solid,
    /// Each cell takes its mean.
    Pixelate,
    /// Blends bilinearly between the cell means at the cells' centers.
    Blur,
}

/// One thing the annotate tool drew. Serializes with a `kind` tag, e.g.
/// `{"kind":"line","from":{"x":0,"y":0},"to":…,"color":"#ff3b30","stroke":4}`.
/// Colors are `#rrggbb`; `stroke` is a line width in pixels.
///
/// Only [`Shape::Redact`] and [`Shape::Magnifier`] are drawn from here;
/// the SVG draws the rest, and the magnifier's rings and line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Shape {
    Line {
        from: Point,
        to: Point,
        color: String,
        stroke: f64,
    },
    /// A line with a filled head at `to`.
    Arrow {
        from: Point,
        to: Point,
        color: String,
        stroke: f64,
    },
    Rect {
        rect: Rect,
        color: String,
        stroke: f64,
        fill: bool,
    },
    Ellipse {
        rect: Rect,
        color: String,
        stroke: f64,
        fill: bool,
    },
    Pen {
        points: Vec<Point>,
        color: String,
        stroke: f64,
    },
    Highlighter {
        points: Vec<Point>,
        color: String,
        stroke: f64,
    },
    /// Lines split at `\n`, with `at` the top left and `size` the font
    /// size.
    Text {
        at: Point,
        text: String,
        color: String,
        size: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        italic: bool,
    },
    /// A filled circle with `number` in it.
    Badge {
        center: Point,
        number: u32,
        color: String,
        radius: f64,
    },
    /// Replaces the pixels `rect` covers, widened to whole pixels, in
    /// square cells of `cell` pixels from its top-left corner.
    Redact {
        rect: Rect,
        mode: RedactMode,
        cell: u32,
    },
    /// A disc of `radius` at `target` showing the area around `source`
    /// enlarged `zoom` times.
    Magnifier {
        source: Point,
        target: Point,
        radius: f64,
        zoom: f64,
        color: String,
        stroke: f64,
    },
}

/// Checks that `shapes` and `svg` can be drawn: every number finite, sizes
/// not negative, colors `#rrggbb`, everything within the limits above,
/// and `svg` a document `usvg` parses.
pub fn validate(shapes: &[Shape], svg: &str) -> Result<()> {
    check(shapes, svg)?;
    // Text is not laid out here, so checking never loads a font.
    parse(svg, None).map(drop)
}

/// Draws `shapes` and `svg` on `image` (DESIGN.md §6.4): every redaction
/// in order, then every magnifier disc, sampling the image as redacted, so
/// no disc shows what a redaction hid; then `svg` over the top, one SVG
/// unit to a pixel. A gray image becomes RGB of the same depth; 8-bit,
/// 16-bit, and floating-point stay as they were. Fails as [`validate`]
/// does.
pub fn render(image: DynamicImage, shapes: &[Shape], svg: &str) -> Result<DynamicImage> {
    check(shapes, svg)?;
    let tree = parse(svg, Some(&FONTS))?;
    Ok(match image {
        DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_) => {
            DynamicImage::ImageRgb8(draw(image.into_rgb8(), shapes, &tree)?)
        }
        DynamicImage::ImageLumaA8(_) | DynamicImage::ImageRgba8(_) => {
            DynamicImage::ImageRgba8(draw(image.into_rgba8(), shapes, &tree)?)
        }
        DynamicImage::ImageLuma16(_) | DynamicImage::ImageRgb16(_) => {
            DynamicImage::ImageRgb16(draw(image.into_rgb16(), shapes, &tree)?)
        }
        DynamicImage::ImageLumaA16(_) | DynamicImage::ImageRgba16(_) => {
            DynamicImage::ImageRgba16(draw(image.into_rgba16(), shapes, &tree)?)
        }
        DynamicImage::ImageRgb32F(_) => {
            DynamicImage::ImageRgb32F(draw(image.into_rgb32f(), shapes, &tree)?)
        }
        // `DynamicImage` is non-exhaustive; a future layout draws as RGBA.
        _ => DynamicImage::ImageRgba32F(draw(image.into_rgba32f(), shapes, &tree)?),
    })
}

/// Everything [`validate`] checks but the SVG's parsing.
fn check(shapes: &[Shape], svg: &str) -> Result<()> {
    if shapes.len() > MAX_SHAPES {
        return Err(Error::InvalidEdit(
            "an annotation holds at most 10,000 shapes",
        ));
    }
    if svg.len() > MAX_SVG {
        return Err(Error::InvalidEdit("an annotation's SVG is over 32 MiB"));
    }
    let mut points = 0;
    for shape in shapes {
        shape.check(&mut points)?;
    }
    Ok(())
}

impl Shape {
    /// Checks this shape, adding its freehand points to `points`.
    fn check(&self, points: &mut usize) -> Result<()> {
        match self {
            Shape::Line {
                from,
                to,
                color,
                stroke,
            }
            | Shape::Arrow {
                from,
                to,
                color,
                stroke,
            } => {
                check_point(from)?;
                check_point(to)?;
                check_color(color)?;
                check_size(*stroke)
            }
            Shape::Rect {
                rect,
                color,
                stroke,
                ..
            }
            | Shape::Ellipse {
                rect,
                color,
                stroke,
                ..
            } => {
                check_rect(rect)?;
                check_color(color)?;
                check_size(*stroke)
            }
            Shape::Pen {
                points: line,
                color,
                stroke,
            }
            | Shape::Highlighter {
                points: line,
                color,
                stroke,
            } => {
                *points += line.len();
                if *points > MAX_POINTS {
                    return Err(Error::InvalidEdit(
                        "an annotation's strokes hold at most 1,000,000 points",
                    ));
                }
                line.iter().try_for_each(check_point)?;
                check_color(color)?;
                check_size(*stroke)
            }
            Shape::Text {
                at,
                text,
                color,
                size,
                ..
            } => {
                if text.chars().nth(MAX_TEXT).is_some() {
                    return Err(Error::InvalidEdit("a text holds at most 10,000 characters"));
                }
                check_point(at)?;
                check_color(color)?;
                check_size(*size)
            }
            Shape::Badge {
                center,
                number,
                color,
                radius,
            } => {
                if *number == 0 {
                    return Err(Error::InvalidEdit("a badge's number starts at 1"));
                }
                check_point(center)?;
                check_color(color)?;
                check_size(*radius)
            }
            Shape::Redact { rect, cell, .. } => {
                check_rect(rect)?;
                if !(rect.width > 0.0 && rect.height > 0.0) {
                    return Err(Error::InvalidEdit("a redaction must cover something"));
                }
                if !CELL_SIZES.contains(cell) {
                    return Err(Error::InvalidEdit(
                        "a redaction's cells are 2 to 1,024 pixels",
                    ));
                }
                Ok(())
            }
            Shape::Magnifier {
                source,
                target,
                radius,
                zoom,
                color,
                stroke,
            } => {
                check_point(source)?;
                check_point(target)?;
                if !(radius.is_finite() && *radius > 0.0) {
                    return Err(Error::InvalidEdit("a magnifier's radius must be positive"));
                }
                if !ZOOMS.contains(zoom) {
                    return Err(Error::InvalidEdit("a magnifier enlarges 1 to 16 times"));
                }
                check_color(color)?;
                check_size(*stroke)
            }
        }
    }
}

fn check_point(point: &Point) -> Result<()> {
    if point.x.is_finite() && point.y.is_finite() {
        Ok(())
    } else {
        Err(Error::InvalidEdit(
            "a shape's position is not a finite number",
        ))
    }
}

fn check_rect(rect: &Rect) -> Result<()> {
    check_point(&Point {
        x: rect.x,
        y: rect.y,
    })?;
    if rect.width.is_finite() && rect.height.is_finite() {
        Ok(())
    } else {
        Err(Error::InvalidEdit("a shape's size is not a finite number"))
    }
}

/// A line width, font size, or radius.
fn check_size(size: f64) -> Result<()> {
    if size.is_finite() && size >= 0.0 {
        Ok(())
    } else {
        Err(Error::InvalidEdit(
            "a line width, text size, or radius is negative or not finite",
        ))
    }
}

fn check_color(color: &str) -> Result<()> {
    match color.as_bytes() {
        [b'#', digits @ ..] if digits.len() == 6 && digits.iter().all(u8::is_ascii_hexdigit) => {
            Ok(())
        }
        _ => Err(Error::InvalidEdit("a color is not #rrggbb")),
    }
}

/// Parses `svg` with nothing loaded from outside it: no files, no URLs, no
/// embedded images. Text is laid out with `fonts`, or left out without.
fn parse(svg: &str, fonts: Option<&dyn FontResolver>) -> Result<usvg::Tree> {
    let options = usvg::Options {
        // For text that names no family; the UI always names Inter.
        font_family: INTER_FAMILY.to_owned(),
        ..usvg::Options::default()
    };
    let mut resolvers = usvg::Resolvers {
        // usvg reads files named by `<image href>` unless told otherwise.
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..usvg::Resolvers::default()
    };
    let rewritten;
    let source = if let Some(fonts) = fonts {
        resolvers.font = fonts;
        if svg.contains(r#"font-style="italic""#) {
            rewritten = skew_missing_italics(svg);
            rewritten.as_str()
        } else {
            svg
        }
    } else {
        svg
    };
    usvg::Tree::from_str(source, &options, &resolvers)
        .map_err(|_| Error::InvalidEdit("the annotation's SVG does not parse"))
}

/// Adds a synthetic oblique skew around `(x, y)` on `<text>` elements whose
/// primary font family lacks a real italic face (such as bundled Inter), so
/// `resvg` matches the browser's faux-italic rendering.
fn skew_missing_italics(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 64);
    let mut rest = svg;
    while let Some(start) = rest.find("<text ") {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        let tag = &after[..=end];
        if attr_value(tag, "font-style") == Some("italic") && attr_value(tag, "transform").is_none()
        {
            let decoded_family = attr_value(tag, "font-family").map(unescape_xml_attr);
            let primary = decoded_family
                .as_deref()
                .and_then(|list| list.split(',').next())
                .map(|part| part.trim().trim_matches('\'').trim_matches('"'))
                .unwrap_or(INTER_FAMILY);
            if !family_has_italic(primary) {
                let x = attr_value(tag, "x")
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let y = attr_value(tag, "y")
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let skew = if x == 0.0 && y == 0.0 {
                    r#" transform="skewX(-11)""#.to_owned()
                } else {
                    let nx = if x == 0.0 { 0.0 } else { -x };
                    let ny = if y == 0.0 { 0.0 } else { -y };
                    format!(r#" transform="translate({x} {y}) skewX(-11) translate({nx} {ny})""#)
                };
                if tag[..end].ends_with('/') {
                    out.push_str(&tag[..end - 1]);
                    out.push_str(&skew);
                    out.push_str("/>");
                } else {
                    out.push_str(&tag[..end]);
                    out.push_str(&skew);
                    out.push('>');
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        out.push_str(tag);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Finds an XML attribute `name="..."` preceded by ASCII whitespace so `y=`
/// never matches inside `font-family=`.
fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(r#"{name}=""#);
    let mut offset = 0;
    while let Some(pos) = tag[offset..].find(&needle) {
        let abs = offset + pos;
        let preceded_by_ws = abs > 0 && tag.as_bytes()[abs - 1].is_ascii_whitespace();
        let value_start = abs + needle.len();
        if preceded_by_ws {
            let end = tag[value_start..].find('"')?;
            return Some(&tag[value_start..value_start + end]);
        }
        offset = value_start;
    }
    None
}

/// Decodes standard XML character entities in an attribute value so
/// `font-family="&#39;Georgia&#39;, ..."` resolves to `'Georgia', ...`.
fn unescape_xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with('#') => {
                let code = if let Some(hex) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    entity[1..].parse::<u32>().ok()
                };
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
            _ => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

/// Parses `svg` as [`render`] does, its text laid out with the fonts
/// annotations use, for other operations that draw text (watermarks).
pub(crate) fn parse_with_fonts(svg: &str) -> Result<usvg::Tree> {
    parse(svg, Some(&FONTS))
}

/// Bundled Inter first, followed by readable installed system font family names
/// sorted alphabetically (skipping hidden dot-prefixed macOS private families).
pub fn font_families() -> Vec<String> {
    let system = &*FONTS.system;
    let mut names: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    seen.insert(INTER_FAMILY.to_ascii_lowercase());
    seen.insert(INTER_REGULAR_FAMILY.to_ascii_lowercase());
    for face in system.database.faces() {
        if let Some((family, _)) = face.families.first() {
            let trimmed = family.trim();
            if trimmed.is_empty() || trimmed.starts_with('.') {
                continue;
            }
            if seen.insert(trimmed.to_ascii_lowercase()) {
                names.push(trimmed.to_owned());
            }
        }
    }
    names.sort_by_key(|name| name.to_ascii_lowercase());
    let mut result = Vec::with_capacity(names.len() + 1);
    result.push(INTER_FAMILY.to_owned());
    result.extend(names);
    result
}

/// Whether `family` has a real italic or oblique face in the system font database.
/// Bundled Inter carries only Regular and SemiBold upright faces, so callers apply
/// a synthetic oblique skew when italic is requested on a family without one.
pub fn family_has_italic(family: &str) -> bool {
    if is_inter(family) || family.eq_ignore_ascii_case(INTER_REGULAR_FAMILY) {
        return false;
    }
    FONTS.system.database.faces().any(|face| {
        matches!(face.style, fontdb::Style::Italic | fontdb::Style::Oblique)
            && face
                .families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(family))
    })
}

/// Inter 4.1 SemiBold (OFL), the annotate tool's typeface; the webview
/// loads the same file under the same name.
static INTER: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
/// Inter 4.1 Regular (OFL), a watermark's regular weight. Text names it as
/// [`INTER_REGULAR_FAMILY`], so text naming "Inter" keeps SemiBold at any
/// weight, as the webview draws it. Its character map is SemiBold's.
static INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_FAMILY: &str = "Inter";
pub(crate) const INTER_REGULAR_FAMILY: &str = "Inter Regular";

/// A face's key is its place in [`System::ids`]. Inter is loaded first, so
/// its keys are known before the system's fonts are.
const INTER_KEY: usvg::FontKey = usvg::FontKey(0);
const INTER_REGULAR_KEY: usvg::FontKey = usvg::FontKey(1);

/// Set in the key of a face as text falling back from a primary face sees it:
/// without the characters the primary face has (see [`without_coverage`]).
/// Bits 32..62 encode the primary face index; bits 0..31 encode the fallback
/// face index.
const TRIMMED: u64 = 1 << 63;
const INDEX_MASK: u64 = 0xFFFF_FFFF;
const MAX_PRIMARY_INDEX: usize = (1 << 31) - 1;

/// The fonts for the SVG's text, one set for the whole process.
static FONTS: Fonts = Fonts {
    system: LazyLock::new(System::new),
    trimmed: Mutex::new(Vec::new()),
};

/// Inter, always at hand from the binary, and the system's fonts for the
/// characters Inter lacks, chosen as the webview chooses them.
struct Fonts {
    /// Listing the system's fonts opens every font file, so it waits until
    /// text first needs a character Inter does not have, or names a family
    /// other than Inter first; then it stays done.
    system: LazyLock<System>,
    /// Faces as text falling back from Inter sees them, each made once.
    trimmed: Mutex<Vec<(usvg::FontKey, usvg::FontData)>>,
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        match font.families().first() {
            Some(usvg::FontFamily::Named(name)) if is_inter(name) => Some(INTER_KEY),
            Some(usvg::FontFamily::Named(name))
                if name.eq_ignore_ascii_case(INTER_REGULAR_FAMILY) =>
            {
                Some(INTER_REGULAR_KEY)
            }
            _ => self.system.select_font(font),
        }
    }

    /// The text's own families first, in order, each at the weight nearest
    /// the one asked for; then any face with `c`, at the nearest weight its
    /// family has. So the Chinese in `Inter, 'Microsoft YaHei'` comes from
    /// Microsoft YaHei, as in the webview, not from whichever font with
    /// Chinese the system lists first.
    ///
    /// usvg shapes the whole text again with a fallback face and, when that
    /// face has every character of it, keeps all of its glyphs, the primary
    /// face's characters included. So any fallback face is handed over without
    /// the characters the primary face covers (whether Inter or a user-chosen
    /// system font), filling in only the missing glyphs as a browser does.
    fn select_fallback(
        &self,
        c: char,
        font: &usvg::Font,
        used: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        let system = &*self.system;
        let primary = used
            .first()
            .map(|key| (key.0 & INDEX_MASK) as usize)
            .filter(|&index| index <= MAX_PRIMARY_INDEX);
        let key = |index: usize| match primary {
            Some(primary) => usvg::FontKey(TRIMMED | ((primary as u64) << 32) | (index as u64)),
            None => usvg::FontKey(index as u64),
        };
        let usable = |index: usize| {
            !used
                .iter()
                .any(|used_key| (used_key.0 & INDEX_MASK) as usize == index)
                && system.has(index, c)
        };
        let listed = font
            .families()
            .iter()
            .filter_map(|family| match family {
                usvg::FontFamily::Named(name)
                    if !is_inter(name) && !name.eq_ignore_ascii_case(INTER_REGULAR_FAMILY) =>
                {
                    system.find(name, font)
                }
                _ => None,
            })
            .find(|&index| usable(index));
        let index = match listed {
            Some(index) => index,
            None => {
                let any = (0..system.ids.len()).find(|&index| usable(index))?;
                system
                    .family(any)
                    .and_then(|family| system.find(family, font))
                    .filter(|&index| usable(index))
                    .unwrap_or(any)
            }
        };
        Some(key(index))
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        match key {
            INTER_KEY => return Some(usvg::FontData::new(INTER, 0)),
            INTER_REGULAR_KEY => return Some(usvg::FontData::new(INTER_REGULAR, 0)),
            _ => {}
        }
        let index = usize::try_from(key.0 & INDEX_MASK).ok()?;
        if key.0 & TRIMMED == 0 {
            return self.system.load(index);
        }
        {
            let trimmed = self.trimmed.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, data)) = trimmed.iter().find(|(made, _)| *made == key) {
                return Some(data.clone());
            }
        }
        let primary = ((key.0 & !TRIMMED) >> 32) as usize;
        let excluded = self.system.coverage_of(primary);
        // A face that cannot be rewritten still draws, only perhaps over the
        // primary face's characters too.
        let data = self
            .system
            .with_data(index, |data, face| without_coverage(data, face, excluded))
            .flatten()
            .map(|data| usvg::FontData::new(data, 0))
            .or_else(|| self.system.load(index))?;
        let mut trimmed = self.trimmed.lock().unwrap_or_else(PoisonError::into_inner);
        if !trimmed.iter().any(|(made, _)| *made == key) {
            trimmed.push((key, data.clone()));
        }
        Some(data)
    }
}

fn is_inter(family: &str) -> bool {
    family.eq_ignore_ascii_case(INTER_FAMILY)
}

/// Inter, then every font the system has.
struct System {
    database: fontdb::Database,
    /// Each face's ID, in the order loaded.
    ids: Vec<fontdb::ID>,
    /// Lazily cached sorted inclusive Unicode codepoint ranges for each face,
    /// so fallback scans do not reopen or mmap every system font per miss.
    coverage: Vec<std::sync::OnceLock<Vec<(u32, u32)>>>,
}

impl System {
    fn new() -> Self {
        let mut database = fontdb::Database::new();
        // In the order of their keys.
        database.load_font_source(fontdb::Source::Binary(Arc::new(INTER)));
        database.load_font_source(fontdb::Source::Binary(Arc::new(INTER_REGULAR)));
        database.load_system_fonts();
        let ids: Vec<fontdb::ID> = database.faces().map(|face| face.id).collect();
        let coverage = (0..ids.len()).map(|_| std::sync::OnceLock::new()).collect();
        Self {
            database,
            ids,
            coverage,
        }
    }

    fn index(&self, id: fontdb::ID) -> Option<usize> {
        self.ids.iter().position(|&known| known == id)
    }

    /// The first of `font`'s families installed, else a serif face, as
    /// usvg's own resolver chooses.
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        let families: Vec<fontdb::Family> = font
            .families()
            .iter()
            .map(|family| match family {
                usvg::FontFamily::Serif => fontdb::Family::Serif,
                usvg::FontFamily::SansSerif => fontdb::Family::SansSerif,
                usvg::FontFamily::Cursive => fontdb::Family::Cursive,
                usvg::FontFamily::Fantasy => fontdb::Family::Fantasy,
                usvg::FontFamily::Monospace => fontdb::Family::Monospace,
                usvg::FontFamily::Named(name) => fontdb::Family::Name(name),
            })
            .chain([fontdb::Family::Serif])
            .collect();
        let id = self.database.query(&query(&families, font))?;
        self.index(id).map(|index| usvg::FontKey(index as u64))
    }

    /// The face of the installed family `name` (in any case) nearest the
    /// weight, width, and style `font` asks for.
    fn find(&self, name: &str, font: &usvg::Font) -> Option<usize> {
        let (name, _) = self
            .database
            .faces()
            .flat_map(|face| &face.families)
            .find(|(family, _)| family.eq_ignore_ascii_case(name))?;
        let id = self
            .database
            .query(&query(&[fontdb::Family::Name(name)], font))?;
        self.index(id)
    }

    /// The first family name of face `index`.
    fn family(&self, index: usize) -> Option<&str> {
        let face = self.database.face(*self.ids.get(index)?)?;
        face.families.first().map(|(name, _)| name.as_str())
    }

    /// Whether face `index` has a glyph for `c`, using a lazily cached
    /// codepoint-range table instead of reopening the font file on every miss.
    fn has(&self, index: usize, c: char) -> bool {
        has_codepoint(self.coverage_of(index), c as u32)
    }

    /// Sorted inclusive Unicode codepoint ranges supported by face `index`.
    fn coverage_of(&self, index: usize) -> &[(u32, u32)] {
        let Some(cell) = self.coverage.get(index) else {
            return &[];
        };
        cell.get_or_init(|| {
            self.with_data(index, |data, face| {
                let Ok(font) = FontRef::from_index(data, face) else {
                    return Vec::new();
                };
                let mut codepoints: Vec<u32> = font.charmap().mappings().map(|(c, _)| c).collect();
                codepoints.sort_unstable();
                codepoints.dedup();
                let mut ranges: Vec<(u32, u32)> = Vec::new();
                for cp in codepoints {
                    match ranges.last_mut() {
                        Some((_, end)) if cp == *end + 1 => *end = cp,
                        _ => ranges.push((cp, cp)),
                    }
                }
                ranges
            })
            .unwrap_or_default()
        })
    }

    /// Calls `read` with the font file of face `index` and the face's index
    /// in it.
    fn with_data<T>(&self, index: usize, read: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
        self.database.with_face_data(*self.ids.get(index)?, read)
    }

    /// Face `index`'s data, shared when it is already in memory.
    fn load(&self, index: usize) -> Option<usvg::FontData> {
        let id = *self.ids.get(index)?;
        match self.database.face_source(id)? {
            (fontdb::Source::Binary(data) | fontdb::Source::SharedFile(_, data), index) => {
                Some(usvg::FontData { data, index })
            }
            _ => self
                .database
                .with_face_data(id, |data, index| usvg::FontData::new(data.to_vec(), index)),
        }
    }
}

fn query<'a>(families: &'a [fontdb::Family<'a>], font: &usvg::Font) -> fontdb::Query<'a> {
    fontdb::Query {
        families,
        weight: fontdb::Weight(font.weight()),
        stretch: font.stretch().into(),
        style: font.style().into(),
    }
}

fn has_codepoint(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges
        .binary_search_by(|&(start, end)| {
            if cp < start {
                std::cmp::Ordering::Greater
            } else if cp > end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Face `index` of the font file `data` as a font file of its own whose
/// character map leaves out every codepoint in `excluded`; every other table
/// is copied as it is.
fn without_coverage(data: &[u8], index: u32, excluded: &[(u32, u32)]) -> Option<Vec<u8>> {
    const CMAP: Tag = Tag::new(b"cmap");
    let font = FontRef::from_index(data, index).ok()?;
    let mut mappings: Vec<(u32, u32)> = font
        .charmap()
        .mappings()
        .filter(|&(c, _)| !has_codepoint(excluded, c))
        .map(|(c, glyph)| (c, glyph.to_u32()))
        .collect();
    mappings.sort_unstable_by_key(|&(c, _)| c);
    mappings.dedup_by_key(|&mut (c, _)| c);

    // One format 12 subtable: runs of characters whose glyphs run alongside
    // them, as (first character, last character, first glyph).
    let mut runs: Vec<[u32; 3]> = Vec::new();
    for (c, glyph) in mappings {
        match runs.last_mut() {
            Some([first, last, first_glyph])
                if c == *last + 1 && glyph == *first_glyph + (c - *first) =>
            {
                *last = c;
            }
            _ => runs.push([c, c, glyph]),
        }
    }
    let runs_length = u32::try_from(12 * runs.len()).ok()?;
    let mut cmap = Vec::with_capacity(28 + 12 * runs.len());
    // Version 0 with one subtable: Windows (3), full Unicode (10), right
    // after this header.
    for value in [0_u16, 1, 3, 10] {
        cmap.extend(value.to_be_bytes());
    }
    cmap.extend(12_u32.to_be_bytes());
    // Format 12, reserved, length, language, and the runs.
    cmap.extend(12_u16.to_be_bytes());
    cmap.extend(0_u16.to_be_bytes());
    for value in [16 + runs_length, 0, runs_length / 12] {
        cmap.extend(value.to_be_bytes());
    }
    cmap.extend(runs.iter().flatten().flat_map(|value| value.to_be_bytes()));

    let directory = font.table_directory();
    let tables: Vec<(Tag, u32, &[u8])> = directory
        .table_records()
        .iter()
        .map(|record| {
            if record.tag() == CMAP {
                return Some((CMAP, checksum(&cmap), cmap.as_slice()));
            }
            let start = usize::try_from(record.offset()).ok()?;
            let end = start.checked_add(usize::try_from(record.length()).ok()?)?;
            Some((record.tag(), record.checksum(), data.get(start..end)?))
        })
        .collect::<Option<_>>()?;

    // The table directory: version, count, the binary search fields the
    // format asks for, then where each table is.
    let count = u16::try_from(tables.len())
        .ok()
        .filter(|count| (1..4096).contains(count))?;
    let selector = 15 - count.leading_zeros() as u16;
    let range = 16 << selector;
    let mut file = Vec::with_capacity(data.len().min(64 << 20));
    file.extend(directory.sfnt_version().to_be_bytes());
    for value in [count, range, selector, count * 16 - range] {
        file.extend(value.to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    for (tag, sum, table) in &tables {
        file.extend(tag.to_be_bytes());
        file.extend(sum.to_be_bytes());
        file.extend(u32::try_from(offset).ok()?.to_be_bytes());
        file.extend(u32::try_from(table.len()).ok()?.to_be_bytes());
        offset += table.len().next_multiple_of(4);
    }
    for (_, _, table) in &tables {
        file.extend_from_slice(table);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    Some(file)
}

/// A table's checksum: its big-endian 32-bit words summed, the last one
/// padded with zeros.
fn checksum(table: &[u8]) -> u32 {
    table.chunks(4).fold(0, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// An image of `P` pixels as `image` stores them.
type Buffer<P> = ImageBuffer<P, Vec<<P as Pixel>::Subpixel>>;

/// [`render`] for an image already RGB or RGBA.
fn draw<P>(mut image: Buffer<P>, shapes: &[Shape], tree: &usvg::Tree) -> Result<Buffer<P>>
where
    P: Pixel,
    P::Subpixel: Channel,
{
    for shape in shapes {
        if let Shape::Redact { rect, mode, cell } = shape {
            redact(&mut image, rect, *mode, *cell);
        }
    }
    if shapes
        .iter()
        .any(|shape| matches!(shape, Shape::Magnifier { .. }))
    {
        let redacted = image.clone();
        for shape in shapes {
            if let Shape::Magnifier {
                source,
                target,
                radius,
                zoom,
                ..
            } = shape
            {
                magnify(&mut image, &redacted, *source, *target, *radius, *zoom);
            }
        }
    }
    draw_svg(&mut image, tree)?;
    Ok(image)
}

/// The channel value meaning full intensity: 255, 65,535, or 1.0.
pub(crate) fn full<S: Channel>() -> f32 {
    S::DEFAULT_MAX_VALUE.to_f32()
}

/// Puts paint over a pixel's `values`, in the image's own sample type:
/// `drawn` holds one value per color channel of the pixel (gray, or red,
/// green, and blue), as fractions of full intensity premultiplied by
/// `alpha`. With `has_alpha`, the last value is the pixel's alpha, which
/// grows as paint over a translucent pixel makes it.
pub(crate) fn over<S: Channel>(values: &mut [S], drawn: &[f32], alpha: f32, has_alpha: bool) {
    let full = full::<S>();
    let clear = 1.0 - alpha;
    if has_alpha {
        let last = values.len() - 1;
        let beneath = values[last].to_f32() / full * clear;
        let total = alpha + beneath;
        for (value, drawn) in values[..last].iter_mut().zip(drawn) {
            let mixed = drawn + value.to_f32() / full * beneath;
            *value = S::from_f32(mixed / total * full);
        }
        values[last] = S::from_f32(total * full);
    } else {
        for (value, drawn) in values.iter_mut().zip(drawn) {
            *value = S::from_f32(drawn * full + value.to_f32() * clear);
        }
    }
}

/// Replaces the pixels `rect` covers, widened to whole pixels and kept
/// inside the image. Cells of `cell` pixels start at the widened
/// rectangle's top-left corner and are cut short at its right and bottom
/// edges. Pixelating and blurring read nothing but the cells' means, per
/// channel and alpha included, so single pixels cannot be told apart.
fn redact<P>(image: &mut Buffer<P>, rect: &Rect, mode: RedactMode, cell: u32)
where
    P: Pixel,
    P::Subpixel: Channel,
{
    let (width, height) = image.dimensions();
    let span = |start: f64, length: f64, limit: u32| {
        let limit = f64::from(limit);
        let first = start.floor().clamp(0.0, limit);
        let end = (start + length).ceil().clamp(0.0, limit);
        (first as u32, end as u32)
    };
    let (left, right) = span(rect.x, rect.width, width);
    let (top, bottom) = span(rect.y, rect.height, height);
    if left >= right || top >= bottom {
        return;
    }
    let channels = usize::from(P::CHANNEL_COUNT);

    if mode == RedactMode::Solid {
        let mut black = *image.get_pixel(left, top);
        for (channel, value) in black.channels_mut().iter_mut().enumerate() {
            let alpha = P::HAS_ALPHA && channel == channels - 1;
            *value = if alpha {
                P::Subpixel::DEFAULT_MAX_VALUE
            } else {
                P::Subpixel::DEFAULT_MIN_VALUE
            };
        }
        for y in top..bottom {
            for x in left..right {
                image.put_pixel(x, y, black);
            }
        }
        return;
    }

    let columns = (right - left).div_ceil(cell) as usize;
    let rows = (bottom - top).div_ceil(cell) as usize;
    let cell_of = |x: u32, y: u32| {
        (((y - top) / cell) as usize * columns + ((x - left) / cell) as usize) * channels
    };
    let mut sums = vec![0.0_f64; columns * rows * channels];
    let mut counts = vec![0_u32; columns * rows];
    for y in top..bottom {
        for x in left..right {
            let at = cell_of(x, y);
            counts[at / channels] += 1;
            for (sum, value) in sums[at..at + channels]
                .iter_mut()
                .zip(image.get_pixel(x, y).channels())
            {
                *sum += f64::from(value.to_f32());
            }
        }
    }
    let means: Vec<f32> = sums
        .iter()
        .enumerate()
        .map(|(at, sum)| (sum / f64::from(counts[at / channels])) as f32)
        .collect();

    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    for y in top..bottom {
        for x in left..right {
            let pixel = image.get_pixel_mut(x, y);
            if mode == RedactMode::Pixelate {
                let at = cell_of(x, y);
                for (value, &mean) in pixel.channels_mut().iter_mut().zip(&means[at..]) {
                    *value = P::Subpixel::from_f32(mean);
                }
                continue;
            }
            // Cell centers sit every `cell` pixels from half a cell in, as
            // if every cell were whole; past the first and last centers the
            // edge cells' means hold.
            let between = |offset: u32, count: usize| {
                let at = (f64::from(offset) + 0.5) / f64::from(cell) - 0.5;
                let before = at.floor();
                let last = count as f64 - 1.0;
                (
                    before.clamp(0.0, last) as usize,
                    (before + 1.0).clamp(0.0, last) as usize,
                    (at - before) as f32,
                )
            };
            let (first_column, next_column, across) = between(x - left, columns);
            let (first_row, next_row, down) = between(y - top, rows);
            let mean = |column: usize, row: usize, channel: usize| {
                means[(row * columns + column) * channels + channel]
            };
            for (channel, value) in pixel.channels_mut().iter_mut().enumerate() {
                let upper = lerp(
                    mean(first_column, first_row, channel),
                    mean(next_column, first_row, channel),
                    across,
                );
                let lower = lerp(
                    mean(first_column, next_row, channel),
                    mean(next_column, next_row, channel),
                    across,
                );
                *value = P::Subpixel::from_f32(lerp(upper, lower, down));
            }
        }
    }
}

/// Fills the disc of `radius` around `target` with `redacted` enlarged
/// `zoom` times about `source`: pixel `p` shows `source + (p − target) /
/// zoom`, sampled bilinearly. The disc's edge is one pixel soft: a pixel
/// whose center lies `d` from `target` is covered `radius − d + ½`, between
/// none and all.
fn magnify<P>(
    image: &mut Buffer<P>,
    redacted: &Buffer<P>,
    source: Point,
    target: Point,
    radius: f64,
    zoom: f64,
) where
    P: Pixel,
    P::Subpixel: Channel,
{
    let (width, height) = image.dimensions();
    let reach = radius + 0.5;
    let span = |center: f64, limit: u32| {
        let limit = f64::from(limit);
        let first = (center - reach).floor().clamp(0.0, limit);
        let end = (center + reach).ceil().clamp(0.0, limit);
        first as u32..end as u32
    };
    for y in span(target.y, height) {
        for x in span(target.x, width) {
            let across = f64::from(x) + 0.5 - target.x;
            let down = f64::from(y) + 0.5 - target.y;
            let coverage = (radius - across.hypot(down) + 0.5).clamp(0.0, 1.0) as f32;
            if coverage == 0.0 {
                continue;
            }
            let pixel = image.get_pixel_mut(x, y);
            let mut seen = *pixel;
            sample(
                redacted,
                source.x + across / zoom - 0.5,
                source.y + down / zoom - 0.5,
                &mut seen,
            );
            for (value, shown) in pixel.channels_mut().iter_mut().zip(seen.channels()) {
                let (under, shown) = (value.to_f32(), shown.to_f32());
                *value = P::Subpixel::from_f32(under + (shown - under) * coverage);
            }
        }
    }
}

/// Renders `tree` over `image`, its size stretched to the image's, so one
/// unit is one pixel when the UI sizes the SVG as the image. The colors are
/// sRGB values drawn over the stored ones, whatever the image's profile.
///
/// The drawing renders alone, on a transparent pixmap, and then goes over
/// the image, as the webview shows the SVG over the image: a blend mode
/// inside the SVG mixes only with the SVG's own drawing.
///
/// Only the part of the image the drawing covers is rendered: the bounds
/// `usvg` gives the whole drawing, strokes, text outlines, and filters
/// included, widened a pixel each way for antialiasing, then cut to the
/// image. So a small arrow on a large photo renders a small pixmap.
fn draw_svg<P>(image: &mut Buffer<P>, tree: &usvg::Tree) -> Result<()>
where
    P: Pixel,
    P::Subpixel: Channel,
{
    let (width, height) = image.dimensions();
    let size = tree.size();
    let scale = Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    let Some(bounds) = tree
        .root()
        .abs_layer_bounding_box()
        .and_then(|bounds| bounds.transform(scale))
    else {
        return Ok(());
    };
    let clamp = |value: f32, limit: u32| value.clamp(0.0, limit as f32) as u32;
    let (left, top) = (
        clamp(bounds.left().floor() - 1.0, width),
        clamp(bounds.top().floor() - 1.0, height),
    );
    let (right, bottom) = (
        clamp(bounds.right().ceil() + 1.0, width),
        clamp(bounds.bottom().ceil() + 1.0, height),
    );
    if left >= right || top >= bottom {
        return Ok(());
    }
    let mut pixmap = Pixmap::new(right - left, bottom - top)
        .ok_or(Error::InvalidEdit("the annotation is too large to draw"))?;
    let transform = scale.post_translate(-(left as f32), -(top as f32));
    resvg::render(tree, transform, &mut pixmap.as_mut());

    // Composited in the image's own pixel type, so deep images keep every
    // bit beneath translucent and antialiased edges.
    let columns = (right - left) as usize;
    for (index, color) in pixmap.pixels().iter().enumerate() {
        if color.alpha() == 0 {
            continue;
        }
        // tiny-skia's colors are premultiplied by their alpha.
        let drawn =
            [color.red(), color.green(), color.blue()].map(|value| f32::from(value) / 255.0);
        let (x, y) = (
            left + (index % columns) as u32,
            top + (index / columns) as u32,
        );
        over(
            image.get_pixel_mut(x, y).channels_mut(),
            &drawn,
            f32::from(color.alpha()) / 255.0,
            P::HAS_ALPHA,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use image::{Luma, LumaA, Rgb, RgbImage, Rgba, Rgba32FImage, RgbaImage};
    use resvg::tiny_skia::ColorU8;

    use super::*;
    use crate::edit::Op;

    /// The contract's example, as the UI sends it.
    const EXAMPLE: &str = r##"{"kind":"annotate","shapes":[{"kind":"redact","rect":{"x":10,"y":10,"width":50,"height":20},"mode":"pixelate","cell":8},{"kind":"arrow","from":{"x":0,"y":0},"to":{"x":40,"y":30},"color":"#ff3b30","stroke":4}],"svg":"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"80\" viewBox=\"0 0 100 80\"><path d=\"M0 0L40 30\" stroke=\"#ff3b30\" stroke-width=\"4\" fill=\"none\"/></svg>"}"##;

    const WHITE: Rgb<u8> = Rgb([255, 255, 255]);

    /// An SVG document the size of a `width` × `height` image.
    fn svg(width: u32, height: u32, body: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
        )
    }

    fn white(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, WHITE))
    }

    /// Values from 40 to 199, so a test can move them by up to 40 either
    /// way without clamping.
    fn noise(width: u32, height: u32) -> RgbaImage {
        let mut seed = 0x2545_f491_u32;
        RgbaImage::from_fn(width, height, |_, _| {
            Rgba(std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                40 + (seed >> 24) as u8 % 160
            }))
        })
    }

    fn point(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn redact(x: f64, y: f64, width: f64, height: f64, mode: RedactMode, cell: u32) -> Shape {
        Shape::Redact {
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            mode,
            cell,
        }
    }

    fn magnifier(source: Point, target: Point, radius: f64, zoom: f64) -> Shape {
        Shape::Magnifier {
            source,
            target,
            radius,
            zoom,
            color: "#ffffff".into(),
            stroke: 2.0,
        }
    }

    #[test]
    fn the_contract_example_round_trips() {
        let op: Op = serde_json::from_str(EXAMPLE).unwrap();
        let Op::Annotate { shapes, svg } = &op else {
            panic!("not an annotation: {op:?}");
        };
        assert_eq!(
            shapes,
            &[
                redact(10.0, 10.0, 50.0, 20.0, RedactMode::Pixelate, 8),
                Shape::Arrow {
                    from: point(0.0, 0.0),
                    to: point(40.0, 30.0),
                    color: "#ff3b30".into(),
                    stroke: 4.0,
                },
            ]
        );
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert_eq!(op.output_size((100, 80)).unwrap(), (100, 80));

        let text = serde_json::to_string(&op).unwrap();
        assert_eq!(serde_json::from_str::<Op>(&text).unwrap(), op);
        let value = serde_json::to_value(&op).unwrap();
        assert_eq!(value["kind"], "annotate");
        assert_eq!(value["shapes"][0]["kind"], "redact");
        assert_eq!(value["shapes"][0]["mode"], "pixelate");
        assert_eq!(value["shapes"][1]["kind"], "arrow");
        assert_eq!(value["shapes"][1]["to"]["y"], 30.0);
    }

    #[test]
    fn every_kind_reads_as_the_ui_writes_it() {
        let json = r##"[
            {"kind":"line","from":{"x":1,"y":2},"to":{"x":3,"y":4.5},"color":"#000000","stroke":2},
            {"kind":"arrow","from":{"x":1,"y":2},"to":{"x":3,"y":4},"color":"#FF3B30","stroke":4},
            {"kind":"rect","rect":{"x":1,"y":2,"width":3,"height":4},"color":"#00ff00","stroke":2,"fill":false},
            {"kind":"ellipse","rect":{"x":1,"y":2,"width":3,"height":4},"color":"#00ff00","stroke":0,"fill":true},
            {"kind":"pen","points":[{"x":1,"y":2},{"x":3,"y":4}],"color":"#123456","stroke":3},
            {"kind":"highlighter","points":[{"x":1,"y":2}],"color":"#ffff00","stroke":16},
            {"kind":"text","at":{"x":5,"y":6},"text":"two\nlines","color":"#ffffff","size":24},
            {"kind":"badge","center":{"x":5,"y":6},"number":3,"color":"#0000ff","radius":12},
            {"kind":"redact","rect":{"x":0,"y":0,"width":1,"height":1},"mode":"solid","cell":2},
            {"kind":"redact","rect":{"x":0,"y":0,"width":1,"height":1},"mode":"blur","cell":1024},
            {"kind":"magnifier","source":{"x":1,"y":2},"target":{"x":3,"y":4},"radius":20,"zoom":2.5,"color":"#ffffff","stroke":2}
        ]"##;
        let shapes: Vec<Shape> = serde_json::from_str(json).unwrap();
        assert_eq!(shapes.len(), 11);
        assert!(matches!(
            &shapes[6],
            Shape::Text { text, size, .. } if text == "two\nlines" && *size == 24.0
        ));
        validate(&shapes, &svg(10, 10, "")).unwrap();
        let again = serde_json::to_string(&shapes).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Shape>>(&again).unwrap(), shapes);
    }

    #[test]
    fn solid_redaction_blacks_out_whole_pixels_and_nothing_else() {
        let image = RgbaImage::from_fn(10, 8, |x, y| Rgba([x as u8 * 20, y as u8 * 30, 7, 100]));
        // Widened to whole pixels: columns 2 to 5, rows 1 to 3.
        let shapes = [redact(2.5, 1.2, 3.0, 2.0, RedactMode::Solid, 2)];
        let redacted = render(
            DynamicImage::ImageRgba8(image.clone()),
            &shapes,
            &svg(10, 8, ""),
        )
        .unwrap()
        .into_rgba8();
        for (x, y, pixel) in redacted.enumerate_pixels() {
            let inside = (2..6).contains(&x) && (1..4).contains(&y);
            let expected = if inside {
                Rgba([0, 0, 0, 255])
            } else {
                *image.get_pixel(x, y)
            };
            assert_eq!(*pixel, expected, "({x}, {y})");
        }
        // Past the edges, only what is inside changes.
        let edge = [redact(-5.0, 6.5, 100.0, 100.0, RedactMode::Solid, 2)];
        let redacted = render(
            DynamicImage::ImageRgba8(image.clone()),
            &edge,
            &svg(10, 8, ""),
        )
        .unwrap()
        .into_rgba8();
        assert_eq!(redacted.get_pixel(9, 7), &Rgba([0, 0, 0, 255]));
        assert_eq!(redacted.get_pixel(0, 6), &Rgba([0, 0, 0, 255]));
        assert_eq!(redacted.get_pixel(0, 5), image.get_pixel(0, 5));
    }

    #[test]
    fn pixelate_and_blur_depend_only_on_the_cell_means() {
        // Columns 3 to 15 and rows 2 to 10: cells of 4 are cut to 1 pixel
        // at the right and bottom.
        let rect = (3.0, 2.0, 13.0, 9.0);
        let original = noise(20, 14);
        // Moves value between pixels of one cell, keeping each mean: in a
        // whole cell, and in the cut-short column at the right.
        let mut moved = original.clone();
        for channel in 0..4 {
            moved.get_pixel_mut(7, 2)[channel] += 30;
            moved.get_pixel_mut(10, 5)[channel] -= 30;
            moved.get_pixel_mut(15, 3)[channel] += 20;
            moved.get_pixel_mut(15, 4)[channel] -= 20;
        }
        // The control: the same move without the pixel that balances it.
        let mut unbalanced = original.clone();
        unbalanced.get_pixel_mut(7, 2)[0] += 30;

        for mode in [RedactMode::Pixelate, RedactMode::Blur] {
            let shapes = [redact(rect.0, rect.1, rect.2, rect.3, mode, 4)];
            let draw = |image: &RgbaImage| {
                render(
                    DynamicImage::ImageRgba8(image.clone()),
                    &shapes,
                    &svg(20, 14, ""),
                )
                .unwrap()
                .into_rgba8()
            };
            let redacted = draw(&original);
            assert_eq!(redacted, draw(&moved), "{mode:?}");
            assert_ne!(redacted, draw(&unbalanced), "{mode:?}");
            for (x, y, pixel) in redacted.enumerate_pixels() {
                if !((3..16).contains(&x) && (2..11).contains(&y)) {
                    assert_eq!(pixel, original.get_pixel(x, y), "{mode:?} ({x}, {y})");
                }
            }
            assert_ne!(redacted.get_pixel(5, 4), original.get_pixel(5, 4));
        }

        // Pixelating gives each pixel its cell's mean, alpha included.
        let shapes = [redact(3.0, 2.0, 13.0, 9.0, RedactMode::Pixelate, 4)];
        let pixelated = render(
            DynamicImage::ImageRgba8(original.clone()),
            &shapes,
            &svg(20, 14, ""),
        )
        .unwrap()
        .into_rgba8();
        for channel in 0..4 {
            let sum: f64 = (3..7)
                .flat_map(|x| (2..6).map(move |y| (x, y)))
                .map(|(x, y)| f64::from(original.get_pixel(x, y)[channel]))
                .sum();
            let mean = (sum / 16.0).round() as u8;
            for (x, y) in [(3, 2), (6, 5), (4, 3)] {
                assert_eq!(pixelated.get_pixel(x, y)[channel], mean);
            }
        }
    }

    #[test]
    fn blur_interpolates_between_cell_centers() {
        // Two cells of 4 with means 0 and 100: centers at 2 and 6.
        let image = RgbImage::from_fn(8, 4, |x, _| Rgb([if x < 4 { 0 } else { 100 }; 3]));
        let shapes = [redact(0.0, 0.0, 8.0, 4.0, RedactMode::Blur, 4)];
        let blurred = render(DynamicImage::ImageRgb8(image), &shapes, &svg(8, 4, ""))
            .unwrap()
            .into_rgb8();
        let row: Vec<u8> = (0..8).map(|x| blurred.get_pixel(x, 1)[0]).collect();
        assert_eq!(row, [0, 0, 13, 38, 63, 88, 100, 100]);
    }

    #[test]
    fn a_magnifier_shows_the_redacted_image() {
        let secret = Rgb([250, 10, 200]);
        let image = RgbImage::from_fn(40, 30, |x, y| {
            if (10..14).contains(&x) && (10..14).contains(&y) {
                secret
            } else {
                Rgb([90, 90, 90])
            }
        });
        let lens = magnifier(point(12.0, 12.0), point(30.0, 15.0), 8.0, 2.0);
        let hide = redact(9.0, 9.0, 6.0, 6.0, RedactMode::Solid, 2);
        let draw = |shapes: &[Shape]| {
            render(
                DynamicImage::ImageRgb8(image.clone()),
                shapes,
                &svg(40, 30, ""),
            )
            .unwrap()
            .into_rgb8()
        };
        // The control: without the redaction, the disc shows the secret.
        assert_eq!(draw(std::slice::from_ref(&lens)).get_pixel(30, 15), &secret);
        // Listed before the redaction, the disc still comes after it.
        let shown = draw(&[lens, hide]);
        assert_eq!(shown.get_pixel(30, 15), &Rgb([0, 0, 0]));
        assert!(
            shown.pixels().all(|pixel| pixel[0] <= 90),
            "the secret shows"
        );
    }

    #[test]
    fn a_magnifier_enlarges_around_its_source() {
        // Each pixel's red grows by 2 to the right.
        let ramp = RgbImage::from_fn(80, 40, |x, _| Rgb([x as u8 * 2, 0, 0]));
        let shapes = [magnifier(point(20.5, 20.5), point(60.5, 20.5), 10.0, 4.0)];
        let shown = render(DynamicImage::ImageRgb8(ramp), &shapes, &svg(80, 40, ""))
            .unwrap()
            .into_rgb8();
        let red = |x: u32| shown.get_pixel(x, 20)[0];
        // Eight pixels from the target show two pixels from the source.
        assert_eq!((red(52), red(60), red(68)), (36, 40, 44));
        // Half covered at the rim: halfway between 140 and the 45 seen.
        assert_eq!(red(70), 93);
        // Outside, untouched.
        assert_eq!((red(72), red(48)), (144, 96));
    }

    #[test]
    fn the_svg_draws_one_unit_to_a_pixel() {
        let red = r##"<rect x="5" y="2" width="4" height="3" fill="#ff0000"/>"##;
        let half = r##"<rect x="10" y="4" width="8" height="6" fill="#ff0000"/>"##;
        for document in [
            svg(20, 10, red),
            // Another size is stretched to the image's.
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20" viewBox="0 0 40 20">{half}</svg>"#
            ),
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 40 20">{half}</svg>"#
            ),
        ] {
            let drawn = render(white(20, 10), &[], &document).unwrap().into_rgb8();
            for (x, y, pixel) in drawn.enumerate_pixels() {
                let inside = (5..9).contains(&x) && (2..5).contains(&y);
                let expected = if inside { Rgb([255, 0, 0]) } else { WHITE };
                assert_eq!(*pixel, expected, "({x}, {y}) of {document}");
            }
        }
    }

    #[test]
    fn drawing_only_the_covered_part_matches_drawing_everything() {
        // A miter past the path's corner, text, a ring, and a line off the
        // image: each reaches past the points that define it.
        let document = svg(
            120,
            80,
            r##"<path d="M20 20 L60 25 L22 40" stroke="#0050ff" stroke-width="9" stroke-miterlimit="10" fill="none"/>
            <text x="70" y="60" font-family="Inter" font-size="30" fill="#e00000">Wy</text>
            <circle cx="10" cy="70" r="6" fill="none" stroke="#000000" stroke-width="5" stroke-opacity="0.6"/>
            <line x1="100" y1="5" x2="140" y2="-10" stroke="#00a000" stroke-width="6"/>"##,
        );
        let base = DynamicImage::ImageRgba8(noise(120, 80)).into_rgb8();
        let drawn = render(DynamicImage::ImageRgb8(base.clone()), &[], &document)
            .unwrap()
            .into_rgb8();
        assert_ne!(drawn, base);

        // The reference renders onto the whole image at once.
        let tree = parse(&document, Some(&FONTS)).unwrap();
        let mut pixmap = Pixmap::new(120, 80).unwrap();
        for (color, pixel) in pixmap.pixels_mut().iter_mut().zip(base.pixels()) {
            *color = ColorU8::from_rgba(pixel[0], pixel[1], pixel[2], 255).premultiply();
        }
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        for (index, (color, pixel)) in pixmap.pixels().iter().zip(drawn.pixels()).enumerate() {
            let expected = [color.red(), color.green(), color.blue()];
            let worst = expected
                .iter()
                .zip(pixel.0)
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap();
            assert!(
                worst <= 1,
                "pixel {index}: {expected:?} drawn as {:?}",
                pixel.0
            );
        }
    }

    /// Pixels that are not white, as (left, top, right, bottom).
    fn ink(image: &RgbImage) -> Option<(u32, u32, u32, u32)> {
        image
            .enumerate_pixels()
            .filter(|(_, _, pixel)| **pixel != WHITE)
            .fold(None, |bounds, (x, y, _)| {
                let (left, top, right, bottom) = bounds.unwrap_or((x, y, x, y));
                Some((left.min(x), top.min(y), right.max(x), bottom.max(y)))
            })
    }

    #[test]
    fn text_is_set_in_inter() {
        // Inter is the first face of the system set too, so a key means
        // the same face either way.
        let first = FONTS.system.load(0).unwrap();
        assert_eq!(first.as_bytes().as_ptr(), INTER.as_ptr());

        let text =
            r##"<text x="10" y="45" font-family="Inter" font-size="40" fill="#000000">Hg</text>"##;
        let drawn = render(white(200, 60), &[], &svg(200, 60, text))
            .unwrap()
            .into_rgb8();
        let (left, top, right, bottom) = ink(&drawn).expect("no text was drawn");
        // Inter's capitals rise 0.73 em, its descenders drop 0.24 em, and
        // two letters at 40 px are under 60 px wide.
        assert!(
            (9..=14).contains(&left)
                && (14..=20).contains(&top)
                && (40..70).contains(&right)
                && (50..=56).contains(&bottom),
            "ink at {left}, {top} to {right}, {bottom}"
        );
    }

    #[test]
    fn text_inter_lacks_falls_back_without_failing() {
        let text = r##"<text x="10" y="45" font-family="Inter" font-size="30" fill="#000000">Hi 你好</text>"##;
        let drawn = render(white(200, 60), &[], &svg(200, 60, text))
            .unwrap()
            .into_rgb8();
        assert!(ink(&drawn).is_some());
    }

    /// Each glyph of the text in `tree`, with the character it draws and
    /// the key of its face.
    fn glyph_faces(group: &usvg::Group) -> Vec<(String, usvg::FontKey)> {
        group
            .children()
            .iter()
            .flat_map(|node| match node {
                usvg::Node::Group(group) => glyph_faces(group),
                usvg::Node::Text(text) => text
                    .layouted()
                    .iter()
                    .flat_map(|span| &span.positioned_glyphs)
                    .map(|glyph| (glyph.text.clone(), glyph.font))
                    .collect(),
                usvg::Node::Path(_) | usvg::Node::Image(_) => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn text_inter_lacks_comes_from_the_texts_own_families() {
        // As the UI writes text (app/src/features/edit/annotate.ts).
        const FAMILY: &str = "Inter, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";
        let line = |text: &str| {
            svg(
                260,
                60,
                &format!(
                    r##"<text x="10" y="45" xml:space="preserve" font-family="{FAMILY}" font-weight="600" font-size="30" fill="#000000">{text}</text>"##
                ),
            )
        };
        let alone = render(white(260, 60), &[], &line("Hello"))
            .unwrap()
            .into_rgb8();
        let mixed = render(white(260, 60), &[], &line("Hello 你好"))
            .unwrap()
            .into_rgb8();
        // Up to the space after it, "Hello" draws the same either way.
        let (_, _, right, _) = ink(&alone).expect("no text was drawn");
        for (x, y, pixel) in alone.enumerate_pixels().filter(|&(x, ..)| x <= right + 2) {
            let worst = pixel
                .0
                .iter()
                .zip(mixed.get_pixel(x, y).0)
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap();
            assert!(worst <= 1, "({x}, {y}) is off by {worst}");
        }

        let tree = parse(&line("Hello 你好"), Some(&FONTS)).unwrap();
        let faces = glyph_faces(tree.root());
        assert_eq!(faces.len(), 8, "{faces:?}");
        for (text, key) in &faces[..6] {
            assert_eq!(*key, INTER_KEY, "{text:?}");
        }

        // The Chinese comes from the first family listed that is installed
        // and has it.
        let system = &*FONTS.system;
        let named = |index: usize, name: &str| {
            let face = system.database.face(system.ids[index]).unwrap();
            face.families
                .iter()
                .any(|(family, _)| family.eq_ignore_ascii_case(name))
        };
        let listed = [
            "PingFang SC",
            "Hiragino Sans GB",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
        ];
        let Some(installed) = listed.into_iter().find(|name| {
            (0..system.ids.len()).any(|index| {
                named(index, name) && system.has(index, '你') && system.has(index, '好')
            })
        }) else {
            eprintln!("note: none of {listed:?} is installed; not checking which face draws 你好");
            return;
        };
        assert!(ink(&mixed).is_some_and(|(_, _, end, _)| end > right + 20));
        for (text, key) in &faces[6..] {
            let index = (key.0 & INDEX_MASK) as usize;
            assert!(named(index, installed), "{text:?} is not from {installed}");
            // As usvg gets it, the face lacks Inter's characters but keeps
            // its own glyphs for the rest.
            let data = FONTS.load(*key).unwrap();
            let trimmed = FontRef::from_index(data.as_bytes(), data.index).unwrap();
            let original = system
                .with_data(index, |data, face| {
                    FontRef::from_index(data, face).unwrap().charmap().map('你')
                })
                .unwrap();
            assert_eq!(trimmed.charmap().map('你'), original);
            assert_eq!(trimmed.charmap().map('H'), None);
        }
    }

    #[test]
    fn a_trimmed_face_keeps_every_table_but_its_character_map() {
        // Inter without Inter's characters maps none, and keeps every other
        // table byte for byte.
        let inter_coverage = FONTS.system.coverage_of(INTER_KEY.0 as usize);
        let trimmed = without_coverage(INTER, 0, inter_coverage).unwrap();
        let (before, after) = (
            FontRef::new(INTER).unwrap(),
            FontRef::new(&trimmed).unwrap(),
        );
        assert!(before.charmap().mappings().count() > 1000);
        assert_eq!(after.charmap().mappings().count(), 0);
        let tags = |font: &FontRef| -> Vec<Tag> {
            let records = font.table_directory().table_records();
            records.iter().map(|record| record.tag()).collect()
        };
        assert_eq!(tags(&before), tags(&after));
        for tag in tags(&before) {
            if tag != Tag::new(b"cmap") {
                let table = |font: &FontRef| font.table_data(tag).unwrap().as_bytes().to_vec();
                assert_eq!(table(&before), table(&after), "{tag:?}");
            }
        }
    }

    #[test]
    fn pixel_types_stay_but_gray_becomes_rgb() {
        let red = svg(4, 2, r##"<rect width="2" height="2" fill="#ff0000"/>"##);
        let draw = |image: DynamicImage| render(image, &[], &red).unwrap();

        let DynamicImage::ImageRgb16(deep) = draw(DynamicImage::ImageRgb16(
            ImageBuffer::from_pixel(4, 2, Rgb([1234, 40_000, 65_535])),
        )) else {
            panic!("16-bit RGB changed type");
        };
        assert_eq!(deep.get_pixel(0, 0), &Rgb([65_535, 0, 0]));
        assert_eq!(deep.get_pixel(3, 1), &Rgb([1234, 40_000, 65_535]));

        let DynamicImage::ImageRgb8(gray) = draw(DynamicImage::ImageLuma8(
            ImageBuffer::from_pixel(4, 2, Luma([77])),
        )) else {
            panic!("8-bit gray did not become 8-bit RGB");
        };
        assert_eq!(gray.get_pixel(0, 1), &Rgb([255, 0, 0]));
        assert_eq!(gray.get_pixel(2, 1), &Rgb([77, 77, 77]));

        let DynamicImage::ImageRgba16(gray) = draw(DynamicImage::ImageLumaA16(
            ImageBuffer::from_pixel(4, 2, LumaA([1001, 65_535])),
        )) else {
            panic!("16-bit gray did not become 16-bit RGBA");
        };
        assert_eq!(gray.get_pixel(1, 1), &Rgba([65_535, 0, 0, 65_535]));
        assert_eq!(gray.get_pixel(3, 0), &Rgba([1001, 1001, 1001, 65_535]));
        assert!(matches!(
            draw(DynamicImage::ImageLuma16(ImageBuffer::new(4, 2))),
            DynamicImage::ImageRgb16(_)
        ));
        assert!(matches!(
            draw(DynamicImage::ImageLumaA8(ImageBuffer::new(4, 2))),
            DynamicImage::ImageRgba8(_)
        ));

        let DynamicImage::ImageRgba32F(float) = draw(DynamicImage::ImageRgba32F(
            Rgba32FImage::from_pixel(4, 2, Rgba([2.5, 0.25, 0.5, 1.0])),
        )) else {
            panic!("floating point changed type");
        };
        assert_eq!(float.get_pixel(0, 0), &Rgba([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(float.get_pixel(2, 0), &Rgba([2.5, 0.25, 0.5, 1.0]));
    }

    #[test]
    fn translucent_drawing_goes_over_transparent_pixels() {
        let half = svg(
            2,
            1,
            r##"<rect width="1" height="1" fill="#ff0000" fill-opacity="0.5"/>"##,
        );
        let clear = DynamicImage::ImageRgba8(RgbaImage::new(2, 1));
        let drawn = render(clear, &[], &half).unwrap().into_rgba8();
        let Rgba([red, green, blue, alpha]) = *drawn.get_pixel(0, 0);
        assert_eq!((red, green, blue), (255, 0, 0));
        assert!((127..=128).contains(&alpha), "{alpha}");
        assert_eq!(drawn.get_pixel(1, 0), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn validation_refuses_what_cannot_be_drawn() {
        let empty = svg(10, 10, "");
        let line = |from: Point, color: &str, stroke: f64| Shape::Line {
            from,
            to: point(1.0, 1.0),
            color: color.into(),
            stroke,
        };
        let fine = line(point(0.0, 0.0), "#00aaFF", 0.0);
        let lens = |radius, zoom| magnifier(point(1.0, 1.0), point(5.0, 5.0), radius, zoom);
        let pen = |count| Shape::Pen {
            points: vec![point(1.0, 1.0); count],
            color: "#000000".into(),
            stroke: 2.0,
        };
        let text = |text: String| Shape::Text {
            at: point(0.0, 0.0),
            text,
            color: "#000000".into(),
            size: 12.0,
            font: None,
            italic: false,
        };
        let badge = |number| Shape::Badge {
            center: point(0.0, 0.0),
            number,
            color: "#000000".into(),
            radius: 10.0,
        };
        // What passes, at every limit.
        validate(
            &[
                fine.clone(),
                redact(0.0, 0.0, 0.5, 1.0, RedactMode::Blur, 2),
                redact(0.0, 0.0, 1.0, 1.0, RedactMode::Blur, 1024),
                lens(0.5, 1.0),
                lens(5.0, 16.0),
                pen(MAX_POINTS - 1),
                pen(1),
                text("x".repeat(MAX_TEXT)),
                badge(1),
            ],
            &empty,
        )
        .unwrap();

        let not_svg = [
            "",
            "not svg",
            "<svg",
            "<html/>",
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="10"/>"#,
        ];
        let mut refused: Vec<(Vec<Shape>, String)> = [
            line(point(f64::NAN, 0.0), "#000000", 1.0),
            line(point(0.0, f64::INFINITY), "#000000", 1.0),
            line(point(0.0, 0.0), "#000000", -1.0),
            line(point(0.0, 0.0), "#000000", f64::NAN),
            line(point(0.0, 0.0), "red", 1.0),
            line(point(0.0, 0.0), "#00000g", 1.0),
            line(point(0.0, 0.0), "#0000000", 1.0),
            redact(0.0, 0.0, 4.0, 4.0, RedactMode::Pixelate, 1),
            redact(0.0, 0.0, 4.0, 4.0, RedactMode::Pixelate, 1025),
            redact(0.0, 0.0, 0.0, 4.0, RedactMode::Solid, 2),
            redact(0.0, 0.0, 4.0, f64::NAN, RedactMode::Solid, 2),
            lens(5.0, 0.0),
            lens(5.0, 0.5),
            lens(5.0, 17.0),
            lens(5.0, f64::NAN),
            lens(0.0, 2.0),
            badge(0),
            text("x".repeat(MAX_TEXT + 1)),
        ]
        .into_iter()
        .map(|shape| (vec![shape], empty.clone()))
        .chain(not_svg.map(|svg| (vec![], svg.to_owned())))
        .collect();
        refused.push((
            vec![pen(MAX_POINTS / 2 + 1), pen(MAX_POINTS / 2)],
            empty.clone(),
        ));
        refused.push((vec![fine.clone(); MAX_SHAPES + 1], empty.clone()));
        refused.push((vec![], format!("{empty}{}", " ".repeat(MAX_SVG))));

        for (shapes, svg) in refused {
            let what = format!("{:?} / {:.40}", shapes.first(), svg);
            let error = validate(&shapes, &svg).unwrap_err();
            assert!(matches!(error, Error::InvalidEdit(_)), "{what}: {error:?}");
            assert!(render(white(10, 10), &shapes, &svg).is_err(), "{what}");
            let op = Op::Annotate { shapes, svg };
            assert!(op.output_size((10, 10)).is_err(), "{what}");
        }
    }

    #[test]
    fn the_svg_cannot_load_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("red.png");
        RgbImage::from_pixel(4, 4, Rgb([255, 0, 0]))
            .save(&path)
            .unwrap();
        let plain = path.to_str().unwrap().to_owned();
        let url = format!(
            "file:///{}",
            plain.replace('\\', "/").trim_start_matches('/')
        );
        let image = |href: &str| {
            svg(
                4,
                4,
                &format!(r#"<image href="{href}" width="4" height="4"/>"#),
            )
        };

        // The control: usvg's own defaults read the file.
        let tree = usvg::Tree::from_str(
            &image(&plain),
            &usvg::Options::default(),
            &usvg::Resolvers::default(),
        )
        .unwrap();
        assert!(matches!(
            tree.root().children(),
            [usvg::Node::Group(group)] if matches!(group.children(), [usvg::Node::Image(_)])
        ));

        for href in [plain.as_str(), url.as_str()] {
            let document = image(href);
            assert!(parse(&document, None).unwrap().root().children().is_empty());
            let drawn = render(white(4, 4), &[], &document).unwrap();
            assert_eq!(drawn, white(4, 4), "{href}");
        }
    }

    #[test]
    fn skew_missing_italics_decodes_entities_handles_negative_coords_and_self_closing() {
        // Negative coordinates must negate cleanly (no `--10`) and `y=` must not match `font-family=`.
        let neg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text font-family="&#39;Inter&#39;, sans-serif" x="-10" y="-20" font-style="italic">Hi</text></svg>"#;
        let rewritten = skew_missing_italics(neg);
        assert!(
            rewritten.contains(r#"transform="translate(-10 -20) skewX(-11) translate(10 20)""#),
            "{rewritten}"
        );
        assert!(parse_with_fonts(&rewritten).is_ok());

        // Self-closing `<text .../>` stays valid XML.
        let self_closing = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text font-family="Inter" x="5" y="10" font-style="italic"/></svg>"#;
        let rewritten_sc = skew_missing_italics(self_closing);
        assert!(rewritten_sc.ends_with("/></svg>"), "{rewritten_sc}");
        assert!(parse_with_fonts(&rewritten_sc).is_ok());

        // Entity-encoded real italic font (if installed on the host) is NOT double-skewed.
        if let Some(real_italic) = font_families().into_iter().find(|f| family_has_italic(f)) {
            let escaped = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text font-family="&#39;{real_italic}&#39;, Inter" x="10" y="20" font-style="italic">Hi</text></svg>"#
            );
            let out = skew_missing_italics(&escaped);
            assert!(
                !out.contains("skewX(-11)"),
                "double-skewed {real_italic}: {out}"
            );
        }
    }
}
