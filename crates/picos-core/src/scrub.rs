//! Remove Metadata (DESIGN.md §6.10): what a JPEG, PNG, or WebP file holds
//! besides its pixels, and a copy of the file without it. The compressed
//! image data is copied as it is, never decoded and encoded again, so the
//! copy shows exactly the pixels the file did.
//!
//! A copy keeps what showing the image needs: for JPEG the frame, tables,
//! and scans with the JFIF (APP0) and Adobe (APP14) segments, which say how
//! to read the colors; for PNG the critical chunks with transparency,
//! color, gamma, pixel density, background, and animation; for WebP the
//! image, alpha, and animation chunks and the VP8X header. The ICC profile
//! and the EXIF orientation stay when the user keeps them. Everything else
//! goes, including what follows the image: for a JPEG, the further images
//! its MPF segment lists (previews, depth maps, HDR gain maps), which can
//! carry EXIF of their own.

use std::ops::Range;
use std::path::Path;

use image::ImageError;
use image::error::{DecodingError, ImageFormatHint};
use img_parts::jpeg::{Jpeg, JpegSegment, markers};
use img_parts::png::Png;
use img_parts::riff::RiffContent;
use img_parts::webp::{
    CHUNK_ALPH, CHUNK_ANIM, CHUNK_ANMF, CHUNK_EXIF, CHUNK_ICCP, CHUNK_VP8, CHUNK_VP8L, CHUNK_VP8X,
    CHUNK_XMP, WebP,
};
use img_parts::{Bytes, ImageEXIF, ImageICC};
use serde::{Deserialize, Serialize};

use crate::export::{ORIENTATION_TAG, exif_orientation, orientation_exif, read_u16, read_u32};
use crate::metadata::{self, ExifSummary};
use crate::{Error, ImageFormat, Result, icc};

/// What a copy keeps besides the image. Both are on unless the user turns
/// them off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrubOptions {
    /// The embedded ICC profile, which says what the pixel values mean.
    pub keep_color_profile: bool,
    /// The EXIF orientation, as EXIF data holding nothing else.
    pub keep_orientation: bool,
}

impl Default for ScrubOptions {
    fn default() -> Self {
        Self {
            keep_color_profile: true,
            keep_orientation: true,
        }
    }
}

/// What a file holds besides its pixels, as the Remove Metadata sheet lists
/// it. Serializes to `ScrubReport` in `app/src/lib/ipc/api.ts`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrubReport {
    /// Whether picos can write a copy without the metadata: JPEG, PNG, and
    /// WebP. For other formats the rest of the report is empty.
    pub supported: bool,
    /// The EXIF data, with the fields worth naming. `None` when the file
    /// has none, or none but an orientation that `orientation` reports.
    pub exif: Option<ExifSummary>,
    pub xmp: bool,
    /// IPTC data: a JPEG's Photoshop resource block holding it, or a PNG
    /// raw profile.
    pub iptc: bool,
    /// JPEG comments and PNG text chunks.
    pub comments: Vec<Comment>,
    /// Further images or other data stored after the image ends.
    pub trailer: bool,
    /// Other blocks a copy leaves out: application segments and chunks that
    /// picos does not name.
    pub other: u32,
    pub color_profile: Option<ColorProfile>,
    /// The EXIF orientation when it turns or mirrors the image (2 to 8).
    pub orientation: Option<u16>,
}

impl ScrubReport {
    /// Whether a copy made with `options` leaves out anything the file holds.
    pub fn removes_anything(&self, options: ScrubOptions) -> bool {
        self.exif.is_some()
            || self.xmp
            || self.iptc
            || !self.comments.is_empty()
            || self.trailer
            || self.other > 0
            || (self.color_profile.is_some() && !options.keep_color_profile)
            || (self.orientation.is_some() && !options.keep_orientation)
    }
}

/// A JPEG comment or a PNG text chunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    /// The keyword of a PNG text chunk, such as `Description` or `Author`.
    pub keyword: Option<String>,
    /// The text, cut to `COMMENT_CHARS` characters; `None` when it is empty
    /// or compressed.
    pub text: Option<String>,
}

/// An embedded ICC profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorProfile {
    /// What the profile calls itself, e.g. "Display P3"; `None` when it
    /// cannot be read.
    pub description: Option<String>,
}

/// Reads what the image file at `path` holds besides its pixels.
/// Formats picos cannot scrub return `ScrubReport::default()` from the header
/// alone without reading the entire file into memory.
pub fn inspect_file(path: &Path) -> Result<ScrubReport> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut head = [0u8; 512];
    let n = file.read(&mut head)?;
    let format = ImageFormat::detect_named(&head[..n], path);
    if !matches!(
        format,
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Webp)
    ) {
        return Ok(ScrubReport::default());
    }
    let mut data = Vec::with_capacity(n);
    data.extend_from_slice(&head[..n]);
    file.read_to_end(&mut data)?;
    inspect(data)
}

/// What the image file `data` holds besides its pixels. Formats picos
/// cannot remove metadata from report only that.
pub fn inspect(data: Vec<u8>) -> Result<ScrubReport> {
    match take_apart(data, ScrubOptions::default()) {
        Ok(taken) => Ok(taken.report),
        Err(Error::ScrubUnsupported(_)) => Ok(ScrubReport::default()),
        Err(error) => Err(error),
    }
}

