//! Writing images to files (DESIGN.md §6.2): encoding edited pixels in the
//! chosen format with the source's metadata carried over, and re-tagging a
//! JPEG that was only turned or flipped instead of encoding it again.
//!
//! Decoded pixels are upright (`render::decode_file` applies the
//! orientation), so every encoded copy is tagged upright. The ICC profile
//! always goes in: it is part of what the pixel values mean. EXIF and XMP
//! go in unless the user strips them.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Rgba, RgbaImage};
use img_parts::jpeg::{Jpeg, JpegSegment, markers};
use img_parts::png::{Png, PngChunk};
use img_parts::riff::{RiffChunk, RiffContent};
use img_parts::webp::{CHUNK_XMP, WebP};
use img_parts::{Bytes, ImageEXIF};
use serde::{Deserialize, Serialize};

use crate::edit::Op;
use crate::{Error, ImageFormat, Result, jxl, raw};

/// Formats picos writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Jpeg,
    Png,
    /// Lossless WebP: the encoder picos uses has no lossy mode.
    Webp,
    Tiff,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
        }
    }

    /// The format a file of `format` is saved back in, when picos can
    /// write that format.
    pub fn for_saving(format: ImageFormat) -> Option<Self> {
        match format {
            ImageFormat::Jpeg => Some(Self::Jpeg),
            ImageFormat::Png => Some(Self::Png),
            ImageFormat::Webp => Some(Self::Webp),
            ImageFormat::Tiff => Some(Self::Tiff),
            ImageFormat::Gif
            | ImageFormat::Bmp
            | ImageFormat::Ico
            | ImageFormat::Avif
            | ImageFormat::Jxl
            | ImageFormat::Heif
            | ImageFormat::Raw(_)
            | ImageFormat::Video(_) => None,
        }
    }

    /// Whether EXIF and XMP go into files of this format. TIFF keeps the
    /// ICC profile only.
    pub fn carries_metadata(self) -> bool {
        self != Self::Tiff
    }
}

/// JPEG quality when the user has not chosen one, as when saving.
pub const DEFAULT_JPEG_QUALITY: u8 = 92;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// JPEG quality, 1 to 100; other formats are lossless.
    pub quality: u8,
    /// Carry EXIF and XMP over from the source.
    pub keep_metadata: bool,
}

/// The EXIF and XMP of a source file, which its copies carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Embedded {
    /// A TIFF structure, without JPEG's `Exif\0\0` prefix.
    pub exif: Option<Vec<u8>>,
    /// The XMP packet.
    pub xmp: Option<Vec<u8>>,
}

/// The EXIF and XMP of the file at `path`. Formats picos cannot read them
/// from (XMP in AVIF, HEIF, and RAW, and EXIF in TIFF, BMP, ICO) have none.
/// A RAW file's EXIF is written out again as `raw::exif` says, without
/// what only describes the RAW file itself.
pub fn read_embedded(path: &Path) -> Result<Embedded> {
    let mut reader = BufReader::new(File::open(path)?);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    // Damaged metadata costs only the metadata, not the copy.
    match format {
        ImageFormat::Jxl => {
            return match jxl::read_embedded(reader) {
                Err(error @ Error::Io(_)) => Err(error),
                embedded => Ok(embedded.unwrap_or_default()),
            };
        }
        // The `Exif` item, as the info panel reads it.
        ImageFormat::Avif | ImageFormat::Heif => {
            let exif = crate::metadata::read_exif(&mut reader)?;
            return Ok(Embedded {
                exif: exif.map(|exif| exif.buf().to_vec()),
                xmp: None,
            });
        }
        ImageFormat::Raw(raw) => {
            let exif = raw::exif(&mut reader, raw)?;
            return Ok(Embedded { exif, xmp: None });
        }
        ImageFormat::Video(_) => return Err(Error::UnsupportedFormat),
        _ => {}
    }
    let image_format = format.to_image_format().ok_or(Error::UnsupportedFormat)?;
    let mut decoder = ImageReader::with_format(reader, image_format).into_decoder()?;
    // The decoder's errors, too.
    Ok(Embedded {
        exif: decoder.exif_metadata().ok().flatten(),
        xmp: decoder.xmp_metadata().ok().flatten(),
    })
}

/// Encodes `image`, upright pixels in the colors `icc_profile` describes
/// (`None` for sRGB), as `options` say. `embedded` goes in, tagged upright
/// and without its now outdated EXIF thumbnail, when `options` keep
/// metadata and the format carries it.
pub fn encode(
    image: &DynamicImage,
    icc_profile: Option<&[u8]>,
    embedded: &Embedded,
    options: ExportOptions,
) -> Result<Vec<u8>> {
    let format = options.format;
    let embedded = if options.keep_metadata && format.carries_metadata() {
        upright(embedded)
    } else {
        Embedded::default()
    };
    let exif = embedded.exif.as_deref();
    let mut out = Cursor::new(Vec::new());
    match format {
        ExportFormat::Jpeg => {
            let quality = options.quality.clamp(1, 100);
            let target = for_jpeg(image);
            let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
            // A JPEG APP1 EXIF segment holds at most 65,533 bytes including its
            // 6-byte `Exif\0\0` header; larger blobs would overflow `u16` in
            // `JpegEncoder` and corrupt the file.
            let jpeg_exif = exif.filter(|data| data.len() <= JPEG_EXIF_MAX);
            prepare(&mut encoder, icc_for(&target, icc_profile), jpeg_exif)?;
            write(encoder, &target)?;
        }
        ExportFormat::Png => {
            let target = for_png(image);
            let mut encoder = PngEncoder::new_with_quality(
                &mut out,
                CompressionType::Default,
                FilterType::Adaptive,
            );
            prepare(&mut encoder, icc_for(&target, icc_profile), exif)?;
            write(encoder, &target)?;
        }
        ExportFormat::Webp => {
            let target = for_webp(image);
            let mut encoder = WebPEncoder::new_lossless(&mut out);
            prepare(&mut encoder, icc_for(&target, icc_profile), exif)?;
            write(encoder, &target)?;
        }
        ExportFormat::Tiff => {
            let target = for_tiff(image);
            let mut encoder = TiffEncoder::new(&mut out);
            prepare(&mut encoder, icc_for(&target, icc_profile), None)?;
            write(encoder, &target)?;
        }
    }
    let bytes = out.into_inner();
    match embedded.xmp {
        Some(xmp) => add_xmp(bytes, format, &xmp),
        None => Ok(bytes),
    }
}

