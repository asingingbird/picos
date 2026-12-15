//! HEIF files, HEIC among them (ISO/IEC 23008-12). picos reads the
//! container itself: the primary picture's size, crop, rotation,
//! mirroring, ICC profile, and compression, through the item properties
//! AVIF shares (`avif::Properties`). The pixels come from the operating
//! system's decoder (`picos-oscodec`, DESIGN.md §6.1), except AV1 ones,
//! which `avif-decode` decodes as it does AVIF files: WIC turns their YCbCr
//! into RGB with the wrong matrix, and AV1 needs no codec the user installs
//! that way. WIC does the same to most 8-bit HEVC pictures coded with the
//! BT.601 matrix, which picos undoes (`undo_bt709`).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageError, Pixel};
use picos_oscodec::{Codec, Pixels};
use rayon::prelude::*;

use crate::avif::{self, Atom, Properties, be_u16, be_u32, boxes, find};
use crate::{Error, Result, hevc, icc};

/// How the primary picture is compressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Coding {
    Hevc,
    Av1,
    /// JPEG, uncompressed, or anything else the system's decoder may know.
    Other,
}

/// What the container says about an HEIF file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    /// Stored width, after the crop and before `orientation` is applied.
    pub width: u32,
    /// Stored height, after the crop and before `orientation` is applied.
    pub height: u32,
    pub orientation: Orientation,
    pub coding: Coding,
    /// Bits per channel, 8 unless the file says otherwise.
    pub bit_depth: u8,
    pub monochrome: bool,
    pub alpha: bool,
}

/// The largest `meta` box picos reads. An iPhone's is tens of kilobytes;
/// pictures and EXIF data live in `mdat`, which picos skips.
const MAX_HEAD: u64 = 16 << 20;

/// Reads the `ftyp` and `meta` boxes at the top of the HEIF file `reader`
/// holds, skipping the media data between them: everything picos reads of
/// the container itself. A box cut short ends the head where it stops.
pub(crate) fn read_head(reader: &mut (impl Read + Seek)) -> Result<Vec<u8>> {
    reader.rewind()?;
    let mut head = Vec::new();
    loop {
        let mut header = [0u8; 8];
        match reader.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.into()),
        }
        let kind: [u8; 4] = [header[4], header[5], header[6], header[7]];
        let (header_size, size) =
            match u32::from_be_bytes([header[0], header[1], header[2], header[3]]) {
                // To the end of the file.
                0 => (8, None),
                1 => {
                    let mut large = [0u8; 8];
                    reader.read_exact(&mut large)?;
                    (16, Some(u64::from_be_bytes(large)))
                }
                size => (8, Some(u64::from(size))),
            };
        let body = match size {
            Some(size) => size
                .checked_sub(header_size)
                .ok_or_else(|| damaged("a box is too small"))?,
            None => u64::MAX,
        };
        if kind != *b"ftyp" && kind != *b"meta" {
            match i64::try_from(body) {
                Ok(body) if size.is_some() => reader.seek(SeekFrom::Current(body))?,
                _ => break,
            };
            continue;
        }
        let mut contents = Vec::new();
        reader
            .by_ref()
            .take(body.min(MAX_HEAD + 1))
            .read_to_end(&mut contents)?;
        if contents.len() as u64 > MAX_HEAD {
            return Err(damaged("the metadata box is too large"));
        }
        // Kept with a plain 32-bit size, which `avif::boxes` reads.
        let length = u32::try_from(contents.len() + 8).map_err(|_| damaged("box too large"))?;
        head.extend_from_slice(&length.to_be_bytes());
        head.extend_from_slice(&kind);
        head.append(&mut contents);
        if kind == *b"meta" {
            break;
        }
    }
    Ok(head)
}

/// Reads what [`read_head`] returned without decoding any pixels.
pub(crate) fn read_header(head: &[u8]) -> Result<Header> {
    let properties = Properties::of_primary_item(head);
    let size = properties
        .size
        .ok_or_else(|| damaged("the primary picture has no size"))?;
    let (width, height) = match properties.cropped {
        Some((width, height)) => (width.min(size.0), height.min(size.1)),
        None => size,
    };
    let coding = coding(head).ok_or_else(|| damaged("no primary picture"))?;
    let (channels, bit_depth) = properties.channels.unwrap_or((3, 8));
    Ok(Header {
        width,
        height,
        orientation: properties.orientation,
        coding,
        bit_depth,
        monochrome: channels == 1,
        alpha: has_alpha(head),
    })
}