/// The image file `data` without its metadata, keeping what `options` say.
/// Fails with `Error::ScrubUnsupported` for formats other than JPEG, PNG,
/// and WebP, which picos would have to encode again.
pub fn scrub(data: Vec<u8>, options: ScrubOptions) -> Result<Vec<u8>> {
    let bytes = match take_apart(data, options)?.copy {
        Container::Jpeg(jpeg) => jpeg.encoder().bytes(),
        Container::Png(png) => png.encoder().bytes(),
        Container::Webp(webp) => webp.encoder().bytes(),
    };
    Ok(bytes.into())
}

/// The most characters of a comment the report carries.
const COMMENT_CHARS: usize = 200;

/// How EXIF, standard XMP, and extended XMP are marked in JPEG APP1 segments.
const JPEG_EXIF_PREFIX: &[u8] = b"Exif\0\0";
const JPEG_XMP_PREFIX: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const JPEG_XMP_EXTENSION_PREFIX: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
/// The keyword of a PNG text chunk holding XMP.
const PNG_XMP_KEYWORD: &str = "XML:com.adobe.xmp";
/// ImageMagick's PNG text chunks holding a whole profile, in hexadecimal.
const PNG_RAW_PROFILE: &str = "Raw profile type ";
/// The Photoshop resource holding IPTC data.
const IPTC_RESOURCE: u16 = 0x0404;

/// A file taken apart: what it holds, and the container with only what a
/// copy keeps.
struct TakenApart {
    report: ScrubReport,
    copy: Container,
}

enum Container {
    Jpeg(Jpeg),
    Png(Png),
    Webp(WebP),
}

fn take_apart(data: Vec<u8>, options: ScrubOptions) -> Result<TakenApart> {
    let format = ImageFormat::detect(&data).ok_or(Error::UnsupportedFormat)?;
    let data = Bytes::from(data);
    match format {
        ImageFormat::Jpeg => jpeg(data, options),
        ImageFormat::Png => png(data, options),
        ImageFormat::Webp => webp(data, options),
        ImageFormat::Gif
        | ImageFormat::Bmp
        | ImageFormat::Ico
        | ImageFormat::Tiff
        | ImageFormat::Avif
        | ImageFormat::Jxl
        | ImageFormat::Heif
        | ImageFormat::Raw(_)
        | ImageFormat::Video(_) => Err(Error::ScrubUnsupported(format)),
    }
}

/// What a piece of a file is: for the report, and for whether a copy keeps it.
enum Part {
    /// Needed to show the image.
    Image,
    Exif,
    Xmp,
    Iptc,
    Comment(Comment),
    ColorProfile,
    /// Further images after this one, or the index of them.
    Trailer,
    Other,
}

/// What the pieces of a file turned out to be.
#[derive(Default)]
struct Found {
    /// EXIF blocks, counting the one the container reads.
    exif_blocks: u32,
    xmp: bool,
    iptc: bool,
    comments: Vec<Comment>,
    color_profile: bool,
    trailer: bool,
    other: u32,
}

impl Found {
    /// Notes `part`, and says whether a copy made with `options` keeps it
    /// as it is. EXIF never is: `kept_exif` says what goes back in.
    fn keep(&mut self, part: Part, options: ScrubOptions) -> bool {
        match part {
            Part::Image => return true,
            Part::ColorProfile => {
                self.color_profile = true;
                return options.keep_color_profile;
            }
            Part::Exif => self.exif_blocks += 1,
            Part::Xmp => self.xmp = true,
            Part::Iptc => self.iptc = true,
            Part::Comment(comment) => self.comments.push(comment),
            Part::Trailer => self.trailer = true,
            Part::Other => self.other += 1,
        }
        false
    }

    /// The report on a file whose container reads `exif` and `icc`.
    fn report(self, exif: Option<&[u8]>, icc: Option<&[u8]>) -> ScrubReport {
        let orientation = exif.and_then(turning_orientation);
        let alone = orientation.is_some() && exif.is_some_and(orientation_only);
        // A second EXIF segment, or a PNG's EXIF raw profile.
        let more = self.exif_blocks > u32::from(exif.is_some());
        let exif = match exif {
            Some(exif) if !alone => Some(exif_summary(exif)),
            _ if more => Some(ExifSummary::default()),
            _ => None,
        };
        ScrubReport {
            supported: true,
            exif,
            xmp: self.xmp,
            iptc: self.iptc,
            comments: self.comments,
            trailer: self.trailer,
            other: self.other,
            color_profile: self.color_profile.then(|| ColorProfile {
                description: icc.and_then(icc::profile_description),
            }),
            orientation,
        }
    }
}