/// `image` as a PNG without metadata, as [`encode`] writes one, in the
/// colors `icc_profile` describes, or `None` once `cancelled` is set. The
/// rows are compressed as they are written and the flag is read before
/// each one, so a Cancel stops even a large image's encoding at once: AI
/// upscale's 8× results take seconds to compress (DESIGN.md §6.8).
pub fn encode_png_unless(
    image: &DynamicImage,
    icc_profile: Option<&[u8]>,
    cancelled: &AtomicBool,
) -> Result<Option<Vec<u8>>> {
    let failed = |error: png::EncodingError| Error::Encode(error.to_string());
    let image = for_png(image);
    let (color, depth) = match image.color() {
        image::ColorType::L8 => (png::ColorType::Grayscale, png::BitDepth::Eight),
        image::ColorType::La8 => (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight),
        image::ColorType::Rgb8 => (png::ColorType::Rgb, png::BitDepth::Eight),
        image::ColorType::Rgba8 => (png::ColorType::Rgba, png::BitDepth::Eight),
        image::ColorType::L16 => (png::ColorType::Grayscale, png::BitDepth::Sixteen),
        image::ColorType::La16 => (png::ColorType::GrayscaleAlpha, png::BitDepth::Sixteen),
        image::ColorType::Rgb16 => (png::ColorType::Rgb, png::BitDepth::Sixteen),
        image::ColorType::Rgba16 => (png::ColorType::Rgba, png::BitDepth::Sixteen),
        other => unreachable!("for_png leaves 8 or 16-bit gray or RGB, not {other:?}"),
    };
    let mut info = png::Info::with_size(image.width(), image.height());
    info.icc_profile = icc_for(&image, icc_profile).map(Cow::Borrowed);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::with_info(&mut out, info).map_err(failed)?;
    encoder.set_color(color);
    encoder.set_depth(depth);
    // What `encode` asks of `image`'s encoder: `CompressionType::Default`
    // and `FilterType::Adaptive`.
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_filter(png::Filter::Adaptive);
    let mut writer = encoder.write_header().map_err(failed)?;
    let mut stream = writer.stream_writer().map_err(failed)?;
    // Rows of `bytes_per_pixel × width` bytes; a zero size never gets here,
    // since `write_header` refuses it.
    let row = usize::from(image.color().bytes_per_pixel()) * image.width() as usize;
    // PNG keeps 16-bit samples big-endian; `image` holds them as the CPU does.
    let mut big_endian = Vec::new();
    for line in image.as_bytes().chunks_exact(row) {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let line = if depth == png::BitDepth::Sixteen {
            big_endian.clear();
            big_endian.extend(
                line.as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&sample| u16::from_ne_bytes(sample).to_be_bytes()),
            );
            &big_endian
        } else {
            line
        };
        stream.write_all(line)?;
    }
    stream.finish().map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(Some(out))
}

/// Drops an ICC profile whose data color space disagrees with `image`
/// (e.g. an RGB profile on a grayscale output, or a GRAY profile on RGB).
fn icc_for<'a>(image: &DynamicImage, icc: Option<&'a [u8]>) -> Option<&'a [u8]> {
    let profile = icc?;
    if profile.len() >= 20 {
        let space = &profile[16..20];
        if is_gray(image) && space != b"GRAY" {
            return None;
        }
        if !is_gray(image) && space == b"GRAY" {
            return None;
        }
    }
    Some(profile)
}

fn prepare(encoder: &mut impl ImageEncoder, icc: Option<&[u8]>, exif: Option<&[u8]>) -> Result<()> {
    let refused = |error: image::error::UnsupportedError| Error::Encode(error.to_string());
    if let Some(profile) = icc {
        encoder.set_icc_profile(profile.to_vec()).map_err(refused)?;
    }
    if let Some(exif) = exif {
        encoder.set_exif_metadata(exif.to_vec()).map_err(refused)?;
    }
    Ok(())
}

fn write(encoder: impl ImageEncoder, image: &DynamicImage) -> Result<()> {
    image
        .write_with_encoder(encoder)
        .map_err(|error| Error::Encode(error.to_string()))
}

/// `embedded` tagged upright, without the EXIF thumbnail, which shows the
/// image as it was before editing.
fn upright(embedded: &Embedded) -> Embedded {
    let mut upright = embedded.clone();
    if let Some(exif) = &mut upright.exif {
        set_exif_orientation(exif, 1);
        drop_exif_thumbnail(exif);
    }
    if let Some(xmp) = &mut upright.xmp {
        set_xmp_orientation(xmp, 1);
    }
    upright
}

fn is_gray(image: &DynamicImage) -> bool {
    matches!(
        image,
        DynamicImage::ImageLuma8(_)
            | DynamicImage::ImageLumaA8(_)
            | DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
    )
}

/// Opaque 8-bit pixels, gray or RGB as the image is; JPEG has no alpha, so
/// transparency is laid over white rather than dropped to whatever color
/// the transparent pixels happen to hold.
fn for_jpeg(image: &DynamicImage) -> Cow<'_, DynamicImage> {
    if !image.color().has_alpha() {
        return match image {
            DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_) => Cow::Borrowed(image),
            _ if is_gray(image) => Cow::Owned(image.to_luma8().into()),
            _ => Cow::Owned(image.to_rgb8().into()),
        };
    }
    let flat = DynamicImage::ImageRgba8(over_white(image.to_rgba8()));
    Cow::Owned(if is_gray(image) {
        flat.to_luma8().into()
    } else {
        flat.to_rgb8().into()
    })
}

fn over_white(mut pixels: RgbaImage) -> RgbaImage {
    for Rgba([red, green, blue, alpha]) in pixels.pixels_mut() {
        let opacity = u32::from(*alpha);
        for channel in [red, green, blue] {
            *channel = ((u32::from(*channel) * opacity + 255 * (255 - opacity) + 127) / 255) as u8;
        }
        *alpha = 255;
    }
    pixels
}

/// PNG keeps gray, alpha, and 16 bits; floating point becomes 16-bit.
fn for_png(image: &DynamicImage) -> Cow<'_, DynamicImage> {
    match image {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_)
        | DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_) => Cow::Borrowed(image),
        DynamicImage::ImageRgb32F(_) => Cow::Owned(image.to_rgb16().into()),
        _ => Cow::Owned(image.to_rgba16().into()),
    }
}

/// WebP is 8-bit, gray or RGB, with or without alpha.
fn for_webp(image: &DynamicImage) -> Cow<'_, DynamicImage> {
    match image {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_) => Cow::Borrowed(image),
        DynamicImage::ImageLuma16(_) => Cow::Owned(image.to_luma8().into()),
        DynamicImage::ImageLumaA16(_) => Cow::Owned(image.to_luma_alpha8().into()),
        _ if image.color().has_alpha() => Cow::Owned(image.to_rgba8().into()),
        _ => Cow::Owned(image.to_rgb8().into()),
    }
}