/// The ICC profile in the primary picture's `colr` property.
pub(crate) fn icc_profile(head: &[u8]) -> Option<&[u8]> {
    Properties::of_primary_item(head).icc_profile
}

/// Fails with [`Error::CodecMissing`] when this system cannot decode the
/// pictures `header` describes, so that opening the file says what to
/// install rather than failing at its pixels.
pub(crate) fn check_decoder(header: &Header) -> Result<()> {
    match header.coding {
        Coding::Av1 => Ok(()),
        Coding::Hevc => Ok(picos_oscodec::check(Codec::Hevc)?),
        Coding::Other => Ok(picos_oscodec::check(Codec::Other)?),
    }
}

/// Decodes the HEIF file at `path`, which `reader` holds, upright, with
/// the ICC profile that describes its pixels.
pub(crate) fn decode(
    path: &Path,
    mut reader: BufReader<File>,
) -> Result<(DynamicImage, Option<Vec<u8>>)> {
    let head = read_head(&mut reader)?;
    let header = read_header(&head)?;
    let codec = match header.coding {
        Coding::Av1 => {
            reader.rewind()?;
            let mut data = avif::read_all(reader)?;
            // `avif-parse` opens only files whose major brand is AVIF's
            // own; an AV1 HEIF file is AVIF in everything else.
            if let Some(major) = data.get_mut(8..12) {
                major.copy_from_slice(b"avif");
            }
            let profile = rgb_profile(avif::icc_profile(&data));
            return Ok((avif::decode(&data)?, profile));
        }
        Coding::Hevc => Codec::Hevc,
        Coding::Other => Codec::Other,
    };
    decode_with_system(path, codec, &head)
}

/// Decodes the HEIF file at `path`, whose container `head` holds, with the
/// system's decoder.
fn decode_with_system(
    path: &Path,
    codec: Codec,
    head: &[u8],
) -> Result<(DynamicImage, Option<Vec<u8>>)> {
    let picos_oscodec::Image {
        width,
        height,
        mut pixels,
        icc_profile,
        orientation,
    } = picos_oscodec::decode(path, codec)?;
    if codec == Codec::Hevc {
        undo_bt709(head, &mut pixels);
    }
    let mut image = match pixels {
        Pixels::Rgb8(samples) => DynamicImage::ImageRgb8(buffer(width, height, samples)?),
        Pixels::Rgba8(samples) => DynamicImage::ImageRgba8(buffer(width, height, samples)?),
        Pixels::Rgb16(samples) => DynamicImage::ImageRgb16(buffer(width, height, samples)?),
        Pixels::Rgba16(samples) => DynamicImage::ImageRgba16(buffer(width, height, samples)?),
    };
    // The decoder applies the container's rotation and mirroring itself,
    // or says what is left (ImageIO): applied once either way, and never
    // the EXIF orientation, which HEIF readers ignore.
    image.apply_orientation(
        Orientation::from_exif(orientation).unwrap_or(Orientation::NoTransforms),
    );
    let profile = icc_profile
        .filter(|profile| icc::describes_rgb(profile))
        .or_else(|| rgb_profile(self::icc_profile(head)));
    Ok((image, profile))
}

/// Luma coefficients (Kr, Kb) of the BT.709 YCbCr matrix (H.273 § 8.3).
const BT709: (f64, f64) = (0.2126, 0.0722);
/// Luma coefficients of the BT.601 matrix, which BT.470 System B/G shares.
const BT601: (f64, f64) = (0.299, 0.114);

/// Pixels the correction works through at a time, one band per task.
const BAND: usize = 16_384;