fn jpeg(data: Bytes, options: ScrubOptions) -> Result<TakenApart> {
    let mut jpeg =
        Jpeg::from_bytes(data.clone()).map_err(|error| damaged(ImageFormat::Jpeg, error))?;
    let exif = jpeg.exif();
    let icc = jpeg.icc_profile();
    let mut found = Found::default();
    // The parsed segments end with the first scan, whose entropy is the
    // rest of the file: further scans, the end of the image, and anything
    // after it.
    let scan = match jpeg.segments().last() {
        Some(last) if last.has_entropy() => jpeg.segments_mut().pop(),
        _ => None,
    };
    jpeg.segments_mut()
        .retain(|segment| found.keep(jpeg_part(segment.marker(), segment.contents()), options));
    if let Some(scan) = scan {
        let rest = data.slice(data.len() - (scan.len_with_entropy() - scan.len())..);
        let scans = jpeg_scans(&rest, |marker, contents| {
            found.keep(jpeg_part(marker, contents), options)
        })?;
        found.trailer |= scans.trailer;
        let entropy = match scans.kept.as_slice() {
            [range] => rest.slice(range.clone()),
            ranges => ranges
                .iter()
                .flat_map(|range| &rest[range.clone()])
                .copied()
                .collect(),
        };
        jpeg.segments_mut().push(JpegSegment::new_with_entropy(
            markers::SOS,
            scan.contents().clone(),
            entropy,
        ));
    }
    if let Some(kept) = kept_exif(exif.as_ref(), options) {
        jpeg.set_exif(Some(kept));
    }
    Ok(TakenApart {
        report: found.report(exif.as_deref(), icc.as_deref()),
        copy: Container::Jpeg(jpeg),
    })
}

/// What a JPEG segment with `marker` and `contents` is.
fn jpeg_part(marker: u8, contents: &[u8]) -> Part {
    match marker {
        markers::APP0 if contents.starts_with(b"JFIF\0") => Part::Image,
        markers::APP1 if contents.starts_with(JPEG_EXIF_PREFIX) => Part::Exif,
        markers::APP1
            if contents.starts_with(JPEG_XMP_PREFIX)
                || contents.starts_with(JPEG_XMP_EXTENSION_PREFIX) =>
        {
            Part::Xmp
        }
        markers::APP2 if contents.starts_with(b"ICC_PROFILE\0") => Part::ColorProfile,
        // The index of the images after this one, which go with them.
        markers::APP2 if contents.starts_with(b"MPF\0") => Part::Trailer,
        markers::APP13 if holds_iptc(contents) => Part::Iptc,
        markers::APP14 if contents.starts_with(b"Adobe") => Part::Image,
        markers::APP0..=markers::APP15 => Part::Other,
        markers::COM => Part::Comment(Comment {
            keyword: None,
            text: clip(&String::from_utf8_lossy(contents)),
        }),
        _ => Part::Image,
    }
}

/// Whether the Photoshop resource block in an APP13 segment holds IPTC
/// data. Each resource is `8BIM`, a two-byte ID, a name padded to an even
/// length, a four-byte size, and data padded to an even length.
fn holds_iptc(contents: &[u8]) -> bool {
    let Some(mut rest) = contents.strip_prefix(b"Photoshop 3.0\0") else {
        return false;
    };
    while let Some(resource) = rest.strip_prefix(b"8BIM") {
        let (Some(id), Some(&name)) = (read_u16(resource, 0, true), resource.get(2)) else {
            return false;
        };
        if id == IPTC_RESOURCE {
            return true;
        }
        let size_at = 2 + (usize::from(name) + 2) / 2 * 2;
        let Some(size) =
            read_u32(resource, size_at, true).and_then(|size| usize::try_from(size).ok())
        else {
            return false;
        };
        let next = (size_at + 4).saturating_add(size.saturating_add(size % 2));
        let Some(after) = resource.get(next..) else {
            return false;
        };
        rest = after;
    }
    false
}

/// The parts of a JPEG's scans to keep, and whether anything follows them.
struct Scans {
    kept: Vec<Range<usize>>,
    trailer: bool,
}

/// Walks `data`, the rest of a JPEG after its first scan header, to the end
/// of the image, asking `keep` about each segment between scans (further
/// scan headers, tables, comments, application data). Fails closed on
/// malformed or truncated segments so trailing metadata/MPF cannot slip past.
fn jpeg_scans(data: &[u8], mut keep: impl FnMut(u8, &[u8]) -> bool) -> Result<Scans> {
    let mut kept = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = data[at..].iter().position(|&byte| byte == markers::P) {
        let start = at + found;
        // Markers may be padded with any number of 0xFF bytes.
        let mut marker_at = start + 1;
        while data.get(marker_at) == Some(&markers::P) {
            marker_at += 1;
        }
        let Some(&marker) = data.get(marker_at) else {
            return Err(damaged(ImageFormat::Jpeg, "truncated JPEG marker"));
        };
        match marker {
            markers::EOI => {
                let end = marker_at + 1;
                kept.push(from..end);
                return Ok(Scans {
                    kept,
                    trailer: end < data.len(),
                });
            }
            // A stuffed 0xFF byte in the scan data, a restart marker, TEM,
            // or a stray start of image: nothing follows them.
            markers::Z | 0x01 | markers::RST0..=markers::RST7 | markers::SOI => {
                at = marker_at + 1;
            }
            _ => {
                let length = read_u16(data, marker_at + 1, true).map(usize::from);
                let end = length
                    .filter(|&length| length >= 2)
                    .and_then(|length| marker_at.checked_add(1)?.checked_add(length));
                let Some((contents, end)) =
                    end.and_then(|end| Some((data.get(marker_at + 3..end)?, end)))
                else {
                    return Err(damaged(
                        ImageFormat::Jpeg,
                        "malformed or truncated segment after JPEG scan",
                    ));
                };
                if !keep(marker, contents) {
                    kept.push(from..start);
                    from = end;
                }
                at = end;
            }
        }
    }
    Err(damaged(
        ImageFormat::Jpeg,
        "missing JPEG end-of-image marker",
    ))
}