/// TIFF takes everything but gray with alpha, which becomes RGBA.
fn for_tiff(image: &DynamicImage) -> Cow<'_, DynamicImage> {
    match image {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_)
        | DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_)
        | DynamicImage::ImageRgb32F(_)
        | DynamicImage::ImageRgba32F(_) => Cow::Borrowed(image),
        DynamicImage::ImageLumaA8(_) => Cow::Owned(image.to_rgba8().into()),
        _ => Cow::Owned(image.to_rgba16().into()),
    }
}

/// How XMP is marked in a JPEG APP1 segment.
const JPEG_XMP_PREFIX: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// The most a JPEG segment holds, after its two length bytes.
const JPEG_SEGMENT_MAX: usize = 65_533;
/// The most raw TIFF/EXIF bytes that fit inside one JPEG APP1 EXIF segment
/// (after the 6-byte `Exif\0\0` identifier).
const JPEG_EXIF_MAX: usize = JPEG_SEGMENT_MAX - 6;
/// An uncompressed PNG `iTXt` chunk holding XMP: its keyword, then the
/// compression flag and method, and empty language and translated keyword.
const PNG_XMP_HEADER: &[u8] = b"XML:com.adobe.xmp\0\0\0\0\0";

/// `bytes`, an encoded file, with the XMP packet `xmp` added where its
/// format keeps one. A packet too large for one JPEG segment is left out:
/// picos does not write extended XMP.
fn add_xmp(bytes: Vec<u8>, format: ExportFormat, xmp: &[u8]) -> Result<Vec<u8>> {
    let bytes = Bytes::from(bytes);
    let with_xmp = match format {
        ExportFormat::Jpeg if JPEG_XMP_PREFIX.len() + xmp.len() <= JPEG_SEGMENT_MAX => {
            let mut jpeg = Jpeg::from_bytes(bytes).map_err(container)?;
            // After the other application segments, before the image data.
            let at = jpeg
                .segments()
                .iter()
                .position(|segment| !(markers::APP0..=markers::APP15).contains(&segment.marker()))
                .unwrap_or(0);
            let contents = [JPEG_XMP_PREFIX, xmp].concat();
            jpeg.segments_mut().insert(
                at,
                JpegSegment::new_with_contents(markers::APP1, contents.into()),
            );
            jpeg.encoder().bytes()
        }
        ExportFormat::Png => {
            let mut png = Png::from_bytes(bytes).map_err(container)?;
            let at = png
                .chunks()
                .iter()
                .position(|chunk| chunk.kind() == *b"IDAT")
                .unwrap_or(png.chunks().len());
            let contents = [PNG_XMP_HEADER, xmp].concat();
            png.chunks_mut()
                .insert(at, PngChunk::new(*b"iTXt", contents.into()));
            png.encoder().bytes()
        }
        ExportFormat::Webp => {
            let mut webp = WebP::from_bytes(bytes).map_err(container)?;
            let chunk = RiffContent::Data(Bytes::copy_from_slice(xmp));
            webp.chunks_mut().push(RiffChunk::new(CHUNK_XMP, chunk));
            // Setting the EXIF again ensures a VP8X header is created when
            // missing, and explicitly setting bit 2 (0x04) guarantees the
            // VP8X XMP flag stays set even when VP8X already existed for
            // EXIF or ICC.
            let exif = webp.exif();
            webp.set_exif(exif);
            if let Some(vp8x) = webp
                .chunks_mut()
                .iter_mut()
                .find(|chunk| chunk.id() == *b"VP8X")
                && let RiffContent::Data(data) = vp8x.content()
                && !data.is_empty()
            {
                let mut updated = data.to_vec();
                updated[0] |= 0x04;
                *vp8x = RiffChunk::new(*b"VP8X", RiffContent::Data(Bytes::from(updated)));
            }
            webp.encoder().bytes()
        }
        ExportFormat::Jpeg | ExportFormat::Tiff => bytes,
    };
    Ok(with_xmp.to_vec())
}

fn container(error: img_parts::Error) -> Error {
    Error::Encode(error.to_string())
}

/// `source`, a JPEG file's bytes, tagged to show turned and flipped as `ops`
/// say, with its compressed pixels and everything else as they were, so no
/// quality is lost. `None` when an operation does more than turn or flip,
/// or when the EXIF has no orientation entry to change (picos does not
/// rebuild EXIF structures).
pub fn reorient_jpeg(source: &[u8], ops: &[Op]) -> Result<Option<Vec<u8>>> {
    let Some(turn) = Turn::of_ops(ops) else {
        return Ok(None);
    };
    let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(source)).map_err(container)?;
    let exif = jpeg.exif();
    let shown = exif
        .as_deref()
        .and_then(exif_orientation)
        .and_then(Turn::of_orientation)
        .unwrap_or(Turn::NONE);
    let current = shown.orientation();
    let next = shown.then(turn).orientation();
    if next != current {
        match exif {
            Some(exif) => {
                let mut exif = exif.to_vec();
                if !set_exif_orientation(&mut exif, next) {
                    return Ok(None);
                }
                jpeg.set_exif(Some(exif.into()));
            }
            None => jpeg.set_exif(Some(orientation_exif(next).into())),
        }
        // XMP may repeat the orientation; keep it in step.
        for segment in jpeg.segments_mut() {
            let contents = segment.contents();
            if segment.marker() == markers::APP1 && contents.starts_with(JPEG_XMP_PREFIX) {
                let mut contents = contents.to_vec();
                set_xmp_orientation(&mut contents[JPEG_XMP_PREFIX.len()..], next);
                *segment = JpegSegment::new_with_contents(markers::APP1, contents.into());
            }
        }
    }
    Ok(Some(jpeg.encoder().bytes().to_vec()))
}

/// Quarter turns and mirroring, as the matrix they apply to a point
/// (x, y), with y pointing down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Turn([[i8; 2]; 2]);

impl Turn {
    const NONE: Self = Self([[1, 0], [0, 1]]);
    const QUARTER: Self = Self([[0, -1], [1, 0]]);
    const MIRROR: Self = Self([[-1, 0], [0, 1]]);
    const UPSIDE_DOWN: Self = Self([[1, 0], [0, -1]]);

    /// What showing a file tagged with each EXIF orientation, 1 to 8, does
    /// to its stored pixels.
    const ORIENTATIONS: [Self; 8] = [
        Self::NONE,
        Self::MIRROR,
        Self([[-1, 0], [0, -1]]),
        Self::UPSIDE_DOWN,
        // Across the main diagonal, and across the other one.
        Self([[0, 1], [1, 0]]),
        Self::QUARTER,
        Self([[0, -1], [-1, 0]]),
        Self([[0, 1], [-1, 0]]),
    ];

