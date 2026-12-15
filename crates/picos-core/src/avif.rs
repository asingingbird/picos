//! AVIF still images, parsed with `avif-parse` and decoded with
//! `avif-decode` (rav1d). Neither reads the item properties that rotate,
//! mirror, or describe the color of the image, so this module reads the
//! primary item's `ispe`, `irot`, `imir`, and `colr` properties itself
//! (ISO/IEC 23008-12 § 6.5, ISO/IEC 14496-12 § 4.2).

use std::io::{self, Read};

use avif_decode::Image;
use image::error::{DecodingError, ImageFormatHint, UnsupportedError, UnsupportedErrorKind};
use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageError, Pixel};

use crate::{Error, Result};

/// What the container and the AV1 sequence header say about an AVIF file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    /// Stored width, before `orientation` is applied.
    pub width: u32,
    /// Stored height, before `orientation` is applied.
    pub height: u32,
    pub orientation: Orientation,
    /// Bits per channel: 8, 10, or 12.
    pub bit_depth: u8,
    pub monochrome: bool,
    pub alpha: bool,
}

/// Maximum AVIF input file size read into memory (256 MiB).
const MAX_AVIF_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum decoded pixel buffer budget (512 MiB, matching `image::Limits::default()`).
const MAX_DECODE_BYTES: u64 = 512 * 1024 * 1024;

/// Reads an AVIF file into memory, refusing files over [`MAX_AVIF_FILE_BYTES`].
pub(crate) fn read_all(reader: impl Read) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    reader
        .take(MAX_AVIF_FILE_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_AVIF_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "AVIF file exceeds maximum supported size",
        ));
    }
    Ok(data)
}

/// Parses the AVIF file `data` without decoding its pixels. Fails for
/// files `avif-decode` cannot decode, such as image grids and sequences.
pub(crate) fn read_header(data: &[u8]) -> Result<Header> {
    let avif = avif_parse::read_avif(&mut &data[..]).map_err(parse_error)?;
    let av1 = avif.primary_item_metadata().map_err(parse_error)?;
    let properties = Properties::of_primary_item(data);
    let (width, height) = properties
        .size
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((av1.max_frame_width.get(), av1.max_frame_height.get()));
    Ok(Header {
        width,
        height,
        orientation: properties.orientation,
        bit_depth: av1.bit_depth,
        monochrome: av1.monochrome,
        alpha: avif.alpha_item.is_some(),
    })
}

/// Rejects an AVIF frame whose decoded RGBA/RGB/Gray pixel buffer would exceed
/// [`MAX_DECODE_BYTES`].
fn check_decode_budget(
    width: u32,
    height: u32,
    bit_depth: u8,
    monochrome: bool,
    alpha: bool,
) -> Result<()> {
    let channels = (if monochrome { 1u64 } else { 3u64 }) + u64::from(alpha);
    let bytes_per_sample = if bit_depth > 8 { 2u64 } else { 1u64 };
    let total = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|px| px.checked_mul(channels))
        .and_then(|s| s.checked_mul(bytes_per_sample));
    if total.is_none_or(|bytes| bytes > MAX_DECODE_BYTES) {
        return Err(decoding("the image is too large"));
    }
    Ok(())
}

