//! HEIF files, HEIC among them (ISO/IEC 23008-12). picos reads the
//! container itself: the primary picture's size, crop, rotation,
//! mirroring, ICC profile, and compression, through the item properties
//! AVIF shares (`avif::Properties`). The pixels come from the operating
//! system's decoder (`picos-oscodec`, DESIGN.md §6.1), except AV1 ones,
//! which `avif-decode` decodes as it does AVIF files: WIC turns their YCbCr
//! into RGB with the wrong matrix, and AV1 needs no codec the user installs
//! that way.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageError, Pixel};
use picos_oscodec::{Codec, Pixels};

use crate::avif::{self, Properties, be_u16, be_u32, boxes, find};
use crate::{Error, Result, icc};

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
    let decoded = picos_oscodec::decode(path, codec)?;
    let (width, height) = (decoded.width, decoded.height);
    let mut image = match decoded.pixels {
        Pixels::Rgb8(samples) => DynamicImage::ImageRgb8(buffer(width, height, samples)?),
        Pixels::Rgba8(samples) => DynamicImage::ImageRgba8(buffer(width, height, samples)?),
        Pixels::Rgb16(samples) => DynamicImage::ImageRgb16(buffer(width, height, samples)?),
        Pixels::Rgba16(samples) => DynamicImage::ImageRgba16(buffer(width, height, samples)?),
    };
    // The decoder applies the container's rotation and mirroring itself,
    // or says what is left (ImageIO): applied once either way, and never
    // the EXIF orientation, which HEIF readers ignore.
    image.apply_orientation(
        Orientation::from_exif(decoded.orientation).unwrap_or(Orientation::NoTransforms),
    );
    let profile = decoded
        .icc_profile
        .filter(|profile| icc::describes_rgb(profile))
        .or_else(|| rgb_profile(icc_profile(head)));
    Ok((image, profile))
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
/// overlay of pictures, the first coded picture's.
fn coding(head: &[u8]) -> Option<Coding> {
    // `meta` and `pitm` are full boxes: version and flags first.
    let meta = find(head, b"meta")?.get(4..)?;
    let pitm = find(meta, b"pitm")?;
    let primary = match pitm.first()? {
        0 => u32::from(be_u16(pitm, 4)?),
        _ => be_u32(pitm, 4)?,
    };
    let types = item_types(meta);
    let coded = |kind: &[u8; 4]| match kind {
        b"hvc1" => Some(Coding::Hevc),
        b"av01" => Some(Coding::Av1),
        _ => None,
    };
    let (_, primary_type) = types.iter().find(|(id, _)| *id == primary)?;
    Some(match primary_type {
        b"grid" | b"iovl" | b"iden" => types
            .iter()
            .find_map(|(_, kind)| coded(kind))
            .unwrap_or(Coding::Other),
        kind => coded(kind).unwrap_or(Coding::Other),
    })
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
}