    fn of_orientation(orientation: u16) -> Option<Self> {
        let index = usize::from(orientation).checked_sub(1)?;
        Self::ORIENTATIONS.get(index).copied()
    }

    /// The EXIF orientation that shows stored pixels turned as `self`.
    fn orientation(self) -> u16 {
        let index = Self::ORIENTATIONS.iter().position(|&turn| turn == self);
        // The eight orientations are every combination there is.
        index.map_or(1, |index| index as u16 + 1)
    }

    /// The operations taken together, when each only turns or flips.
    fn of_ops(ops: &[Op]) -> Option<Self> {
        ops.iter().try_fold(Self::NONE, |turn, op| {
            let step = match *op {
                Op::Rotate90 {
                    turns: turns @ 1..=3,
                } => (1..turns).fold(Self::QUARTER, |quarter, _| quarter.then(Self::QUARTER)),
                Op::Flip { horizontal: true } => Self::MIRROR,
                Op::Flip { horizontal: false } => Self::UPSIDE_DOWN,
                _ => return None,
            };
            Some(turn.then(step))
        })
    }

    /// `self`, then `next`.
    fn then(self, next: Self) -> Self {
        let (a, b) = (next.0, self.0);
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| a[row][0] * b[0][column] + a[row][1] * b[1][column])
        }))
    }
}

pub(crate) const ORIENTATION_TAG: u16 = 0x0112;

/// Where the orientation value sits in `exif`, a TIFF structure, and
/// whether it is big-endian: an entry of IFD0 holding one SHORT.
fn orientation_slot(exif: &[u8]) -> Option<(usize, bool)> {
    let big = match exif.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let ifd = usize::try_from(read_u32(exif, 4, big)?).ok()?;
    if read_u16(exif, 2, big)? != 42 {
        return None;
    }
    let entries = usize::from(read_u16(exif, ifd, big)?);
    (0..entries).find_map(|index| {
        let entry = ifd.checked_add(2)?.checked_add(index.checked_mul(12)?)?;
        let slot = entry.checked_add(8)?;
        let end = slot.checked_add(2)?;
        exif.get(slot..end)?;
        let one_short = read_u16(exif, entry.checked_add(2)?, big)? == 3
            && read_u32(exif, entry.checked_add(4)?, big)? == 1;
        (read_u16(exif, entry, big)? == ORIENTATION_TAG && one_short).then_some((slot, big))
    })
}

pub(crate) fn read_u16(bytes: &[u8], at: usize, big: bool) -> Option<u16> {
    let pair = [*bytes.get(at)?, *bytes.get(at.checked_add(1)?)?];
    Some(if big {
        u16::from_be_bytes(pair)
    } else {
        u16::from_le_bytes(pair)
    })
}

pub(crate) fn read_u32(bytes: &[u8], at: usize, big: bool) -> Option<u32> {
    let end = at.checked_add(4)?;
    let quad: [u8; 4] = bytes.get(at..end)?.try_into().ok()?;
    Some(if big {
        u32::from_be_bytes(quad)
    } else {
        u32::from_le_bytes(quad)
    })
}

/// The orientation entry of IFD0 in `exif`, a TIFF structure.
pub(crate) fn exif_orientation(exif: &[u8]) -> Option<u16> {
    let (at, big) = orientation_slot(exif)?;
    read_u16(exif, at, big)
}

/// Sets the orientation in `exif`; `false` when it has no entry for one.
fn set_exif_orientation(exif: &mut [u8], orientation: u16) -> bool {
    let Some((at, big)) = orientation_slot(exif) else {
        return false;
    };
    let Some(slot) = at.checked_add(2).and_then(|end| exif.get_mut(at..end)) else {
        return false;
    };
    let bytes = if big {
        orientation.to_be_bytes()
    } else {
        orientation.to_le_bytes()
    };
    slot.copy_from_slice(&bytes);
    true
}

/// Reads an array of TIFF SHORT (type 3) or LONG (type 4) values from an IFD
/// entry at `entry`, returning the decoded values and any out-of-line byte
/// range they occupy in `exif`.
fn read_tiff_u32s(exif: &[u8], entry: usize, big: bool) -> (Vec<u32>, Option<(usize, usize)>) {
    const TYPE_SHORT: u16 = 3;
    const TYPE_LONG: u16 = 4;
    const MAX_STRIPS: usize = 4096;

    let Some(kind) = entry.checked_add(2).and_then(|at| read_u16(exif, at, big)) else {
        return (Vec::new(), None);
    };
    let Some(count) = entry
        .checked_add(4)
        .and_then(|at| read_u32(exif, at, big))
        .and_then(|c| usize::try_from(c).ok())
    else {
        return (Vec::new(), None);
    };
    if count == 0 || count > MAX_STRIPS {
        return (Vec::new(), None);
    }
    let elem_size = match kind {
        TYPE_SHORT => 2usize,
        TYPE_LONG => 4usize,
        _ => return (Vec::new(), None),
    };
    let Some(byte_len) = count.checked_mul(elem_size) else {
        return (Vec::new(), None);
    };
    let Some(value_field) = entry.checked_add(8) else {
        return (Vec::new(), None);
    };
    let (data_start, out_of_line) = if byte_len <= 4 {
        (value_field, None)
    } else {
        let Some(offset) = read_u32(exif, value_field, big).and_then(|o| usize::try_from(o).ok())
        else {
            return (Vec::new(), None);
        };
        let Some(end) = offset.checked_add(byte_len) else {
            return (Vec::new(), None);
        };
        if end > exif.len() {
            return (Vec::new(), None);
        }
        (offset, Some((offset, end)))
    };

    let mut values = Vec::with_capacity(count);
    for i in 0..count {
        let Some(at) = i
            .checked_mul(elem_size)
            .and_then(|delta| data_start.checked_add(delta))
        else {
            break;
        };
        let value = match kind {
            TYPE_SHORT => read_u16(exif, at, big).map(u32::from),
            TYPE_LONG => read_u32(exif, at, big),
            _ => None,
        };
        let Some(value) = value else {
            break;
        };
        values.push(value);
    }
    (values, out_of_line)
}