/// Decodes the AVIF file `data` with its rotation and mirroring applied.
pub(crate) fn decode(data: &[u8]) -> Result<DynamicImage> {
    // Parse container and AV1 sequence headers first and enforce the decode
    // memory cap before handing the bitstream to `rav1d` (whose
    // `frame_size_limit` defaults to 0 / unlimited).
    let avif = avif_parse::read_avif(&mut &data[..]).map_err(parse_error)?;
    let av1 = avif.primary_item_metadata().map_err(parse_error)?;
    let has_alpha = avif.alpha_item.is_some();
    check_decode_budget(
        av1.max_frame_width.get(),
        av1.max_frame_height.get(),
        av1.bit_depth,
        av1.monochrome,
        has_alpha,
    )?;
    if let Ok(Some(alpha_meta)) = avif.alpha_item_metadata() {
        check_decode_budget(
            alpha_meta.max_frame_width.get(),
            alpha_meta.max_frame_height.get(),
            alpha_meta.bit_depth,
            true,
            false,
        )?;
    }
    let properties = Properties::of_primary_item(data);
    if let Some((w, h)) = properties.size.filter(|&(w, h)| w > 0 && h > 0) {
        check_decode_budget(w, h, av1.bit_depth, av1.monochrome, has_alpha)?;
    }

    let decoded = avif_decode::Decoder::from_avif(data)
        .and_then(avif_decode::Decoder::to_image)
        .map_err(decode_error)?;
    let mut image = match decoded {
        Image::Rgb8(image) => DynamicImage::ImageRgb8(buffer(image.into_contiguous_buf())?),
        Image::Rgb16(image) => DynamicImage::ImageRgb16(buffer(image.into_contiguous_buf())?),
        Image::Rgba8(image) => DynamicImage::ImageRgba8(buffer(image.into_contiguous_buf())?),
        Image::Rgba16(image) => DynamicImage::ImageRgba16(buffer(image.into_contiguous_buf())?),
        Image::Gray8(image) => DynamicImage::ImageLuma8(buffer(image.into_contiguous_buf())?),
        Image::Gray16(image) => DynamicImage::ImageLuma16(buffer(image.into_contiguous_buf())?),
    };
    image.apply_orientation(properties.orientation);
    Ok(image)
}

/// The ICC profile in the `colr` property of the AVIF file `data`.
pub(crate) fn icc_profile(data: &[u8]) -> Option<&[u8]> {
    Properties::of_primary_item(data).icc_profile
}

/// The pixels `avif-decode` returns, reinterpreted without a copy as an
/// image buffer of the same layout.
fn buffer<T: bytemuck::Pod, P: Pixel>(
    (pixels, width, height): (Vec<T>, usize, usize),
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>>
where
    P::Subpixel: bytemuck::Pod,
{
    let samples = bytemuck::allocation::try_cast_vec(pixels).map_err(|_| layout_error())?;
    let width = u32::try_from(width).map_err(|_| layout_error())?;
    let height = u32::try_from(height).map_err(|_| layout_error())?;
    ImageBuffer::from_raw(width, height, samples).ok_or_else(layout_error)
}

fn layout_error() -> Error {
    decoding("decoded pixels do not match the image size")
}

fn decoding(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Exact(image::ImageFormat::Avif),
        message,
    )))
}

fn unsupported(feature: &str) -> Error {
    Error::Decode(ImageError::Unsupported(
        UnsupportedError::from_format_and_kind(
            ImageFormatHint::Exact(image::ImageFormat::Avif),
            UnsupportedErrorKind::GenericFeature(feature.to_owned()),
        ),
    ))
}

fn parse_error(error: avif_parse::Error) -> Error {
    match error {
        avif_parse::Error::Io(error) => Error::Io(error),
        avif_parse::Error::Unsupported(feature) => unsupported(feature),
        error => decoding(error.to_string()),
    }
}

fn decode_error(error: avif_decode::Error) -> Error {
    match error {
        avif_decode::Error::Io(error) => Error::Io(error),
        avif_decode::Error::Avif(error) => parse_error(error),
        avif_decode::Error::Unsupported(feature) => unsupported(feature),
        error => decoding(error.to_string()),
    }
}

/// The primary item properties `avif-parse` does not report, which HEIF
/// files (`heif.rs`) share. Properties that are missing or malformed keep
/// their defaults.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Properties<'a> {
    /// `ispe`: the image's width and height.
    pub size: Option<(u32, u32)>,
    /// `clap`: the width and height the clean aperture crops the image to,
    /// as stored (before `orientation`). `avif-decode` does not crop, so
    /// AVIF ignores it.
    pub cropped: Option<(u32, u32)>,
    /// `irot` and `imir`, combined in the order the file lists them.
    pub orientation: Orientation,
    /// `colr` of type `prof` or `rICC`.
    pub icc_profile: Option<&'a [u8]>,
    /// `pixi`: channels and the bits of the first one.
    pub channels: Option<(u8, u8)>,
}