/// WIC turns 8-bit HEVC pictures coded with the BT.601 matrix into RGB
/// with the BT.709 one for most color descriptions (DESIGN.md §6.1). This
/// turns such pixels back into what BT.601 gives, which restores every
/// color WIC did not clip. The matrix is the `nclx`
/// property's, else the one the bitstream's VUI names; pictures that name
/// none, deeper ones (which WIC converts right), and other systems'
/// decoders are left alone.
fn undo_bt709(head: &[u8], pixels: &mut Pixels) {
    let (samples, channels) = match pixels {
        Pixels::Rgb8(samples) => (samples, 3),
        Pixels::Rgba8(samples) => (samples, 4),
        Pixels::Rgb16(_) | Pixels::Rgba16(_) => return,
    };
    let properties = avif::primary_item_properties(head).unwrap_or_default();
    let colr: Vec<&[u8]> = properties
        .iter()
        .filter(|property| property.kind == *b"colr")
        .map(|property| property.body)
        .collect();
    let Some(sps) = hevc_configuration(head, &properties).and_then(hevc::sps) else {
        return;
    };
    // The type, then primaries, transfer, and matrix, 16 bits each.
    let nclx_matrix = colr
        .iter()
        .find_map(|payload| match payload.split_first_chunk::<4>() {
            Some((b"nclx", rest)) => be_u16(rest, 4),
            _ => None,
        });
    let matrix = nclx_matrix.or(sps.color.map(|color| u16::from(color.matrix)));
    // BT.470 System B/G (5) and BT.601 (6) share their coefficients. The
    // system's decoder is asked last: the first time, it decodes a probe.
    if sps.bit_depth == 8
        && matches!(matrix, Some(5 | 6))
        && picos_oscodec::uses_bt709_for_bt601(&colr)
    {
        convert_rgb(samples, channels, rgb_correction(BT709, BT601));
    }
}

/// The `hvcC` payload of the primary picture, or of the first picture a
/// grid or overlay of pictures is made of.
fn hevc_configuration<'a>(head: &'a [u8], primary: &[Atom<'a>]) -> Option<&'a [u8]> {
    fn configuration<'a>(properties: &[Atom<'a>]) -> Option<&'a [u8]> {
        properties
            .iter()
            .find(|property| property.kind == *b"hvcC")
            .map(|property| property.body)
    }
    configuration(primary).or_else(|| {
        let meta = find(head, b"meta")?.get(4..)?;
        let tile = first_tile(meta, primary_item(meta)?)?;
        configuration(&avif::item_properties(head, tile)?)
    })
}

/// The first picture the derived picture `item` is made of: its first
/// `dimg` reference in the `iref` box of `meta`.
fn first_tile(meta: &[u8], item: u32) -> Option<u32> {
    // A full box; version 1 has 32-bit item IDs.
    let iref = find(meta, b"iref")?;
    let wide = *iref.first()? >= 1;
    boxes(iref.get(4..)?)
        .filter(|reference| reference.kind == *b"dimg")
        .find_map(|reference| {
            // The item it is from, a count, then the items it refers to.
            let body = reference.body;
            let (from, first) = if wide {
                (be_u32(body, 0)?, be_u32(body, 6)?)
            } else {
                (u32::from(be_u16(body, 0)?), u32::from(be_u16(body, 4)?))
            };
            (from == item).then_some(first)
        })
}

/// The matrix, in units of 2⁻¹⁴, that turns RGB computed from YCbCr with
/// the luma coefficients `from` into RGB computed from the same YCbCr with
/// `to`: back into YCbCr with `from`, then out with `to`. Each row sums to
/// exactly 2¹⁴, so grays stay as they are.
fn rgb_correction(from: (f64, f64), to: (f64, f64)) -> [[i32; 3]; 3] {
    let (kr, kb) = from;
    let kg = 1.0 - kr - kb;
    // RGB to Y, Cb, and Cr, the chroma centered on 0.
    let ycbcr = [
        [kr, kg, kb],
        [-kr / (2.0 * (1.0 - kb)), -kg / (2.0 * (1.0 - kb)), 0.5],
        [0.5, -kg / (2.0 * (1.0 - kr)), -kb / (2.0 * (1.0 - kr))],
    ];
    let (kr, kb) = to;
    let kg = 1.0 - kr - kb;
    let rgb = [
        [1.0, 0.0, 2.0 * (1.0 - kr)],
        [
            1.0,
            -2.0 * kb * (1.0 - kb) / kg,
            -2.0 * kr * (1.0 - kr) / kg,
        ],
        [1.0, 2.0 * (1.0 - kb), 0.0],
    ];
    let mut matrix = [[0; 3]; 3];
    for (row, out) in matrix.iter_mut().enumerate() {
        for (column, value) in out.iter_mut().enumerate() {
            let product: f64 = (0..3).map(|k| rgb[row][k] * ycbcr[k][column]).sum();
            *value = (product * 16_384.0).round() as i32;
        }
        // Rounding may leave a row a unit off; its diagonal takes it up.
        out[row] += 16_384 - out.iter().sum::<i32>();
    }
    matrix
}