fn png(data: Bytes, options: ScrubOptions) -> Result<TakenApart> {
    let mut png =
        Png::from_bytes(data.clone()).map_err(|error| damaged(ImageFormat::Png, error))?;
    let exif = png.exif();
    let icc = png.icc_profile();
    let mut found = Found {
        // Reading stops at the end chunk.
        trailer: png.len() < data.len(),
        ..Found::default()
    };
    png.chunks_mut()
        .retain(|chunk| found.keep(png_part(chunk.kind(), chunk.contents()), options));
    if let Some(kept) = kept_exif(exif.as_ref(), options) {
        png.set_exif(Some(kept));
    }
    Ok(TakenApart {
        report: found.report(exif.as_deref(), icc.as_deref()),
        copy: Container::Png(png),
    })
}

/// What a PNG chunk of `kind` holding `contents` is.
fn png_part(kind: [u8; 4], contents: &[u8]) -> Part {
    match &kind {
        b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB" | b"sBIT"
        | b"cICP" | b"mDCV" | b"cLLI" | b"pHYs" | b"bKGD" | b"acTL" | b"fcTL" | b"fdAT" => {
            Part::Image
        }
        b"iCCP" => Part::ColorProfile,
        b"eXIf" => Part::Exif,
        b"tEXt" | b"zTXt" | b"iTXt" => png_text(kind, contents),
        _ => Part::Other,
    }
}

/// What a PNG text chunk is: XMP, a raw profile, or a comment.
fn png_text(kind: [u8; 4], contents: &[u8]) -> Part {
    let (keyword, rest) = split_at_nul(contents);
    let keyword = latin1(keyword);
    if keyword == PNG_XMP_KEYWORD {
        return Part::Xmp;
    }
    if let Some(profile) = keyword.strip_prefix(PNG_RAW_PROFILE) {
        return match profile.to_ascii_lowercase().as_str() {
            "xmp" => Part::Xmp,
            "iptc" | "8bim" => Part::Iptc,
            "exif" | "app1" => Part::Exif,
            _ => Part::Other,
        };
    }
    let text = match &kind {
        b"tEXt" => clip(&latin1(rest)),
        // Uncompressed international text: the compression flag and method,
        // then the language tag and translated keyword, each ending in NUL.
        b"iTXt" if rest.first() == Some(&0) => {
            let (_language, rest) = split_at_nul(rest.get(2..).unwrap_or_default());
            let (_translated, text) = split_at_nul(rest);
            clip(&String::from_utf8_lossy(text))
        }
        _ => None,
    };
    Part::Comment(Comment {
        keyword: clip(&keyword),
        text,
    })
}

fn webp(data: Bytes, options: ScrubOptions) -> Result<TakenApart> {
    let mut webp =
        WebP::from_bytes(data.clone()).map_err(|error| damaged(ImageFormat::Webp, error))?;
    let exif = webp.exif();
    let icc = webp.icc_profile();
    // The RIFF header gives the size of the file; reading stops there.
    let riff_size = read_u32(&data, 4, false)
        .and_then(|size| usize::try_from(size).ok())
        .map_or(0, |size| 8 + size + size % 2);
    let mut found = Found {
        trailer: riff_size < data.len(),
        ..Found::default()
    };
    webp.chunks_mut()
        .retain(|chunk| found.keep(webp_part(chunk.id()), options));
    if let Some(kept) = kept_exif(exif.as_ref(), options) {
        webp.set_exif(Some(kept));
    }
    flag_chunks(&mut webp);
    Ok(TakenApart {
        report: found.report(exif.as_deref(), icc.as_deref()),
        copy: Container::Webp(webp),
    })
}

/// What a WebP chunk with `id` is.
fn webp_part(id: [u8; 4]) -> Part {
    match id {
        CHUNK_VP8X | CHUNK_VP8 | CHUNK_VP8L | CHUNK_ALPH | CHUNK_ANIM | CHUNK_ANMF => Part::Image,
        CHUNK_ICCP => Part::ColorProfile,
        CHUNK_EXIF => Part::Exif,
        CHUNK_XMP => Part::Xmp,
        _ => Part::Other,
    }
}

/// Sets the VP8X header's ICC, EXIF, and XMP flags to the chunks `webp`
/// still has. (`img-parts` keeps the first two in step, not XMP's.)
fn flag_chunks(webp: &mut WebP) {
    const ICC: u8 = 0b0010_0000;
    const EXIF: u8 = 0b0000_1000;
    const XMP: u8 = 0b0000_0100;
    let present = [(ICC, CHUNK_ICCP), (EXIF, CHUNK_EXIF), (XMP, CHUNK_XMP)]
        .into_iter()
        .filter(|&(_, id)| webp.has_chunk(id))
        .fold(0, |flags, (flag, _)| flags | flag);
    let vp8x = webp
        .chunks_mut()
        .iter_mut()
        .find(|chunk| chunk.id() == CHUNK_VP8X);
    if let Some(RiffContent::Data(header)) = vp8x.map(|chunk| chunk.content_mut())
        && let Some(&flags) = header.first()
    {
        let mut changed = header.to_vec();
        changed[0] = (flags & !(ICC | EXIF | XMP)) | present;
        *header = changed.into();
    }
}