impl<'a> Properties<'a> {
    pub(crate) fn of_primary_item(file: &'a [u8]) -> Self {
        let mut size = None;
        let mut cropped = None;
        let mut transform = Transform::default();
        let mut icc_profile = None;
        let mut channels = None;
        for property in primary_item_properties(file).unwrap_or_default() {
            let body = property.body;
            match &property.kind {
                // A full box: version and flags, then width and height.
                b"ispe" => size = be_u32(body, 4).zip(be_u32(body, 8)),
                // Width and height as fractions, then the offset of the
                // aperture's center (ISO/IEC 14496-12 § 12.1.4). After a
                // quarter turn they measure the turned image.
                b"clap" => {
                    if let Some((width, height)) = fraction(body, 0).zip(fraction(body, 8)) {
                        cropped = Some(if transform.clockwise % 2 == 1 {
                            (height, width)
                        } else {
                            (width, height)
                        });
                    }
                }
                // Quarter turns anticlockwise.
                b"irot" => {
                    if let Some(angle) = body.first() {
                        transform.rotate_clockwise(4 - angle % 4);
                    }
                }
                // Axis 0 swaps top and bottom, axis 1 left and right
                // (ISO/IEC 23008-12:2022 § 6.5.12; EXIF orientation 4 and
                // 2). libheif shows axis 1 as a left-right swap too.
                b"imir" => {
                    if let Some(axis) = body.first() {
                        transform.mirror(axis & 1 == 0);
                    }
                }
                b"colr" => {
                    if let Some((b"prof" | b"rICC", profile)) = body.split_first_chunk::<4>() {
                        icc_profile = Some(profile);
                    }
                }
                // A full box, then the channel count and each one's bits.
                b"pixi" => channels = body.get(4).zip(body.get(5)).map(|(&n, &bits)| (n, bits)),
                _ => {}
            }
        }
        Self {
            size,
            cropped,
            orientation: transform.orientation(),
            icc_profile,
            channels,
        }
    }
}

/// The fraction of two big-endian `u32`s at `at` in `body`, rounded, if
/// it is a size: at least 1 and not past `u32::MAX`.
fn fraction(body: &[u8], at: usize) -> Option<u32> {
    let numerator = u64::from(be_u32(body, at)?);
    let denominator = u64::from(be_u32(body, at + 4)?);
    let value = (numerator + denominator / 2).checked_div(denominator)?;
    u32::try_from(value).ok().filter(|&value| value > 0)
}

/// Quarter turns clockwise followed by an optional left-right flip; every
/// combination of `irot` and `imir` reduces to one of these.
#[derive(Debug, Default, Clone, Copy)]
struct Transform {
    clockwise: u8,
    flipped: bool,
}

impl Transform {
    fn rotate_clockwise(&mut self, quarter_turns: u8) {
        // A rotation after a flip equals the opposite rotation before it.
        let turns = if self.flipped {
            4 - quarter_turns % 4
        } else {
            quarter_turns
        };
        self.clockwise = (self.clockwise + turns) % 4;
    }

    /// Swaps left and right, or top and bottom when `top_to_bottom`, which
    /// is a half turn followed by a left-right flip.
    fn mirror(&mut self, top_to_bottom: bool) {
        if top_to_bottom {
            self.rotate_clockwise(2);
        }
        self.flipped = !self.flipped;
    }

    fn orientation(self) -> Orientation {
        match (self.clockwise, self.flipped) {
            (0, false) => Orientation::NoTransforms,
            (1, false) => Orientation::Rotate90,
            (2, false) => Orientation::Rotate180,
            (_, false) => Orientation::Rotate270,
            (0, true) => Orientation::FlipHorizontal,
            (1, true) => Orientation::Rotate90FlipH,
            (2, true) => Orientation::FlipVertical,
            (_, true) => Orientation::Rotate270FlipH,
        }
    }
}

/// One ISOBMFF box: its four-character type and its payload.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Atom<'a> {
    pub kind: [u8; 4],
    pub body: &'a [u8],
}

/// The boxes that follow one another in `data`, up to the first one that
/// does not fit.
pub(crate) fn boxes(data: &[u8]) -> impl Iterator<Item = Atom<'_>> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let kind = rest.get(4..8)?.try_into().ok()?;
        let (header, size) = match be_u32(rest, 0)? {
            0 => (8, rest.len()),
            1 => (16, usize::try_from(be_u64(rest, 8)?).ok()?),
            size => (8, usize::try_from(size).ok()?),
        };
        let body = rest.get(header..size)?;
        rest = &rest[size..];
        Some(Atom { kind, body })
    })
}