/// Applies `matrix` (in units of 2⁻¹⁴) to the RGB of each pixel of
/// `samples`, 8 bits per channel; a fourth channel, alpha, stays.
fn convert_rgb(samples: &mut [u8], channels: usize, matrix: [[i32; 3]; 3]) {
    samples.par_chunks_mut(channels * BAND).for_each(|band| {
        for pixel in band.chunks_exact_mut(channels) {
            let rgb = [pixel[0], pixel[1], pixel[2]].map(i32::from);
            for (sample, row) in pixel.iter_mut().zip(&matrix) {
                let value = row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2];
                *sample = ((value + (1 << 13)) >> 14).clamp(0, 255) as u8;
            }
        }
    });
}

/// `profile`, if it is an RGB one.
fn rgb_profile(profile: Option<&[u8]>) -> Option<Vec<u8>> {
    profile
        .filter(|profile| icc::describes_rgb(profile))
        .map(<[u8]>::to_vec)
}

fn buffer<P: Pixel>(
    width: u32,
    height: u32,
    samples: Vec<P::Subpixel>,
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>> {
    ImageBuffer::from_raw(width, height, samples)
        .ok_or_else(|| damaged("decoded pixels do not match the image size"))
}

/// How the primary picture is compressed: its item type, or for a grid or
/// overlay of pictures, the item referenced via `dimg` (following nested
/// derived items up to 8 hops, falling back to any coded item only when no
/// `dimg` reference is present).
fn coding(head: &[u8]) -> Option<Coding> {
    // `meta` is a full box: version and flags first.
    let meta = find(head, b"meta")?.get(4..)?;
    let primary = primary_item(meta)?;
    let types = item_types(meta);
    let coded = |kind: &[u8; 4]| match kind {
        b"hvc1" => Some(Coding::Hevc),
        b"av01" => Some(Coding::Av1),
        _ => None,
    };
    let type_of = |id: u32| types.iter().find(|(item, _)| *item == id).map(|(_, k)| k);
    let mut current = primary;
    let mut visited = [0u32; 8];
    for hop in 0..visited.len() {
        visited[hop] = current;
        let kind = type_of(current)?;
        if matches!(kind, b"grid" | b"iovl" | b"iden") {
            if let Some(next) = first_tile(meta, current) {
                if visited[..=hop].contains(&next) {
                    return Some(Coding::Other);
                }
                current = next;
                continue;
            }
            return Some(
                types
                    .iter()
                    .find_map(|(_, kind)| coded(kind))
                    .unwrap_or(Coding::Other),
            );
        }
        return Some(coded(kind).unwrap_or(Coding::Other));
    }
    Some(Coding::Other)
}

/// The primary item's ID, as the `pitm` box in `meta` names it.
fn primary_item(meta: &[u8]) -> Option<u32> {
    // A full box: version and flags, then a 16- or 32-bit ID.
    let pitm = find(meta, b"pitm")?;
    match pitm.first()? {
        0 => be_u16(pitm, 4).map(u32::from),
        _ => be_u32(pitm, 4),
    }
}

/// The ID and type of every item the `iinf` box in `meta` lists.
fn item_types(meta: &[u8]) -> Vec<(u32, [u8; 4])> {
    let Some(iinf) = find(meta, b"iinf") else {
        return Vec::new();
    };
    // A full box, then a 16-bit entry count (version 0) or a 32-bit one.
    let entries = iinf.get(if iinf.first() == Some(&0) { 6 } else { 8 }..);
    boxes(entries.unwrap_or_default())
        .filter(|entry| entry.kind == *b"infe")
        .filter_map(|entry| {
            // Versions 2 and 3: the item ID (16 or 32 bits), the
            // protection index, then the item type.
            let body = entry.body;
            match body.first()? {
                2 => Some((
                    u32::from(be_u16(body, 4)?),
                    body.get(8..12)?.try_into().ok()?,
                )),
                3 => Some((be_u32(body, 4)?, body.get(10..14)?.try_into().ok()?)),
                _ => None,
            }
        })
        .collect()
}

/// Whether the file has an alpha plane: an auxiliary picture whose `auxC`
/// property names alpha (HEVC's and MPEG-B's names).
fn has_alpha(head: &[u8]) -> bool {
    let ipco = find(head, b"meta")
        .and_then(|meta| meta.get(4..))
        .and_then(|meta| find(meta, b"iprp"))
        .and_then(|iprp| find(iprp, b"ipco"));
    boxes(ipco.unwrap_or_default()).any(|property| {
        // A full box, then a NUL-terminated URN.
        let urn = property.body.get(4..).unwrap_or_default();
        let urn = urn.split(|&byte| byte == 0).next().unwrap_or_default();
        property.kind == *b"auxC"
            && matches!(
                urn,
                b"urn:mpeg:hevc:2015:auxid:1" | b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha"
            )
    })
}

fn damaged(message: &str) -> Error {
    Error::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("HEIF".to_owned()),
        message.to_owned(),
    )))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::codecs::jpeg::JpegDecoder;
    use image::{GenericImageView, ImageDecoder, RgbImage};

    use super::*;
    use crate::export::{self, ExportFormat};
    use crate::metadata::{ColorType, read_metadata};
    use crate::{CodecHint, ImageFormat, probe_file, render, scrub};

    // 64 × 48 quadrants, as `quadrants.png` holds them: red at the top
    // left, lime at the bottom right, blue elsewhere. The HEVC files are
    // pillow-heif 1.9.0's (libheif 1.23.7, x265 4.3): `quadrants.heic` is
    // coded 64 × 64 and cropped (`clap`); `quadrants-turned.heic` is turned
    // a quarter clockwise (`irot` 3), has the "picos red-blue swap" profile,
    // and EXIF whose orientation says 6 as well, as iPhones write it. The
    // AV1 files are Pillow 12's AVIF (libavif) with the major brand made
    // `mif1`; `quadrants-av1-turned.heif` adds a quarter turn anticlockwise
    // (`irot` 1), and `swapped-av1.heif` the red-blue swap profile.
    const QUADRANTS: &[u8] = include_bytes!("../fixtures/quadrants.heic");
    const TURNED: &[u8] = include_bytes!("../fixtures/quadrants-turned.heic");
    const AV1: &[u8] = include_bytes!("../fixtures/quadrants-av1.heif");
    const AV1_TURNED: &[u8] = include_bytes!("../fixtures/quadrants-av1-turned.heif");
    const SWAPPED_AV1: &[u8] = include_bytes!("../fixtures/swapped-av1.heif");
    const REFERENCE: &[u8] = include_bytes!("../fixtures/quadrants.png");
    // One picture, 96 × 64 (`photo.png`: hues across, saturation rising
    // down, a gray ramp at the bottom, all inside the gamut), as pillow-heif
    // 1.9.0 writes it at quality 90: with libheif's `nclx` (BT.709
    // primaries, the sRGB transfer, the BT.601 matrix); with moxcms 0.8.1's
    // sRGB or Display P3 profile and no `nclx`, the matrix then only in the
    // VUI; and at 10 bits. libheif decodes each within 1.1 of the PNG on
    // average. `true` marks those WIC converts with BT.709 (DESIGN.md §6.1):
    // moxcms's Display P3 among them, unlike Apple's, which iPhones embed.
    const PHOTO: &[u8] = include_bytes!("../fixtures/photo.png");
    const PHOTOS: [(&str, &[u8], bool); 4] = [
        (
            "photo-nclx.heic",
            include_bytes!("../fixtures/photo-nclx.heic"),
            true,
        ),
        (
            "photo-srgb.heic",
            include_bytes!("../fixtures/photo-srgb.heic"),
            true,
        ),
        (
            "photo-p3.heic",
            include_bytes!("../fixtures/photo-p3.heic"),
            true,
        ),
        (
            "photo-10bit.heic",
            include_bytes!("../fixtures/photo-10bit.heic"),
            false,
        ),
    ];

    fn head(file: &[u8]) -> Vec<u8> {
        read_head(&mut Cursor::new(file)).unwrap()
    }

    fn write(dir: &tempfile::TempDir, name: &str, file: &[u8]) -> std::path::PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, file).unwrap();
        path
    }

    /// The dominant channel at each corner: top left, top right, bottom
    /// left, bottom right.
    fn corners(image: &DynamicImage) -> String {
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .into_iter()
            .map(|(x, y)| match image.get_pixel(x, y).0 {
                [r, g, b, _] if r > 180 && g < 80 && b < 80 => 'r',
                [r, g, b, _] if g > 180 && r < 80 && b < 80 => 'g',
                [r, g, b, _] if b > 180 && r < 80 && g < 80 => 'b',
                _ => '?',
            })
            .collect()
    }

    /// The mean difference of the samples of two images of one size.
    fn mean_error(a: &RgbImage, b: &RgbImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let total: u64 = a
            .as_raw()
            .iter()
            .zip(b.as_raw())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        total as f64 / a.as_raw().len() as f64
    }

    #[test]
    fn reads_the_container_without_decoding() {
        assert_eq!(
            read_header(&head(QUADRANTS)).unwrap(),
            Header {
                // Coded 64 × 64, cropped.
                width: 64,
                height: 48,
                orientation: Orientation::NoTransforms,
                coding: Coding::Hevc,
                bit_depth: 8,
                monochrome: false,
                alpha: false,
            }
        );
        // `irot` alone turns it: the EXIF orientation is not read.
        let turned = read_header(&head(TURNED)).unwrap();
        assert_eq!(
            (turned.width, turned.height, turned.orientation),
            (64, 48, Orientation::Rotate90)
        );
        let av1 = read_header(&head(AV1_TURNED)).unwrap();
        assert_eq!(
            (av1.width, av1.height, av1.orientation, av1.coding),
            (64, 48, Orientation::Rotate270, Coding::Av1)
        );
        let head = head(TURNED);
        let profile = icc_profile(&head).unwrap();
        assert_eq!(
            icc::profile_description(profile).as_deref(),
            Some("picos red-blue swap")
        );
        // The pictures and the EXIF data are not read.
        assert!(head.len() < TURNED.len() - 300, "{}", head.len());
    }

    #[test]
    fn files_cut_short_or_damaged_are_refused() {
        // `ftyp` (28 bytes) and `meta` (381), whose last box describes the
        // primary picture: cut anywhere before its end, the file is
        // refused; after it, the header reads.
        for length in 0..QUADRANTS.len() {
            let header = read_head(&mut Cursor::new(&QUADRANTS[..length]))
                .and_then(|head| read_header(&head));
            assert_eq!(header.is_ok(), length >= 28 + 381, "{length}");
        }
        for file in [TURNED, AV1_TURNED] {
            for length in 0..file.len() {
                if let Ok(head) = read_head(&mut Cursor::new(&file[..length])) {
                    let _ = read_header(&head);
                }
            }
        }
        // A box smaller than its own header, and one that claims more
        // than the file holds.
        assert!(read_head(&mut Cursor::new(b"\0\0\0\x04ftyp")).is_err());
        let mut huge = QUADRANTS[..28].to_vec();
        huge.extend(b"\xff\xff\xff\xffmeta\0\0\0\0");
        assert!(read_header(&read_head(&mut Cursor::new(huge)).unwrap()).is_err());
    }

    #[test]
    fn av1_pictures_decode_upright_with_their_colors() {
        let reference = image::load_from_memory(REFERENCE).unwrap().to_rgb8();
        let dir = tempfile::tempdir().unwrap();
        for (name, file, upright) in [
            ("plain.heif", AV1, reference.clone()),
            (
                "turned.heif",
                AV1_TURNED,
                image::imageops::rotate270(&reference),
            ),
        ] {
            let path = write(&dir, name, file);
            let info = probe_file(&path).unwrap();
            assert_eq!(
                (info.format, info.width, info.height),
                (ImageFormat::Heif, upright.width(), upright.height())
            );
            let decoded = render::decode_file(&path).unwrap().image;
            let error = mean_error(&decoded.to_rgb8(), &upright);
            assert!(error < 2.0, "{name}: {error}");
        }
    }

    /// The system's decoder turns pictures itself (WIC, libheif) or says
    /// how (ImageIO); either way they come out upright once. Only the
    /// dominant channels are compared, as WIC's AV1 colors are off.
    #[test]
    fn the_system_decoder_turns_pictures_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "turned.heif", AV1_TURNED);
        match decode_with_system(&path, Codec::Other, &head(AV1_TURNED)) {
            Ok((image, _)) => {
                assert_eq!(image.dimensions(), (48, 64));
                assert_eq!(corners(&image), "bgrb");
            }
            // No AV1 decoder here: Windows without the HEIF Image or AV1
            // Video Extensions, Linux without libheif's dav1d plugin.
            Err(error) => eprintln!("not checked: {error}"),
        }
    }

    #[test]
    fn hevc_opens_with_the_system_decoder_or_says_what_to_install() {
        let dir = tempfile::tempdir().unwrap();
        let plain = write(&dir, "IMG_0001.HEIC", QUADRANTS);
        let turned = write(&dir, "IMG_0002.HEIC", TURNED);
        match probe_file(&plain) {
            Ok(info) => {
                assert_eq!((info.width, info.height), (64, 48));
                let decoded = render::decode_file(&plain).unwrap();
                assert_eq!(corners(&decoded.image), "rbbg");
                let decoded = render::decode_file(&turned).unwrap();
                assert_eq!(decoded.image.dimensions(), (48, 64));
                assert_eq!(corners(&decoded.image), "brgb");
            }
            Err(Error::CodecMissing(hint)) => {
                let expected: &[CodecHint] = if cfg!(windows) {
                    &[
                        CodecHint::HeifImageExtensions,
                        CodecHint::HevcVideoExtensions,
                    ]
                } else if cfg!(target_os = "linux") {
                    &[CodecHint::Libheif, CodecHint::LibheifHevc]
                } else {
                    // ImageIO decodes HEIC on every macOS picos supports.
                    &[]
                };
                assert!(expected.contains(&hint), "{hint:?}");
                // Decoding fails the same way.
                assert!(matches!(
                    render::decode_file(&plain),
                    Err(Error::CodecMissing(_))
                ));
            }
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn renditions_carry_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "swapped.heif", SWAPPED_AV1);
        let encoded = render::render_file(&path, 8, 8, None).unwrap();
        let mut decoder = JpegDecoder::new(Cursor::new(&encoded.bytes)).unwrap();
        let profile = decoder.icc_profile().unwrap().unwrap();
        assert_eq!(
            icc::profile_description(&profile).as_deref(),
            Some("picos red-blue swap")
        );
    }

    #[test]
    fn metadata_comes_from_the_container() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "IMG_0002.HEIC", TURNED);
        // Read without a decoder.
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Rgb, 8)
        );
        assert_eq!(
            metadata.color_profile.as_deref(),
            Some("picos red-blue swap")
        );
        assert_eq!(metadata.exif.unwrap().make.as_deref(), Some("picos"));

        // Copies keep the EXIF; the file itself is never saved over, and
        // Remove Metadata refuses it.
        let embedded = export::read_embedded(&path).unwrap();
        let exif = exif::Reader::new()
            .read_raw(embedded.exif.unwrap())
            .unwrap();
        let make = exif.get_field(exif::Tag::Make, exif::In::PRIMARY).unwrap();
        assert_eq!(make.display_value().to_string(), "\"picos\"");
        assert_eq!(ExportFormat::for_saving(ImageFormat::Heif), None);
        assert!(matches!(
            scrub::scrub(TURNED.to_vec(), scrub::ScrubOptions::default()),
            Err(Error::ScrubUnsupported(ImageFormat::Heif))
        ));
    }

    /// RGB as WIC computes it for `rgb` coded with BT.601: Y, Cb, and Cr by
    /// BT.601's coefficients, then RGB by BT.709's, before rounding.
    fn wic_bt709(rgb: [f64; 3]) -> [f64; 3] {
        let [r, g, b] = rgb;
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let (cb, cr) = ((b - y) / 1.772, (r - y) / 1.402);
        [
            y + 1.5748 * cr,
            y - 0.1873 * cb - 0.4681 * cr,
            y + 1.8556 * cb,
        ]
    }

    #[test]
    fn the_correction_restores_colors_wic_did_not_clip() {
        let matrix = rgb_correction(BT709, BT601);
        let steps = (0..=255).step_by(15).map(f64::from);
        let mut checked = 0;
        for r in steps.clone() {
            for g in steps.clone() {
                for b in steps.clone() {
                    let wic = wic_bt709([r, g, b]);
                    if wic.iter().any(|value| !(-0.5..255.5).contains(value)) {
                        continue;
                    }
                    let mut pixel = wic.map(|value| value.round() as u8);
                    convert_rgb(&mut pixel, 3, matrix);
                    for (got, want) in pixel.into_iter().zip([r, g, b]) {
                        assert!((f64::from(got) - want).abs() <= 1.0, "{:?}", [r, g, b]);
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 2_000, "{checked}");
        // Grays stay, as does alpha.
        let mut grays: Vec<u8> = (0..=255)
            .flat_map(|value| [value, value, value, 7])
            .collect();
        let before = grays.clone();
        convert_rgb(&mut grays, 4, matrix);
        assert_eq!(grays, before);
    }

    /// A box of type `kind` holding `body`.
    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len() + 8).unwrap();
        [&size.to_be_bytes()[..], kind, body].concat()
    }

    #[test]
    fn a_grid_s_configuration_is_its_first_tile_s() {
        let hvcc = atom(b"hvcC", b"tile configuration");
        let ispe = atom(b"ispe", &[0; 12]);
        let entry = |id: u8, kind: &[u8; 4]| {
            atom(
                b"infe",
                &[&[2, 0, 0, 0, 0, id, 0, 0][..], kind, &[0]].concat(),
            )
        };
        let iinf = [
            &[0, 0, 0, 0, 0, 3][..],
            &entry(1, b"grid"),
            &entry(2, b"hvc1"),
            &entry(3, b"hvc1"),
        ]
        .concat();
        // The grid, item 1, is made of items 3 and 2, in that order.
        let iref = [&[0, 0, 0, 0][..], &atom(b"dimg", &[0, 1, 0, 2, 0, 3, 0, 2])].concat();
        // Items 2 and 3 have the configuration, item 1 only a size.
        let ipma = [
            0, 0, 0, 0, 0, 0, 0, 3, 0, 1, 1, 2, 0, 2, 1, 0x81, 0, 3, 1, 0x81,
        ];
        let iprp = [atom(b"ipco", &[hvcc, ispe].concat()), atom(b"ipma", &ipma)].concat();
        let meta = [
            &[0, 0, 0, 0][..],
            &atom(b"pitm", &[0, 0, 0, 0, 0, 1]),
            &atom(b"iinf", &iinf),
            &atom(b"iref", &iref),
            &atom(b"iprp", &iprp),
        ]
        .concat();
        let head = atom(b"meta", &meta);
        let primary = avif::primary_item_properties(&head).unwrap();
        assert_eq!(first_tile(&meta[4..], 1), Some(3));
        assert_eq!(
            hevc_configuration(&head, &primary),
            Some(&b"tile configuration"[..])
        );
        assert_eq!(coding(&head), Some(Coding::Hevc));

        // When an unrelated item (e.g. an HEVC thumbnail) precedes the grid's
        // AV1 tiles in `iinf`, `coding` follows `dimg` to the real tile.
        let mixed_iinf = [
            &[0, 0, 0, 0, 0, 3][..],
            &entry(1, b"grid"),
            &entry(2, b"hvc1"),
            &entry(3, b"av01"),
        ]
        .concat();
        let mixed_iref = [&[0, 0, 0, 0][..], &atom(b"dimg", &[0, 1, 0, 1, 0, 3])].concat();
        let mixed_meta = [
            &[0, 0, 0, 0][..],
            &atom(b"pitm", &[0, 0, 0, 0, 0, 1]),
            &atom(b"iinf", &mixed_iinf),
            &atom(b"iref", &mixed_iref),
        ]
        .concat();
        assert_eq!(coding(&atom(b"meta", &mixed_meta)), Some(Coding::Av1));
    }

    /// The pixels of an opaque 8-bit picture as `picos_oscodec` decoded it.
    fn rgb(image: picos_oscodec::Image) -> RgbImage {
        let Pixels::Rgb8(samples) = image.pixels else {
            panic!("an opaque picture decodes to 8-bit RGB on Windows");
        };
        RgbImage::from_raw(image.width, image.height, samples).unwrap()
    }

    /// WIC converts some of the photos with the BT.709 matrix: those
    /// decode with their colors all the same, as they do elsewhere.
    #[test]
    fn bt601_pictures_decode_with_their_colors() {
        let reference = image::load_from_memory(PHOTO).unwrap().to_rgb8();
        let dir = tempfile::tempdir().unwrap();
        for (name, file, converted_with_bt709) in PHOTOS {
            let path = write(&dir, name, file);
            let decoded = match render::decode_file(&path) {
                Ok(decoded) => decoded.image.to_rgb8(),
                // Windows without the extensions, Linux without libheif.
                Err(Error::CodecMissing(_)) => {
                    eprintln!("not checked: {name}");
                    continue;
                }
                Err(error) => panic!("{name}: {error}"),
            };
            let error = mean_error(&decoded, &reference);
            eprintln!("{name}: {error:.2}");
            assert!(error < 2.0, "{name}: {error}");
            // WIC's own pixels are off for exactly the files picos corrects.
            if cfg!(windows) {
                let raw = rgb(picos_oscodec::decode(&path, Codec::Hevc).unwrap());
                let raw_error = mean_error(&raw, &reference);
                eprintln!("{name}: WIC's own {raw_error:.2}");
                assert_eq!(raw_error > 2.5, converted_with_bt709, "{name}: {raw_error}");
            }
        }
    }
}