/// The EXIF data a copy made with `options` holds, given the file's `exif`:
/// none, or only its orientation when that turns or mirrors the image. EXIF
/// holding nothing else stays as it is.
fn kept_exif(exif: Option<&Bytes>, options: ScrubOptions) -> Option<Bytes> {
    if !options.keep_orientation {
        return None;
    }
    let exif = exif?;
    let orientation = turning_orientation(exif)?;
    Some(if orientation_only(exif) {
        exif.clone()
    } else {
        orientation_exif(orientation).into()
    })
}

/// The orientation `exif` records, when it turns or mirrors the image.
fn turning_orientation(exif: &[u8]) -> Option<u16> {
    exif_orientation(exif).filter(|orientation| (2..=8).contains(orientation))
}

/// Whether `exif` is a TIFF header and an IFD holding the orientation alone,
/// with no other IFD and no other bytes: what `orientation_exif` writes.
fn orientation_only(exif: &[u8]) -> bool {
    let big = match exif.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return false,
    };
    // Header (8 bytes), entry count, one entry, and the link to the next IFD.
    exif.len() == 8 + 2 + 12 + 4
        && read_u16(exif, 2, big) == Some(42)
        && read_u32(exif, 4, big) == Some(8)
        && read_u16(exif, 8, big) == Some(1)
        && read_u16(exif, 10, big) == Some(ORIENTATION_TAG)
        && read_u32(exif, 22, big) == Some(0)
}

/// The fields of the EXIF data `raw` worth naming; none when it is damaged.
fn exif_summary(raw: &[u8]) -> ExifSummary {
    let exif = match exif::Reader::new()
        .continue_on_error(true)
        .read_raw(raw.to_vec())
    {
        Ok(exif) => Some(exif),
        Err(exif::Error::PartialResult(partial)) => Some(partial.into_inner().0),
        Err(_) => None,
    };
    exif.as_ref()
        .and_then(metadata::summarize)
        .unwrap_or_default()
}

/// `bytes` up to the first NUL, and what follows it.
fn split_at_nul(bytes: &[u8]) -> (&[u8], &[u8]) {
    match bytes.iter().position(|&byte| byte == 0) {
        Some(at) => (&bytes[..at], &bytes[at + 1..]),
        None => (bytes, &[]),
    }
}

/// ISO 8859-1 text, as PNG keywords and `tEXt` chunks hold.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// `text` without surrounding blanks, cut to `COMMENT_CHARS` characters;
/// `None` when nothing is left.
fn clip(text: &str) -> Option<String> {
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    if text.is_empty() {
        return None;
    }
    Some(match text.char_indices().nth(COMMENT_CHARS) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    })
}