/// Unlinks IFD1, the EXIF thumbnail, and physically wipes IFD1 and its
/// embedded JPEG or uncompressed TIFF thumbnail bytes so unredacted image
/// data never remains in exported files (DESIGN.md §6.4). Trailing wiped
/// ranges are truncated from `exif`.
fn drop_exif_thumbnail(exif: &mut Vec<u8>) {
    const TAG_STRIP_OFFSETS: u16 = 0x0111;
    const TAG_STRIP_BYTE_COUNTS: u16 = 0x0117;
    const TAG_JPEG_OFFSET: u16 = 0x0201;
    const TAG_JPEG_LENGTH: u16 = 0x0202;
    const MAX_CHAIN: usize = 16;

    let big = match exif.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return,
    };
    if read_u16(exif, 2, big) != Some(42) {
        return;
    }
    let Some(ifd0) = read_u32(exif, 4, big).and_then(|ifd| usize::try_from(ifd).ok()) else {
        return;
    };
    let Some(entries0) = read_u16(exif, ifd0, big) else {
        return;
    };
    let Some(next0) = ifd0
        .checked_add(2)
        .and_then(|at| at.checked_add(usize::from(entries0).checked_mul(12)?))
    else {
        return;
    };
    let Some(ifd0_end) = next0.checked_add(4) else {
        return;
    };
    let Some(first_ifd1) = read_u32(exif, next0, big) else {
        return;
    };

    // Unlink IFD1 from IFD0.
    if let Some(link) = exif.get_mut(next0..ifd0_end) {
        link.fill(0);
    }

    if first_ifd1 == 0 {
        return;
    }

    let mut wipe: Vec<(usize, usize)> = Vec::new();
    let mut visited: Vec<usize> = Vec::new();
    let mut current = usize::try_from(first_ifd1).ok();

    for _ in 0..MAX_CHAIN {
        let Some(offset) = current.filter(|&o| o >= 8 && o < exif.len()) else {
            break;
        };
        if visited.contains(&offset) {
            break;
        }
        visited.push(offset);

        let Some(count) = read_u16(exif, offset, big) else {
            break;
        };
        let Some(entries_end) = offset
            .checked_add(2)
            .and_then(|at| at.checked_add(usize::from(count).checked_mul(12)?))
        else {
            break;
        };
        if entries_end > exif.len() {
            break;
        }
        let next_ifd = read_u32(exif, entries_end, big).unwrap_or(0);
        let table_end = entries_end.saturating_add(4).min(exif.len());
        wipe.push((offset, table_end));

        let mut jpeg_offset: Option<usize> = None;
        let mut jpeg_length: Option<usize> = None;
        let mut strip_offsets: Vec<u32> = Vec::new();
        let mut strip_counts: Vec<u32> = Vec::new();

        for i in 0..usize::from(count) {
            let entry = offset + 2 + i * 12;
            let Some(tag) = read_u16(exif, entry, big) else {
                continue;
            };
            match tag {
                TAG_JPEG_OFFSET => {
                    let (vals, extra) = read_tiff_u32s(exif, entry, big);
                    if let Some(&v) = vals.first() {
                        jpeg_offset = usize::try_from(v).ok();
                    }
                    if let Some(r) = extra {
                        wipe.push(r);
                    }
                }
                TAG_JPEG_LENGTH => {
                    let (vals, extra) = read_tiff_u32s(exif, entry, big);
                    if let Some(&v) = vals.first() {
                        jpeg_length = usize::try_from(v).ok();
                    }
                    if let Some(r) = extra {
                        wipe.push(r);
                    }
                }
                TAG_STRIP_OFFSETS => {
                    let (vals, extra) = read_tiff_u32s(exif, entry, big);
                    strip_offsets = vals;
                    if let Some(r) = extra {
                        wipe.push(r);
                    }
                }
                TAG_STRIP_BYTE_COUNTS => {
                    let (vals, extra) = read_tiff_u32s(exif, entry, big);
                    strip_counts = vals;
                    if let Some(r) = extra {
                        wipe.push(r);
                    }
                }
                _ => {}
            }
        }

        if let Some(off) = jpeg_offset.filter(|&o| o < exif.len()) {
            let end = match jpeg_length {
                Some(len) => off.saturating_add(len).min(exif.len()),
                None => exif.len(),
            };
            if end > off {
                wipe.push((off, end));
            }
        }
        for (&off, &len) in strip_offsets.iter().zip(strip_counts.iter()) {
            if let (Ok(off), Ok(len)) = (usize::try_from(off), usize::try_from(len))
                && off < exif.len()
            {
                let end = off.saturating_add(len).min(exif.len());
                if end > off {
                    wipe.push((off, end));
                }
            }
        }

        current = (next_ifd != 0)
            .then(|| usize::try_from(next_ifd).ok())
            .flatten();
    }

    // Never wipe the TIFF header (0..8) or IFD0 itself if a crafted IFD1 points backwards.
    let protected = [(0usize, 8usize), (ifd0, ifd0_end)];
    let mut clipped: Vec<(usize, usize)> = Vec::new();
    for (start, end) in wipe {
        let mut pieces = vec![(start.min(exif.len()), end.min(exif.len()))];
        for (p_start, p_end) in protected {
            let mut next_pieces = Vec::new();
            for (a, b) in pieces {
                if a >= b {
                    continue;
                }
                if b <= p_start || a >= p_end {
                    next_pieces.push((a, b));
                } else {
                    if a < p_start {
                        next_pieces.push((a, p_start));
                    }
                    if b > p_end {
                        next_pieces.push((p_end, b));
                    }
                }
            }
            pieces = next_pieces;
        }
        clipped.extend(pieces.into_iter().filter(|(a, b)| a < b));
    }

    if clipped.is_empty() {
        return;
    }
    clipped.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(clipped.len());
    for (start, end) in clipped {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }

    for &(start, end) in &merged {
        exif[start..end].fill(0);
    }
    if let Some(&(start, end)) = merged.last()
        && end == exif.len()
    {
        exif.truncate(start);
    }
}

/// EXIF holding only an orientation, for a JPEG that had none and for
/// copies without metadata that keep the orientation (`scrub`).
pub(crate) fn orientation_exif(orientation: u16) -> Vec<u8> {
    let mut exif = b"II*\0".to_vec();
    // IFD0 follows the header and holds one entry: one SHORT, in place.
    exif.extend_from_slice(&8_u32.to_le_bytes());
    exif.extend_from_slice(&1_u16.to_le_bytes());
    exif.extend_from_slice(&ORIENTATION_TAG.to_le_bytes());
    exif.extend_from_slice(&3_u16.to_le_bytes());
    exif.extend_from_slice(&1_u32.to_le_bytes());
    exif.extend_from_slice(&orientation.to_le_bytes());
    exif.extend_from_slice(&[0, 0]);
    // No IFD follows.
    exif.extend_from_slice(&0_u32.to_le_bytes());
    exif
}