pub(crate) fn find<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|atom| &atom.kind == kind)
        .map(|atom| atom.body)
}

/// The properties (`ipco` entries) the `ipma` box associates with the
/// primary item (`pitm`), in the order it lists them.
pub(crate) fn primary_item_properties(file: &[u8]) -> Option<Vec<Atom<'_>>> {
    // `meta` and `pitm` are full boxes: version and flags first.
    let meta = find(file, b"meta")?.get(4..)?;
    let pitm = find(meta, b"pitm")?;
    let primary = match pitm.first()? {
        0 => u32::from(be_u16(pitm, 4)?),
        _ => be_u32(pitm, 4)?,
    };
    item_properties(file, primary)
}

/// The properties the `ipma` box associates with the item `item`, in the
/// order it lists them.
pub(crate) fn item_properties(file: &[u8], item: u32) -> Option<Vec<Atom<'_>>> {
    // `meta` and `ipma` are full boxes: version and flags first.
    let meta = find(file, b"meta")?.get(4..)?;
    let iprp = find(meta, b"iprp")?;
    let container: Vec<Atom<'_>> = boxes(find(iprp, b"ipco")?).collect();
    let ipma = find(iprp, b"ipma")?;
    let wide_ids = *ipma.first()? >= 1;
    let index_size = if ipma.get(3)? & 1 == 1 { 2 } else { 1 };

    let mut at = 8;
    for _ in 0..be_u32(ipma, 4)? {
        let id = if wide_ids {
            at += 4;
            be_u32(ipma, at - 4)?
        } else {
            at += 2;
            u32::from(be_u16(ipma, at - 2)?)
        };
        let count = usize::from(*ipma.get(at)?);
        let associations = ipma.get(at + 1..at + 1 + count * index_size)?;
        at += 1 + count * index_size;
        if id != item {
            continue;
        }
        let properties = associations
            .chunks_exact(index_size)
            .filter_map(|association| {
                // The top bit marks essential properties; the rest is a
                // one-based index into `ipco`, 0 meaning none.
                let index = match association {
                    [high, low] => usize::from(u16::from_be_bytes([high & 0x7F, *low])),
                    [index] => usize::from(index & 0x7F),
                    _ => 0,
                };
                container.get(index.checked_sub(1)?).copied()
            })
            .collect();
        return Some(properties);
    }
    None
}

pub(crate) fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