/// A container `img-parts` could not read: the file is damaged.
fn damaged(format: ImageFormat, error: impl std::fmt::Display) -> Error {
    Error::Decode(ImageError::Decoding(DecodingError::new(
        format
            .to_image_format()
            .map_or(ImageFormatHint::Unknown, ImageFormatHint::Exact),
        error.to_string(),
    )))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use exif::experimental::Writer;
    use exif::{Field, In, Rational, Tag, Value};
    use image::codecs::jpeg::JpegEncoder;
    use image::codecs::png::PngEncoder;
    use image::codecs::webp::WebPEncoder;
    use image::{DynamicImage, ImageEncoder, Rgb, RgbImage};
    use img_parts::png::PngChunk;
    use img_parts::riff::RiffChunk;

    use super::*;
    use crate::icc::tests::rgb_profile;
    use crate::probe::tests::{jpeg_bytes, with_exif, with_exif_orientation};

    const KEEP_NOTHING: ScrubOptions = ScrubOptions {
        keep_color_profile: false,
        keep_orientation: false,
    };

    /// Every pair of choices the sheet's two switches make.
    const EVERY_CHOICE: [ScrubOptions; 4] = [
        KEEP_NOTHING,
        ScrubOptions {
            keep_color_profile: true,
            keep_orientation: false,
        },
        ScrubOptions {
            keep_color_profile: false,
            keep_orientation: true,
        },
        ScrubOptions {
            keep_color_profile: true,
            keep_orientation: true,
        },
    ];

    #[derive(Debug, Clone, Copy)]
    enum Kind {
        Jpeg,
        Png,
        Webp,
    }

    /// A 32 × 16 image whose every pixel differs from its neighbors.
    fn ramp() -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(32, 16, |x, y| {
            Rgb([x as u8 * 8, y as u8 * 16, 128])
        }))
    }

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    fn ascii(tag: Tag, text: &str) -> Field {
        field(tag, Value::Ascii(vec![text.as_bytes().to_vec()]))
    }

    fn rational(tag: Tag, parts: &[(u32, u32)]) -> Field {
        let parts = parts.iter().map(|&part| Rational::from(part)).collect();
        field(tag, Value::Rational(parts))
    }

    /// Camera EXIF taken in Shanghai (31.2304° N, 121.4737° E), tagged
    /// with `orientation`. Every text field says "secret", which no copy
    /// may hold.
    fn camera_exif(orientation: u16) -> Vec<u8> {
        let fields = [
            ascii(Tag::Make, "Canon"),
            ascii(Tag::Model, "Canon EOS R5"),
            field(Tag::Orientation, Value::Short(vec![orientation])),
            ascii(Tag::Artist, "secret artist"),
            ascii(Tag::DateTimeOriginal, "2026:05:01 14:03:22"),
            ascii(Tag::GPSLatitudeRef, "N"),
            rational(Tag::GPSLatitude, &[(31, 1), (13, 1), (4944, 100)]),
            ascii(Tag::GPSLongitudeRef, "E"),
            rational(Tag::GPSLongitude, &[(121, 1), (28, 1), (2532, 100)]),
        ];
        let mut writer = Writer::new();
        for field in &fields {
            writer.push_field(field);
        }
        let mut out = Cursor::new(Vec::new());
        writer.write(&mut out, false).unwrap();
        out.into_inner()
    }

    /// `ramp()` encoded as `kind`, with `exif` and `icc` as its encoder
    /// writes them.
    fn encoded(kind: Kind, exif: Option<Vec<u8>>, icc: Option<Vec<u8>>) -> Vec<u8> {
        fn with(mut encoder: impl ImageEncoder, exif: Option<Vec<u8>>, icc: Option<Vec<u8>>) {
            if let Some(icc) = icc {
                encoder.set_icc_profile(icc).unwrap();
            }
            if let Some(exif) = exif {
                encoder.set_exif_metadata(exif).unwrap();
            }
            let image = ramp();
            encoder
                .write_image(image.as_bytes(), 32, 16, image.color().into())
                .unwrap();
        }
        let mut out = Vec::new();
        match kind {
            Kind::Jpeg => with(JpegEncoder::new_with_quality(&mut out, 90), exif, icc),
            Kind::Png => with(PngEncoder::new(&mut out), exif, icc),
            Kind::Webp => with(WebPEncoder::new_lossless(&mut out), exif, icc),
        }
        out
    }

    fn segment(marker: u8, contents: &[u8]) -> Vec<u8> {
        let length = u16::try_from(contents.len() + 2).unwrap();
        [
            &[markers::P, marker][..],
            &length.to_be_bytes()[..],
            contents,
        ]
        .concat()
    }

    /// A Photoshop resource block holding a ResolutionInfo resource named
    /// "r", then IPTC data with `caption`.
    fn photoshop_iptc(caption: &[u8]) -> Vec<u8> {
        let mut block = b"Photoshop 3.0\08BIM\x03\xED\x01r".to_vec();
        block.extend_from_slice(&3_u32.to_be_bytes());
        block.extend_from_slice(&[1, 2, 3, 0]);
        let mut iptc = vec![0x1C, 2, 120];
        iptc.extend_from_slice(&u16::try_from(caption.len()).unwrap().to_be_bytes());
        iptc.extend_from_slice(caption);
        block.extend_from_slice(b"8BIM\x04\x04\0\0");
        block.extend_from_slice(&u32::try_from(iptc.len()).unwrap().to_be_bytes());
        block.extend(iptc);
        block
    }

    /// `data` as a zlib stream of one stored block.
    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        let length = u16::try_from(data.len()).unwrap();
        let mut out = vec![0x78, 0x01, 0x01];
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&(!length).to_le_bytes());
        out.extend_from_slice(data);
        let (a, b) = data.iter().fold((1_u32, 0_u32), |(a, b), &byte| {
            let a = (a + u32::from(byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }

    const XMP: &[u8] = b"<x:xmpmeta><rdf:Description dc:creator=\"secret creator\"/></x:xmpmeta>";

    /// `ramp()` as `kind` with every kind of metadata the format holds: EXIF
    /// with a location and `orientation`, the Display P3 profile, XMP, IPTC
    /// or comments where the format has them, a block picos does not name,
    /// and data after the image.
    fn tagged(kind: Kind, orientation: u16) -> Vec<u8> {
        let image = encoded(
            kind,
            Some(camera_exif(orientation)),
            Some(rgb_profile("Display P3")),
        );
        match kind {
            Kind::Jpeg => {
                let end = image.len() - 2;
                assert_eq!(&image[end..], [markers::P, markers::EOI]);
                [
                    &image[..2],
                    &segment(markers::APP2, b"MPF\0II*\0\x08\0\0\0"),
                    &segment(markers::APP1, &[JPEG_XMP_PREFIX, XMP].concat()),
                    &segment(markers::APP13, &photoshop_iptc(b"secret caption")),
                    &segment(markers::APP12, b"Ducky secret"),
                    &segment(markers::COM, b"secret comment"),
                    &image[2..end],
                    // After the last scan, before the end of the image.
                    &segment(markers::COM, b" secret note "),
                    &image[end..],
                    // A second image, as MPF stores one, with EXIF of its own.
                    &with_exif(&jpeg_bytes(8, 8), &camera_exif(1)),
                ]
                .concat()
            }
            Kind::Png => {
                let mut png = Png::from_bytes(image.into()).unwrap();
                let at = png
                    .chunks()
                    .iter()
                    .position(|chunk| chunk.kind() == *b"IDAT")
                    .unwrap();
                let chunks = [
                    (
                        *b"iTXt",
                        [&b"XML:com.adobe.xmp\0\0\0\0\0"[..], XMP].concat(),
                    ),
                    (*b"tEXt", b"Comment\0secret comment \xA9".to_vec()),
                    (
                        *b"zTXt",
                        [&b"Description\0\0"[..], &zlib_stored(b"secret")[..]].concat(),
                    ),
                    (
                        *b"iTXt",
                        "Title\0\0\0zh\0标题\0secret 标题".as_bytes().to_vec(),
                    ),
                    (*b"tEXt", b"Raw profile type iptc\0\nsecret".to_vec()),
                    (*b"tIME", vec![7, 234, 5, 1, 14, 3, 22]),
                ];
                for (offset, (kind, contents)) in chunks.into_iter().enumerate() {
                    png.chunks_mut()
                        .insert(at + offset, PngChunk::new(kind, contents.into()));
                }
                [&png.encoder().bytes()[..], &b"secret trailer"[..]].concat()
            }
            Kind::Webp => {
                let mut webp = WebP::from_bytes(image.into()).unwrap();
                for (id, data) in [(CHUNK_XMP, XMP), (*b"ABCD", &b"secret"[..])] {
                    let content = RiffContent::Data(Bytes::from_static(data));
                    webp.chunks_mut().push(RiffChunk::new(id, content));
                }
                flag_chunks(&mut webp);
                [&webp.encoder().bytes()[..], &b"secret trailer"[..]].concat()
            }
        }
    }

    fn pixels(bytes: &[u8]) -> DynamicImage {
        image::load_from_memory(bytes).unwrap()
    }

    fn holds(bytes: &[u8], text: &[u8]) -> bool {
        bytes.windows(text.len()).any(|window| window == text)
    }

    /// The EXIF and ICC profile of `bytes` as `img-parts` reads them.
    fn exif_and_icc(kind: Kind, bytes: &[u8]) -> (Option<Bytes>, Option<Bytes>) {
        let bytes = Bytes::copy_from_slice(bytes);
        match kind {
            Kind::Jpeg => {
                let jpeg = Jpeg::from_bytes(bytes).unwrap();
                (jpeg.exif(), jpeg.icc_profile())
            }
            Kind::Png => {
                let png = Png::from_bytes(bytes).unwrap();
                (png.exif(), png.icc_profile())
            }
            Kind::Webp => {
                let webp = WebP::from_bytes(bytes).unwrap();
                (webp.exif(), webp.icc_profile())
            }
        }
    }

    fn display_p3() -> Option<ColorProfile> {
        Some(ColorProfile {
            description: Some("Display P3".to_owned()),
        })
    }

    #[test]
    fn reports_name_the_location_camera_and_every_other_block() {
        for kind in [Kind::Jpeg, Kind::Png, Kind::Webp] {
            let report = inspect(tagged(kind, 6)).unwrap();
            let exif = report.exif.clone().unwrap();
            let gps = exif.gps.unwrap();
            assert!((gps.latitude - 31.2304).abs() < 1e-9, "{kind:?}");
            assert!((gps.longitude - 121.4737).abs() < 1e-9, "{kind:?}");
            assert_eq!(exif.model.as_deref(), Some("Canon EOS R5"), "{kind:?}");
            assert_eq!(exif.artist.as_deref(), Some("secret artist"), "{kind:?}");
            assert_eq!(
                exif.date_taken.as_deref(),
                Some("2026-05-01T14:03:22"),
                "{kind:?}"
            );
            assert!(report.supported && report.xmp && report.trailer, "{kind:?}");
            assert_eq!(report.other, 1, "{kind:?}");
            assert_eq!(report.color_profile, display_p3(), "{kind:?}");
            assert_eq!(report.orientation, Some(6), "{kind:?}");
            for options in EVERY_CHOICE {
                assert!(report.removes_anything(options), "{kind:?}");
            }
        }

        let comment = |keyword: Option<&str>, text: Option<&str>| Comment {
            keyword: keyword.map(str::to_owned),
            text: text.map(str::to_owned),
        };
        let jpeg = inspect(tagged(Kind::Jpeg, 6)).unwrap();
        assert!(jpeg.iptc);
        assert_eq!(
            jpeg.comments,
            [
                comment(None, Some("secret comment")),
                comment(None, Some("secret note"))
            ]
        );
        let png = inspect(tagged(Kind::Png, 6)).unwrap();
        assert!(png.iptc);
        assert_eq!(
            png.comments,
            [
                comment(Some("Comment"), Some("secret comment ©")),
                // Compressed: named, not read.
                comment(Some("Description"), None),
                comment(Some("Title"), Some("secret 标题")),
            ]
        );
        let webp = inspect(tagged(Kind::Webp, 6)).unwrap();
        assert!(!webp.iptc && webp.comments.is_empty());
    }

    #[test]
    fn copies_keep_the_pixels_and_only_what_is_asked() {
        for kind in [Kind::Jpeg, Kind::Png, Kind::Webp] {
            let source = tagged(kind, 6);
            assert!(holds(&source, b"secret"), "{kind:?}");
            let copy = scrub(source.clone(), ScrubOptions::default()).unwrap();
            assert_eq!(pixels(&copy), pixels(&source), "{kind:?}");
            assert!(!holds(&copy, b"secret"), "{kind:?}");
            let (exif, icc) = exif_and_icc(kind, &copy);
            assert_eq!(exif.as_deref(), Some(&orientation_exif(6)[..]), "{kind:?}");
            assert_eq!(
                icc.as_deref(),
                Some(&rgb_profile("Display P3")[..]),
                "{kind:?}"
            );
            let report = inspect(copy.clone()).unwrap();
            let expected = ScrubReport {
                supported: true,
                color_profile: display_p3(),
                orientation: Some(6),
                ..ScrubReport::default()
            };
            assert_eq!(report, expected, "{kind:?}");
            assert!(
                !report.removes_anything(ScrubOptions::default()),
                "{kind:?}"
            );
            // Nothing is left to take out of the copy.
            assert_eq!(
                scrub(copy.clone(), ScrubOptions::default()).unwrap(),
                copy,
                "{kind:?}"
            );

            let bare = scrub(source.clone(), KEEP_NOTHING).unwrap();
            assert_eq!(pixels(&bare), pixels(&source), "{kind:?}");
            assert!(!holds(&bare, b"secret"), "{kind:?}");
            assert_eq!(exif_and_icc(kind, &bare), (None, None), "{kind:?}");
            let report = inspect(bare).unwrap();
            assert!(report.supported, "{kind:?}");
            for options in EVERY_CHOICE {
                assert!(!report.removes_anything(options), "{kind:?}");
            }
        }
    }

    #[test]
    fn jpeg_copies_end_with_the_image() {
        let source = tagged(Kind::Jpeg, 6);
        let copy = scrub(source.clone(), ScrubOptions::default()).unwrap();
        assert!(copy.ends_with(&[markers::P, markers::EOI]));
        let jpeg = Jpeg::from_bytes(copy.into()).unwrap();
        let markers: Vec<u8> = jpeg.segments().iter().map(JpegSegment::marker).collect();
        // JFIF and the profile stay; the MPF index goes with its images.
        assert!(!markers.contains(&markers::COM) && !markers.contains(&markers::APP13));
        assert_eq!(
            markers
                .iter()
                .filter(|&&marker| marker == markers::APP2)
                .count(),
            1
        );
    }

    #[test]
    fn upright_files_keep_no_orientation() {
        for kind in [Kind::Jpeg, Kind::Png, Kind::Webp] {
            let source = tagged(kind, 1);
            let report = inspect(source.clone()).unwrap();
            assert_eq!(report.orientation, None, "{kind:?}");
            let copy = scrub(source, ScrubOptions::default()).unwrap();
            assert_eq!(exif_and_icc(kind, &copy).0, None, "{kind:?}");
        }
    }

    #[test]
    fn an_orientation_alone_stays_as_it_is() {
        // Big-endian, unlike the EXIF picos writes.
        let source = with_exif_orientation(&jpeg_bytes(16, 8), 6);
        let exif = Jpeg::from_bytes(source.clone().into()).unwrap().exif();
        let report = inspect(source.clone()).unwrap();
        assert_eq!((report.exif.clone(), report.orientation), (None, Some(6)));
        assert!(!report.removes_anything(ScrubOptions::default()));
        assert!(report.removes_anything(KEEP_NOTHING));

        let copy = scrub(source.clone(), ScrubOptions::default()).unwrap();
        assert_eq!(exif_and_icc(Kind::Jpeg, &copy).0, exif);
        let copy = scrub(source, KEEP_NOTHING).unwrap();
        assert_eq!(exif_and_icc(Kind::Jpeg, &copy).0, None);
    }

    #[test]
    fn files_without_metadata_have_nothing_to_remove() {
        for kind in [Kind::Jpeg, Kind::Png, Kind::Webp] {
            let plain = encoded(kind, None, None);
            let report = inspect(plain.clone()).unwrap();
            assert_eq!(
                report,
                ScrubReport {
                    supported: true,
                    ..ScrubReport::default()
                },
                "{kind:?}"
            );
            for options in EVERY_CHOICE {
                assert!(!report.removes_anything(options), "{kind:?}");
            }
            assert_eq!(
                scrub(plain.clone(), KEEP_NOTHING).unwrap(),
                plain,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn other_formats_are_refused() {
        let mut gif = Cursor::new(Vec::new());
        ramp().write_to(&mut gif, image::ImageFormat::Gif).unwrap();
        let gif = gif.into_inner();
        assert!(matches!(
            scrub(gif.clone(), ScrubOptions::default()),
            Err(Error::ScrubUnsupported(ImageFormat::Gif))
        ));
        assert_eq!(inspect(gif).unwrap(), ScrubReport::default());
        assert!(matches!(
            scrub(b"plain text".to_vec(), ScrubOptions::default()),
            Err(Error::UnsupportedFormat)
        ));
        // A PNG chunk whose checksum is wrong: the file is damaged.
        let mut png = encoded(Kind::Png, None, None);
        png[29] ^= 1;
        assert!(matches!(inspect(png), Err(Error::Decode(_))));
    }

    #[test]
    fn iptc_is_found_behind_other_photoshop_resources() {
        assert!(holds_iptc(&photoshop_iptc(b"caption")));
        let mut resolution = b"Photoshop 3.0\08BIM\x03\xED\0\0".to_vec();
        resolution.extend_from_slice(&16_u32.to_be_bytes());
        resolution.extend_from_slice(&[0; 16]);
        assert!(!holds_iptc(&resolution));
        // Cut short: not read past its end.
        assert!(!holds_iptc(&resolution[..resolution.len() - 4]));
        assert!(!holds_iptc(b"Adobe_CM"));
    }

    #[test]
    fn malformed_post_sos_segment_fails_closed() {
        let mut jpeg = encoded(Kind::Jpeg, None, None);
        // Replace final EOI (FF D9) with a malformed APP1 segment (length = 1 < 2)
        // followed by trailing secret bytes.
        assert!(jpeg.ends_with(&[0xFF, 0xD9]));
        jpeg.truncate(jpeg.len() - 2);
        jpeg.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x01]);
        jpeg.extend_from_slice(b"SECRET_TRAILER");
        assert!(matches!(
            scrub(jpeg, ScrubOptions::default()),
            Err(Error::Decode(_))
        ));
    }
}