/// Sets every `tiff:Orientation` in an XMP packet, written as an attribute
/// (`tiff:Orientation="6"`) or an element (`<tiff:Orientation>6<`), to
/// `orientation`. A packet without one stays as it is.
fn set_xmp_orientation(xmp: &mut [u8], orientation: u16) {
    const NAME: &[u8] = b"tiff:Orientation";
    let Ok(digit) = u8::try_from(orientation).map(|value| b'0' + value) else {
        return;
    };
    let mut from = 0;
    while let Some(found) = xmp[from..]
        .windows(NAME.len())
        .position(|window| window == NAME)
    {
        let mut at = from + found + NAME.len();
        let skip_spaces = |mut at: usize| {
            while xmp.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            at
        };
        at = skip_spaces(at);
        let value = match xmp.get(at) {
            Some(b'=') => {
                let quote = skip_spaces(at + 1);
                matches!(xmp.get(quote), Some(b'"' | b'\'')).then_some(quote + 1)
            }
            Some(b'>') => Some(at + 1),
            _ => None,
        };
        if let Some(value) = value {
            let single_digit = xmp
                .get(value)
                .is_some_and(|byte| (b'1'..=b'8').contains(byte))
                && !xmp.get(value + 1).is_some_and(u8::is_ascii_digit);
            if single_digit {
                xmp[value] = digit;
            }
            at = value;
        }
        from = at;
    }
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView, GrayAlphaImage, LumaA, Rgb, RgbImage};

    use super::*;
    use crate::edit;
    use crate::icc::tests::rgb_profile;
    use crate::probe::tests::{with_exif, with_exif_orientation};
    use crate::render::decode_file;

    const QUARTER: Op = Op::Rotate90 { turns: 1 };
    const MIRROR: Op = Op::Flip { horizontal: true };

    /// A 32 × 16 image whose every pixel differs from its neighbors, so a
    /// turn or flip shows.
    fn ramp() -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(32, 16, |x, y| {
            Rgb([x as u8 * 8, y as u8 * 16, 128])
        }))
    }

    fn jpeg(image: &DynamicImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image
            .write_with_encoder(JpegEncoder::new_with_quality(&mut out, 95))
            .unwrap();
        out.into_inner()
    }

    /// `bytes` as a file in `dir`, decoded as picos shows it.
    fn shown(dir: &Path, name: &str, bytes: &[u8]) -> DynamicImage {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        decode_file(&path).unwrap().image
    }

    /// The scan data: everything from the start-of-scan marker on.
    fn scan(jpeg: &[u8]) -> &[u8] {
        let at = jpeg
            .windows(2)
            .position(|pair| pair == [0xFF, 0xDA])
            .unwrap();
        &jpeg[at..]
    }

    #[test]
    fn turns_combine_as_the_exif_orientations_do() {
        for orientation in 1..=8 {
            let turn = Turn::of_orientation(orientation).unwrap();
            assert_eq!(turn.orientation(), orientation);
        }
        let after = |orientation: u16, ops: &[Op]| {
            let turn = Turn::of_ops(ops).unwrap();
            Turn::of_orientation(orientation)
                .unwrap()
                .then(turn)
                .orientation()
        };
        assert_eq!(after(1, &[QUARTER]), 6);
        assert_eq!(after(6, &[Op::Rotate90 { turns: 3 }]), 1);
        assert_eq!(after(1, &[QUARTER; 4]), 1);
        assert_eq!(after(1, &[MIRROR]), 2);
        assert_eq!(after(1, &[Op::Rotate90 { turns: 2 }]), 3);
        // Turned for display, then mirrored: across the main diagonal.
        assert_eq!(after(6, &[MIRROR]), 5);
        assert_eq!(after(1, &[]), 1);
        let crop = Op::Crop {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        assert_eq!(Turn::of_ops(&[QUARTER, crop]), None);
    }

    #[test]
    fn turned_jpegs_are_retagged_and_show_as_the_operations_say() {
        let dir = tempfile::tempdir().unwrap();
        // Stored on its side, shown upright through orientation 6.
        let source = with_exif_orientation(&jpeg(&ramp()), 6);
        let upright = shown(dir.path(), "source.jpg", &source);
        for ops in [
            &[QUARTER][..],
            &[MIRROR],
            &[Op::Rotate90 { turns: 3 }, Op::Flip { horizontal: false }],
            &[Op::Rotate90 { turns: 3 }],
        ] {
            let turned = reorient_jpeg(&source, ops).unwrap().unwrap();
            // Not one compressed byte changes.
            assert_eq!(scan(&turned), scan(&source), "{ops:?}");
            let expected = edit::apply(upright.clone(), ops).unwrap();
            assert_eq!(
                shown(dir.path(), "turned.jpg", &turned),
                expected,
                "{ops:?}"
            );
        }
        // Nothing to turn leaves the file as it was.
        assert_eq!(reorient_jpeg(&source, &[]).unwrap().unwrap(), source);
        // Anything more than turning has to be encoded again.
        let resize = Op::Resize {
            width: 8,
            height: 8,
            filter: edit::Filter::Nearest,
        };
        assert_eq!(reorient_jpeg(&source, &[QUARTER, resize]).unwrap(), None);
    }

    #[test]
    fn jpegs_without_an_orientation_entry_get_one_only_when_they_have_no_exif() {
        let dir = tempfile::tempdir().unwrap();
        let plain = jpeg(&ramp());
        let turned = reorient_jpeg(&plain, &[QUARTER]).unwrap().unwrap();
        assert_eq!(
            shown(dir.path(), "turned.jpg", &turned),
            shown(dir.path(), "plain.jpg", &plain).rotate90()
        );

        // EXIF with an entry other than the orientation: picos does not
        // rebuild it, so the copy is encoded again instead.
        let mut other = b"II*\0\x08\0\0\0\x01\0".to_vec();
        other.extend_from_slice(&0x010F_u16.to_le_bytes()); // Make
        other.extend_from_slice(&[2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let tagged = with_exif(&plain, &other);
        assert_eq!(reorient_jpeg(&tagged, &[QUARTER]).unwrap(), None);
    }

    #[test]
    fn xmp_orientations_follow_as_attributes_and_elements() {
        let mut xmp = br#"<rdf:Description tiff:Orientation = "6" xmp:Rating="5"/>
            <tiff:Orientation>8</tiff:Orientation> tiff:Orientation="16""#
            .to_vec();
        set_xmp_orientation(&mut xmp, 1);
        let text = String::from_utf8(xmp).unwrap();
        assert!(
            text.contains(r#"tiff:Orientation = "1" xmp:Rating="5""#),
            "{text}"
        );
        assert!(
            text.contains("<tiff:Orientation>1</tiff:Orientation>"),
            "{text}"
        );
        // Not an orientation value picos knows: left alone.
        assert!(text.contains(r#"tiff:Orientation="16""#), "{text}");
    }

    /// The EXIF, XMP, and ICC profile in encoded `bytes`, read as picos
    /// reads them when it opens the copy.
    fn read_back(dir: &Path, bytes: &[u8]) -> (Embedded, Option<Vec<u8>>) {
        let path = dir.join("copy");
        std::fs::write(&path, bytes).unwrap();
        let icc = decode_file(&path).unwrap().icc_profile;
        (read_embedded(&path).unwrap(), icc)
    }

    #[test]
    fn copies_carry_the_metadata_upright_and_always_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let icc = rgb_profile("Display P3");
        // EXIF tagged 6 with a thumbnail IFD after IFD0.
        let mut exif = orientation_exif(6);
        let link = exif.len() - 4;
        exif[link..].copy_from_slice(&26_u32.to_le_bytes());
        exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let xmp = br#"<x:xmpmeta><rdf:Description tiff:Orientation="6"/></x:xmpmeta>"#.to_vec();
        let embedded = Embedded {
            exif: Some(exif),
            xmp: Some(xmp),
        };
        let options = |format, keep_metadata| ExportOptions {
            format,
            quality: 90,
            keep_metadata,
        };

        for format in [ExportFormat::Jpeg, ExportFormat::Png, ExportFormat::Webp] {
            let bytes = encode(&ramp(), Some(&icc), &embedded, options(format, true)).unwrap();
            let (copied, profile) = read_back(dir.path(), &bytes);
            assert_eq!(profile.as_ref(), Some(&icc), "{format:?}");
            let exif = copied.exif.unwrap_or_else(|| panic!("{format:?}: no EXIF"));
            assert_eq!(exif_orientation(&exif), Some(1), "{format:?}");
            assert_eq!(
                read_u32(&exif, 8 + 2 + 12, false),
                Some(0),
                "{format:?}: thumbnail kept"
            );
            let xmp = String::from_utf8(copied.xmp.unwrap_or_else(|| panic!("{format:?}: no XMP")));
            assert!(
                xmp.unwrap().contains(r#"tiff:Orientation="1""#),
                "{format:?}"
            );

            let stripped = encode(&ramp(), Some(&icc), &embedded, options(format, false)).unwrap();
            let (copied, profile) = read_back(dir.path(), &stripped);
            assert_eq!(copied, Embedded::default(), "{format:?}");
            assert_eq!(profile.as_ref(), Some(&icc), "{format:?}");
        }

        let tiff = encode(
            &ramp(),
            Some(&icc),
            &embedded,
            options(ExportFormat::Tiff, true),
        )
        .unwrap();
        let (copied, profile) = read_back(dir.path(), &tiff);
        assert_eq!((copied.exif, profile.as_ref()), (None, Some(&icc)));
    }

    #[test]
    fn raw_previews_export_with_the_raws_exif_and_are_never_saved_over() {
        use crate::format::RawFormat;
        use crate::raw::tests::orf;

        for format in [ImageFormat::Jxl, ImageFormat::Raw(RawFormat::Orf)] {
            assert_eq!(ExportFormat::for_saving(format), None, "{format:?}");
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("P1010001.ORF");
        std::fs::write(&path, orf()).unwrap();
        let decoded = decode_file(&path).unwrap();
        let embedded = read_embedded(&path).unwrap();
        let options = ExportOptions {
            format: ExportFormat::Png,
            quality: 90,
            keep_metadata: true,
        };
        let bytes = encode(&decoded.image, None, &embedded, options).unwrap();
        let (copied, _) = read_back(dir.path(), &bytes);
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().dimensions(),
            (36, 24)
        );
        let exif = exif::Reader::new().read_raw(copied.exif.unwrap()).unwrap();
        let make = exif.get_field(exif::Tag::Make, exif::In::PRIMARY).unwrap();
        assert_eq!(
            make.display_value().to_string(),
            "\"OLYMPUS IMAGING CORP.\""
        );
        assert!(
            exif.get_field(exif::Tag::MakerNote, exif::In::PRIMARY)
                .is_none()
        );
    }

    #[test]
    fn jpeg_copies_lay_transparency_over_white() {
        let half = DynamicImage::ImageLumaA8(GrayAlphaImage::from_fn(4, 4, |x, _| {
            LumaA([0, if x < 2 { 0 } else { 255 }])
        }));
        let options = ExportOptions {
            format: ExportFormat::Jpeg,
            quality: 100,
            keep_metadata: false,
        };
        let bytes = encode(&half, None, &Embedded::default(), options).unwrap();
        let copy = image::load_from_memory(&bytes).unwrap();
        // Gray stays gray; clear pixels turn white, opaque ones stay black.
        let copy = copy.as_luma8().expect("a gray JPEG");
        assert!(copy.get_pixel(0, 0).0[0] > 240);
        assert!(copy.get_pixel(3, 0).0[0] < 15);
    }

    #[test]
    fn every_format_takes_every_pixel_layout() {
        let layouts = [
            DynamicImage::ImageLumaA16(image::ImageBuffer::from_pixel(
                3,
                2,
                LumaA([60_000, 30_000]),
            )),
            DynamicImage::ImageRgba32F(image::ImageBuffer::from_pixel(
                3,
                2,
                Rgba([0.5, 0.2, 0.9, 0.5]),
            )),
            DynamicImage::ImageLumaA8(GrayAlphaImage::from_pixel(3, 2, LumaA([9, 200]))),
            ramp(),
        ];
        for image in &layouts {
            for format in [
                ExportFormat::Jpeg,
                ExportFormat::Png,
                ExportFormat::Webp,
                ExportFormat::Tiff,
            ] {
                let options = ExportOptions {
                    format,
                    quality: 80,
                    keep_metadata: true,
                };
                let bytes = encode(image, None, &Embedded::default(), options)
                    .unwrap_or_else(|error| panic!("{format:?} {:?}: {error}", image.color()));
                let copy = image::load_from_memory(&bytes).unwrap();
                assert_eq!(copy.dimensions(), image.dimensions(), "{format:?}");
            }
        }
    }

    #[test]
    fn png_rows_keep_every_sample_and_stop_once_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let icc = rgb_profile("Display P3");
        // 16-bit samples whose two bytes differ, so a byte order mix-up shows.
        let deep = DynamicImage::ImageRgba16(image::ImageBuffer::from_fn(5, 3, |x, y| {
            let value = 0x0102 + 0x1111 * (x + 5 * y) as u16;
            Rgba([value, value ^ 0xF0F0, 0x8001, 0xFF00 | x as u16])
        }));
        let gray = DynamicImage::ImageLumaA16(image::ImageBuffer::from_fn(4, 2, |x, y| {
            LumaA([0x0A0B + 0x0101 * (x + 4 * y) as u16, 0xC0DE])
        }));
        let untouched = AtomicBool::new(false);
        for (image, profile) in [(ramp(), Some(&icc)), (deep, Some(&icc)), (gray, None)] {
            let bytes = encode_png_unless(&image, profile.map(Vec::as_slice), &untouched)
                .unwrap()
                .expect("not cancelled");
            let copy = image::load_from_memory(&bytes).unwrap();
            assert_eq!(copy.color(), image.color());
            assert_eq!(copy.as_bytes(), image.as_bytes(), "{:?}", image.color());
            let (_, read) = read_back(dir.path(), &bytes);
            assert_eq!(read.as_ref(), profile, "{:?}", image.color());
        }

        let cancelled = AtomicBool::new(true);
        assert_eq!(encode_png_unless(&ramp(), None, &cancelled).unwrap(), None);
    }

    #[test]
    fn drop_exif_thumbnail_physically_wipes_jpeg_thumbnail_bytes() {
        // Little-endian TIFF: IFD0 (1 entry: Orientation=1) -> IFD1 (2 entries:
        // JPEGInterchangeFormat + JPEGInterchangeFormatLength) -> fake JPEG thumb.
        let mut exif = Vec::new();
        exif.extend_from_slice(b"II*\0");
        exif.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset = 8
        // IFD0 at 8: 1 entry (12 bytes) + 4-byte next pointer -> ends at 26.
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&ORIENTATION_TAG.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&0u16.to_le_bytes());
        let ifd1_offset = 26u32;
        exif.extend_from_slice(&ifd1_offset.to_le_bytes());
        assert_eq!(exif.len(), ifd1_offset as usize);

        // IFD1 at 26: 2 entries (24 bytes) + 4-byte next pointer (0) -> ends at 56.
        let thumb_offset = 56u32;
        let thumb: &[u8] = b"\xFF\xD8\xFF\xE0SECRET_UNREDACTED_THUMB\xFF\xD9";
        exif.extend_from_slice(&2u16.to_le_bytes());
        // Tag 0x0201: JPEGInterchangeFormat
        exif.extend_from_slice(&0x0201u16.to_le_bytes());
        exif.extend_from_slice(&4u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&thumb_offset.to_le_bytes());
        // Tag 0x0202: JPEGInterchangeFormatLength
        exif.extend_from_slice(&0x0202u16.to_le_bytes());
        exif.extend_from_slice(&4u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&(thumb.len() as u32).to_le_bytes());
        exif.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(exif.len(), thumb_offset as usize);
        exif.extend_from_slice(thumb);

        drop_exif_thumbnail(&mut exif);

        assert_eq!(exif_orientation(&exif), Some(1));
        assert_eq!(read_u32(&exif, 22, false), Some(0));
        assert!(!exif.windows(2).any(|w| w == [0xFF, 0xD8]));
        assert!(!exif.windows(6).any(|w| w == b"SECRET"));
        assert_eq!(exif.len(), 26, "trailing IFD1 + thumbnail truncated");
    }

    #[test]
    fn set_exif_orientation_does_not_panic_on_truncated_exif() {
        // 18-byte and 19-byte truncated EXIF where IFD0 entry's value slot is missing/partial.
        let mut base = Vec::new();
        base.extend_from_slice(b"II*\0");
        base.extend_from_slice(&8u32.to_le_bytes()); // IFD0 at 8
        base.extend_from_slice(&1u16.to_le_bytes()); // 1 entry
        base.extend_from_slice(&ORIENTATION_TAG.to_le_bytes()); // 10..12
        base.extend_from_slice(&3u16.to_le_bytes()); // SHORT: 12..14
        base.extend_from_slice(&1u32.to_le_bytes()); // count=1: 14..18
        assert_eq!(base.len(), 18);

        let mut exif18 = base.clone();
        assert!(!set_exif_orientation(&mut exif18, 1));

        let mut exif19 = base;
        exif19.push(6);
        assert_eq!(exif19.len(), 19);
        assert!(!set_exif_orientation(&mut exif19, 1));
    }

    #[test]
    fn encode_jpeg_omits_oversized_exif_instead_of_corrupting() {
        let mut big_exif = orientation_exif(1);
        big_exif.resize(70_000, 0x55);
        let embedded = Embedded {
            exif: Some(big_exif),
            xmp: None,
        };
        let bytes = encode(
            &ramp(),
            None,
            &embedded,
            ExportOptions {
                format: ExportFormat::Jpeg,
                quality: 85,
                keep_metadata: true,
            },
        )
        .unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.dimensions(), ramp().dimensions());
    }

    #[test]
    fn webp_with_xmp_and_exif_sets_vp8x_xmp_flag() {
        let embedded = Embedded {
            exif: Some(orientation_exif(1)),
            xmp: Some(b"<x:xmpmeta/>".to_vec()),
        };
        let bytes = encode(
            &ramp(),
            None,
            &embedded,
            ExportOptions {
                format: ExportFormat::Webp,
                quality: 90,
                keep_metadata: true,
            },
        )
        .unwrap();
        let webp = WebP::from_bytes(Bytes::from(bytes)).unwrap();
        let vp8x = webp
            .chunks()
            .iter()
            .find(|chunk| chunk.id() == *b"VP8X")
            .expect("VP8X chunk must exist");
        let RiffContent::Data(data) = vp8x.content() else {
            panic!("VP8X must be a data chunk");
        };
        assert_ne!(data[0] & 0x04, 0, "VP8X XMP flag bit must be set");
        assert_ne!(data[0] & 0x08, 0, "VP8X EXIF flag bit must be set");
    }

    #[test]
    fn grayscale_export_drops_rgb_icc_profile() {
        let mut rgb_profile = vec![0u8; 32];
        rgb_profile[16..20].copy_from_slice(b"RGB ");
        let gray = DynamicImage::ImageLuma8(image::GrayImage::from_pixel(4, 4, image::Luma([128])));
        let bytes = encode(
            &gray,
            Some(&rgb_profile),
            &Embedded::default(),
            ExportOptions {
                format: ExportFormat::Png,
                quality: 90,
                keep_metadata: false,
            },
        )
        .unwrap();
        use img_parts::ImageICC;
        let png = Png::from_bytes(Bytes::from(bytes)).unwrap();
        assert!(
            png.icc_profile().is_none(),
            "RGB ICC must not be embedded in grayscale PNG"
        );
    }
}