pub(crate) fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use image::{GenericImageView, RgbImage};

    use super::*;

    // Fixtures made once with ImageMagick 7.1.2-21 (libheif 1.21.2). The
    // quadrant images are 64 × 48: red top-left, lime bottom-right, blue
    // elsewhere; libheif writes the requested orientation as `irot`/`imir`:
    //
    //   magick -size 64x48 xc:blue -fill red -draw "rectangle 0,0 31,23" \
    //     -fill lime -draw "rectangle 32,24 63,47" -alpha off \
    //     -orient TopLeft|TopRight|RightBottom -quality 70 out.avif
    //   magick -size 32x32 xc:none -fill "rgba(255,0,0,1)" \
    //     -draw "circle 16,16 16,6" -quality 70 alpha.avif
    pub(crate) const QUADRANTS: &[u8] = include_bytes!("../fixtures/quadrants.avif");
    pub(crate) const MIRRORED: &[u8] = include_bytes!("../fixtures/quadrants-mirrored.avif");
    pub(crate) const TRANSVERSE: &[u8] = include_bytes!("../fixtures/quadrants-transverse.avif");
    pub(crate) const ALPHA: &[u8] = include_bytes!("../fixtures/alpha.avif");

    /// The dominant channel of a pixel: 'r', 'g', or 'b'.
    fn hue(image: &DynamicImage, x: u32, y: u32) -> char {
        let [r, g, b, _] = image.get_pixel(x, y).0;
        if r > 200 && g < 60 && b < 60 {
            'r'
        } else if g > 200 && r < 60 && b < 60 {
            'g'
        } else if b > 200 && r < 60 && g < 60 {
            'b'
        } else {
            '?'
        }
    }

    /// Top-left, top-right, bottom-left, and bottom-right hues.
    fn corners(image: &DynamicImage) -> String {
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .into_iter()
            .map(|(x, y)| hue(image, x, y))
            .collect()
    }

    #[test]
    fn reads_the_header_without_decoding() {
        let header = read_header(QUADRANTS).unwrap();
        assert_eq!(
            header,
            Header {
                width: 64,
                height: 48,
                orientation: Orientation::NoTransforms,
                // ImageMagick's Q16 build writes 12-bit AVIF.
                bit_depth: 12,
                monochrome: false,
                alpha: false,
            }
        );
        assert_eq!(
            read_header(MIRRORED).unwrap().orientation,
            Orientation::FlipHorizontal
        );
        let transverse = read_header(TRANSVERSE).unwrap();
        assert_eq!((transverse.width, transverse.height), (64, 48));
        assert_eq!(transverse.orientation, Orientation::Rotate270FlipH);
        assert!(read_header(ALPHA).unwrap().alpha);
    }

    #[test]
    fn decodes_with_the_orientation_libheif_shows() {
        // Corners as `magick file.avif` (libheif) decodes them.
        let plain = decode(QUADRANTS).unwrap();
        assert_eq!(plain.dimensions(), (64, 48));
        assert_eq!(corners(&plain), "rbbg");

        let mirrored = decode(MIRRORED).unwrap();
        assert_eq!(mirrored.dimensions(), (64, 48));
        assert_eq!(corners(&mirrored), "brgb");

        let transverse = decode(TRANSVERSE).unwrap();
        assert_eq!(transverse.dimensions(), (48, 64));
        assert_eq!(corners(&transverse), "gbbr");
    }

    #[test]
    fn decodes_alpha() {
        let image = decode(ALPHA).unwrap();
        assert!(image.color().has_alpha());
        assert!(image.get_pixel(0, 0)[3] < 8);
        let center = image.get_pixel(16, 16);
        assert!(center[3] > 247 && hue(&image, 16, 16) == 'r', "{center:?}");
    }

    #[test]
    fn damaged_files_are_errors() {
        let truncated = [&QUADRANTS[..QUADRANTS.len() / 2], &QUADRANTS[..40]];
        for data in truncated.into_iter().chain([&b"\0\0\0\x0cftypavif"[..]]) {
            assert!(read_header(data).is_err());
            assert!(decode(data).is_err());
        }
    }

    /// An ISOBMFF box.
    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    /// A file whose `meta` box lists `properties`, associates item 2 with
    /// none of them and the primary item 1 with `indices` (one-based, the
    /// top bit marking essential ones).
    fn with_properties(properties: &[Vec<u8>], indices: &[u8]) -> Vec<u8> {
        let mut ipma = vec![0, 0, 0, 0, 0, 0, 0, 2]; // version 0, two entries
        ipma.extend_from_slice(&[0, 2, 1, 1]); // item 2: one property
        ipma.extend_from_slice(&[0, 1, u8::try_from(indices.len()).unwrap()]);
        ipma.extend_from_slice(indices);
        let mut iprp = atom(b"ipco", &properties.concat());
        iprp.extend(atom(b"ipma", &ipma));

        let mut meta = vec![0; 4]; // version and flags
        meta.extend(atom(b"hdlr", &[0; 24]));
        meta.extend(atom(b"pitm", &[0, 0, 0, 0, 0, 1]));
        meta.extend(atom(b"iprp", &iprp));
        let mut file = atom(b"ftyp", b"avif\0\0\0\0mif1avif");
        file.extend(atom(b"meta", &meta));
        file
    }

    #[test]
    fn reads_the_primary_item_properties() {
        let ispe = atom(b"ispe", &[0, 0, 0, 0, 0, 0, 0, 30, 0, 0, 0, 20]);
        let irot = atom(b"irot", &[1]); // a quarter turn anticlockwise
        let imir = atom(b"imir", &[0]); // top and bottom swap
        let mut colr = b"prof".to_vec();
        colr.extend_from_slice(b"ICC bytes");
        let colr = atom(b"colr", &colr);

        let file = with_properties(&[ispe, irot, imir, colr], &[0x81, 2, 3, 0, 4, 9]);
        let properties = Properties::of_primary_item(&file);
        assert_eq!(properties.size, Some((30, 20)));
        // Turning anticlockwise and then flipping top and bottom equals
        // turning clockwise and then flipping left and right.
        assert_eq!(properties.orientation, Orientation::Rotate90FlipH);
        assert_eq!(properties.icc_profile, Some(&b"ICC bytes"[..]));

        let nclx = atom(b"colr", b"nclx\0\x01\0\x0d\0\x06\x80");
        let file = with_properties(&[nclx], &[1]);
        assert_eq!(
            Properties::of_primary_item(&file),
            Properties {
                size: None,
                cropped: None,
                orientation: Orientation::NoTransforms,
                icc_profile: None,
                channels: None,
            }
        );
        assert_eq!(Properties::of_primary_item(b"").size, None);
    }

    #[test]
    fn reads_the_crop_as_stored() {
        let ispe = atom(b"ispe", &[0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0, 64]);
        let irot = atom(b"irot", &[1]);
        let pixi = atom(b"pixi", &[0, 0, 0, 0, 3, 10, 10, 10]);
        // 64 × 48 (as 128/2 × 48/1), centered on the image's top.
        let mut clap = Vec::new();
        for value in [128u32, 2, 48, 1, 0, 1, (-8i32).cast_unsigned(), 1] {
            clap.extend(value.to_be_bytes());
        }
        let clap = atom(b"clap", &clap);
        let file = with_properties(
            &[ispe.clone(), clap.clone(), irot.clone(), pixi],
            &[1, 2, 3, 4],
        );
        let properties = Properties::of_primary_item(&file);
        assert_eq!(properties.cropped, Some((64, 48)));
        assert_eq!(properties.channels, Some((3, 10)));
        // Turned first, the crop measures the turned image.
        let file = with_properties(&[ispe, irot, clap], &[1, 2, 3]);
        assert_eq!(Properties::of_primary_item(&file).cropped, Some((48, 64)));
    }

    #[test]
    fn transforms_compose_like_the_operations_they_stand_for() {
        #[derive(Clone, Copy, Debug)]
        enum Step {
            /// `irot`: quarter turns anticlockwise.
            Rotate(u8),
            /// `imir`: axis 0 swaps top and bottom, 1 left and right.
            Mirror(u8),
        }
        let steps = [
            Step::Rotate(1),
            Step::Rotate(2),
            Step::Rotate(3),
            Step::Mirror(0),
            Step::Mirror(1),
        ];
        let start = DynamicImage::ImageRgb8(RgbImage::from_fn(3, 2, |x, y| {
            image::Rgb([x as u8, y as u8, 0])
        }));
        for first in steps {
            for second in steps {
                let mut transform = Transform::default();
                let mut expected = start.clone();
                for step in [first, second] {
                    match step {
                        Step::Rotate(turns) => {
                            transform.rotate_clockwise(4 - turns);
                            for _ in 0..turns {
                                expected = expected.rotate270();
                            }
                        }
                        Step::Mirror(axis) => {
                            transform.mirror(axis == 0);
                            expected = if axis == 0 {
                                expected.flipv()
                            } else {
                                expected.fliph()
                            };
                        }
                    }
                }
                let mut actual = start.clone();
                actual.apply_orientation(transform.orientation());
                assert_eq!(actual, expected, "{first:?} then {second:?}");
            }
        }
    }

    #[test]
    fn decode_budget_rejects_oversized_avif_frames() {
        // 20,000 × 20,000 × 3 = 1.2 GB > 512 MiB cap.
        assert!(check_decode_budget(20_000, 20_000, 8, false, false).is_err());
        // 12-bit RGBA 10,000 × 10,000 × 4 × 2 = 800 MB > 512 MiB cap.
        assert!(check_decode_budget(10_000, 10_000, 12, false, true).is_err());
        // Arithmetic overflow rejected.
        assert!(check_decode_budget(u32::MAX, u32::MAX, 12, false, true).is_err());
        // Reasonable 4K 10-bit RGB (~50 MB) allowed.
        assert!(check_decode_budget(3840, 2160, 10, false, false).is_ok());
    }
}
