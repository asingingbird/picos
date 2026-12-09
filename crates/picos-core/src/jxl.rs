//! JPEG XL, decoded with `jxl-oxide` (DESIGN.md §6.1).
//!
//! `jxl-oxide` applies the codestream's orientation itself, so decoded
//! pixels are upright. Lossy images are rendered into the color space the
//! file declares, through `moxcms` when that is an ICC profile; HDR images
//! (PQ or HLG) are tone-mapped into Display P3. An animation shows its
//! first frame.

use std::io::{self, Read};

use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageError, Luma, LumaA, Pixel, Rgb, Rgba};
use jxl_oxide::color::{ColourEncoding, ColourSpace, Primaries, TransferFunction, WhitePoint};
use jxl_oxide::{
    AuxBoxData, EnumColourEncoding, InitializeResult, JxlImage, PixelFormat, RenderingIntent,
};

use crate::export::Embedded;
use crate::{Error, Result, icc};

/// What the codestream's header says about a JPEG XL file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    /// Width with the orientation applied, as decoded.
    pub width: u32,
    /// Height with the orientation applied, as decoded.
    pub height: u32,
    pub orientation: Orientation,
    /// Bits per channel as stored: 8 or 16 for most files, up to 32 for
    /// floating-point samples.
    pub bit_depth: u8,
    pub gray: bool,
    pub alpha: bool,
    pub cmyk: bool,
    /// Description of the color space the file declares: its ICC
    /// profile's, or a name for an enumerated space ([`describe`]). `None`
    /// for sRGB.
    pub color_profile: Option<String>,
    /// Whether decoded pixels come with an RGB profile
    /// ([`Decoded::icc_profile`](crate::render::Decoded)).
    pub icc_profile: bool,
}

/// Reads the header of the JPEG XL file `reader` starts with, without
/// decoding any frame.
pub(crate) fn read_header(mut reader: impl Read) -> Result<Header> {
    let mut uninit = JxlImage::builder().build_uninit();
    let mut buffer = vec![0; 64 * 1024];
    let mut valid = 0;
    let mut image = loop {
        let read = reader.read(&mut buffer[valid..])?;
        if read == 0 {
            return Err(decoding("the file ends inside its header"));
        }
        valid += read;
        let consumed = uninit.feed_bytes(&buffer[..valid]).map_err(jxl_error)?;
        buffer.copy_within(consumed..valid, 0);
        valid -= consumed;
        match uninit.try_init().map_err(jxl_error)? {
            InitializeResult::NeedMoreData(more) => uninit = more,
            InitializeResult::Initialized(image) => break image,
        }
    };

    let metadata = &image.image_header().metadata;
    let orientation = u8::try_from(metadata.orientation)
        .ok()
        .and_then(Orientation::from_exif)
        .unwrap_or(Orientation::NoTransforms);
    let bit_depth = u8::try_from(metadata.bit_depth.bits_per_sample()).unwrap_or(u8::MAX);
    let format = image.pixel_format();
    let color_profile = match &metadata.colour_encoding {
        ColourEncoding::Enum(encoding) => describe(encoding),
        ColourEncoding::IccProfile(_) => image.original_icc().and_then(icc::profile_description),
    };
    request_display_encoding(&mut image);
    Ok(Header {
        width: image.width(),
        height: image.height(),
        orientation,
        bit_depth,
        gray: format.is_grayscale(),
        alpha: format.has_alpha(),
        cmyk: format.has_black(),
        color_profile,
        icc_profile: output_profile(&image).is_some(),
    })
}

/// Decodes the first frame of the JPEG XL file `reader` holds, upright,
/// with the RGB profile its pixels are in (`None` for sRGB).
pub(crate) fn decode(reader: impl Read) -> Result<(DynamicImage, Option<Vec<u8>>)> {
    let mut image = JxlImage::builder().read(reader).map_err(jxl_error)?;
    if image.num_loaded_keyframes() == 0 {
        return Err(decoding("the file ends before its first frame"));
    }
    request_display_encoding(&mut image);
    let profile = output_profile(&image);
    let format = image.pixel_format();
    let metadata = &image.image_header().metadata;
    let deep = metadata.bit_depth.bits_per_sample() > 8;

    let render = image.render_frame(0).map_err(jxl_error)?;
    let mut stream = render.stream();
    let (width, height) = (stream.width(), stream.height());
    let samples = usize::try_from(stream.channels())
        .ok()
        .and_then(|channels| channels.checked_mul(usize::try_from(width).ok()?))
        .and_then(|row| row.checked_mul(usize::try_from(height).ok()?))
        .ok_or_else(|| decoding("the image is too large"))?;
    let image = if deep {
        let mut pixels = vec![0u16; samples];
        stream.write_to_buffer(&mut pixels);
        match format {
            PixelFormat::Gray => {
                DynamicImage::ImageLuma16(buffer::<Luma<u16>>(width, height, pixels)?)
            }
            PixelFormat::Graya => {
                DynamicImage::ImageLumaA16(buffer::<LumaA<u16>>(width, height, pixels)?)
            }
            PixelFormat::Rgb => {
                DynamicImage::ImageRgb16(buffer::<Rgb<u16>>(width, height, pixels)?)
            }
            PixelFormat::Rgba => {
                DynamicImage::ImageRgba16(buffer::<Rgba<u16>>(width, height, pixels)?)
            }
            PixelFormat::Cmyk | PixelFormat::Cmyka => return Err(cmyk_error()),
        }
    } else {
        let mut pixels = vec![0u8; samples];
        stream.write_to_buffer(&mut pixels);
        match format {
            PixelFormat::Gray => {
                DynamicImage::ImageLuma8(buffer::<Luma<u8>>(width, height, pixels)?)
            }
            PixelFormat::Graya => {
                DynamicImage::ImageLumaA8(buffer::<LumaA<u8>>(width, height, pixels)?)
            }
            PixelFormat::Rgb => DynamicImage::ImageRgb8(buffer::<Rgb<u8>>(width, height, pixels)?),
            PixelFormat::Rgba => {
                DynamicImage::ImageRgba8(buffer::<Rgba<u8>>(width, height, pixels)?)
            }
            PixelFormat::Cmyk | PixelFormat::Cmyka => return Err(cmyk_error()),
        }
    };
    Ok((image, profile))
}

/// The EXIF (a TIFF structure) and XMP of the JPEG XL file `reader`
/// holds, from its container's `Exif` and `xml ` boxes.
pub(crate) fn read_embedded(reader: impl Read) -> Result<Embedded> {
    let image = JxlImage::builder().read(reader).map_err(jxl_error)?;
    let boxes = image.aux_boxes();
    // A damaged box costs only that box.
    let exif = match boxes.first_exif() {
        Ok(AuxBoxData::Data(exif)) => usize::try_from(exif.tiff_header_offset())
            .ok()
            .and_then(|start| exif.payload().get(start..))
            .map(<[u8]>::to_vec),
        _ => None,
    };
    let xmp = match boxes.first_xml() {
        AuxBoxData::Data(xmp) => Some(xmp.to_vec()),
        _ => None,
    };
    Ok(Embedded { exif, xmp })
}

/// Has `image` render HDR (PQ or HLG) tone-mapped into Display P3, which
/// every webview shows, and CMYK converted to sRGB; anything else in the
/// color space the file declares. `jxl-oxide` would render lossy (XYB)
/// pixels tagged with an ICC profile it cannot name as sRGB, which clips
/// a wide gamut, so those are rendered into the profile through `moxcms`
/// and the webview converts them, as it does for other formats.
fn request_display_encoding(image: &mut JxlImage) {
    if image.hdr_type().is_some() {
        image.request_color_encoding(EnumColourEncoding::display_p3(RenderingIntent::Relative));
    } else if image.pixel_format().has_black() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    } else if image.image_header().metadata.xyb_encoded
        && let Some(profile) = image.original_icc().map(<[u8]>::to_vec)
    {
        // A profile `moxcms` cannot read leaves the pixels in sRGB.
        let _ = image.request_icc(&profile);
    }
}

/// A name for the enumerated color space `encoding`, as the info panel
/// shows a profile's description: "Display P3", "Rec. 2100 PQ", "Custom
/// RGB gamma 2.2". `None` for sRGB, and for gray with sRGB's curve, which
/// other formats show without a profile too.
fn describe(encoding: &EnumColourEncoding) -> Option<String> {
    let gray = encoding.colour_space == ColourSpace::Grey;
    let space = match (&encoding.primaries, &encoding.white_point) {
        _ if gray => "Gray",
        (Primaries::Srgb, WhitePoint::D65) => "sRGB",
        (Primaries::P3, WhitePoint::D65) => "Display P3",
        (Primaries::P3, WhitePoint::Dci) => "DCI-P3",
        (Primaries::Bt2100, WhitePoint::D65) => "Rec. 2100",
        _ => "Custom RGB",
    };
    let curve = match encoding.tf {
        // sRGB's curve is part of what sRGB, Display P3, and gray mean.
        TransferFunction::Srgb if matches!(space, "sRGB" | "Display P3" | "Gray") => None,
        TransferFunction::Srgb => Some("sRGB curve".to_owned()),
        TransferFunction::Bt709 => Some("Rec. 709 curve".to_owned()),
        TransferFunction::Linear => Some("linear".to_owned()),
        TransferFunction::Pq => Some("PQ".to_owned()),
        TransferFunction::Hlg => Some("HLG".to_owned()),
        TransferFunction::Dci => Some("gamma 2.6".to_owned()),
        TransferFunction::Gamma { g, inverted } => {
            let gamma = f64::from(g) / 1e7;
            let gamma = if inverted { 1.0 / gamma } else { gamma };
            Some(format!("gamma {gamma:.1}"))
        }
        TransferFunction::Unknown => Some("unknown curve".to_owned()),
    };
    match (space, curve) {
        ("sRGB" | "Gray", None) => None,
        (space, None) => Some(space.to_owned()),
        (space, Some(curve)) => Some(format!("{space} {curve}")),
    }
}

/// The RGB profile `image` renders into, `None` for sRGB.
fn output_profile(image: &JxlImage) -> Option<Vec<u8>> {
    // CICP primaries 1 (BT.709) with transfer 13 (sRGB) is sRGB.
    let srgb = image
        .rendered_cicp()
        .is_some_and(|[primaries, transfer, ..]| primaries == 1 && transfer == 13);
    if srgb {
        return None;
    }
    Some(image.rendered_icc()).filter(|profile| icc::describes_rgb(profile))
}

/// `pixels` as an image buffer of `width` × `height` pixels of type `P`.
fn buffer<P: Pixel>(
    width: u32,
    height: u32,
    pixels: Vec<P::Subpixel>,
) -> Result<ImageBuffer<P, Vec<P::Subpixel>>> {
    ImageBuffer::from_raw(width, height, pixels)
        .ok_or_else(|| decoding("decoded pixels do not match the image size"))
}

fn cmyk_error() -> Error {
    decoding("CMYK pixels were not converted to RGB")
}

/// `jxl-oxide`'s errors, which are boxed: I/O errors stay I/O errors.
fn jxl_error(error: Box<dyn std::error::Error + Send + Sync>) -> Error {
    match error.downcast::<io::Error>() {
        Ok(error) => Error::Io(*error),
        Err(error) => {
            let message = match error.source() {
                Some(source) => format!("{error}: {source}"),
                None => error.to_string(),
            };
            decoding(message)
        }
    }
}

fn decoding(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("JPEG XL".to_owned()),
        message,
    )))
}

#[cfg(test)]
pub(crate) mod tests {
    use image::GenericImageView;

    use super::*;

    // Fixtures made once with libjxl 0.13.0's `cjxl` (`-d 0 -e 7` unless
    // said otherwise) and `imagecodecs` 2026.11.11:
    //
    // - quadrants-rotated: the AVIF fixtures' 64 × 48 quadrants (red
    //   top-left, lime bottom-right, blue elsewhere) from a PNG whose EXIF
    //   says orientation 6 and make `picos`; `cjxl` moves the orientation
    //   into the codestream and keeps the EXIF in a Brotli-compressed box.
    // - swapped: 16 × 16 pure red tagged with a version of the end-to-end
    //   suite's red-blue swap profile (`e2e/fixtures.ts`) whose curves are
    //   sampled, so `cjxl` keeps the profile instead of an enumerated
    //   color space; lossless, and swapped-lossy at `-d 1` (XYB).
    // - deep: a 16 × 8 16-bit gray ramp, `(y × 16 + x) × 512`.
    // - hdr: 16 × 8 16-bit RGB (40000, 30000, 20000) in Rec. 2100 PQ.
    // - animated: 12 × 10, a red frame then a lime one.
    pub(crate) const QUADRANTS_ROTATED: &[u8] = include_bytes!("../fixtures/quadrants-rotated.jxl");
    pub(crate) const SWAPPED: &[u8] = include_bytes!("../fixtures/swapped.jxl");
    const SWAPPED_LOSSY: &[u8] = include_bytes!("../fixtures/swapped-lossy.jxl");
    const DEEP: &[u8] = include_bytes!("../fixtures/deep.jxl");
    const HDR: &[u8] = include_bytes!("../fixtures/hdr.jxl");
    const ANIMATED: &[u8] = include_bytes!("../fixtures/animated.jxl");

    /// Top-left, top-right, bottom-left, and bottom-right: 'r', 'g', 'b',
    /// or '?' for the dominant channel.
    fn corners(image: &DynamicImage) -> String {
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .into_iter()
            .map(|(x, y)| match image.get_pixel(x, y).0 {
                [r, g, b, _] if r > 200 && g < 60 && b < 60 => 'r',
                [r, g, b, _] if g > 200 && r < 60 && b < 60 => 'g',
                [r, g, b, _] if b > 200 && r < 60 && g < 60 => 'b',
                _ => '?',
            })
            .collect()
    }

    #[test]
    fn reads_the_header_without_decoding() {
        let header = read_header(QUADRANTS_ROTATED).unwrap();
        assert_eq!(
            header,
            Header {
                width: 48,
                height: 64,
                orientation: Orientation::Rotate90,
                bit_depth: 8,
                gray: false,
                alpha: false,
                cmyk: false,
                color_profile: None,
                icc_profile: false,
            }
        );
        let deep = read_header(DEEP).unwrap();
        assert_eq!((deep.bit_depth, deep.gray), (16, true));
        let animated = read_header(ANIMATED).unwrap();
        assert_eq!((animated.width, animated.height), (12, 10));
    }

    #[test]
    fn decodes_upright() {
        let (image, profile) = decode(QUADRANTS_ROTATED).unwrap();
        assert_eq!(image.dimensions(), (48, 64));
        assert!(matches!(image, DynamicImage::ImageRgb8(_)));
        // Turned a quarter clockwise: red at the top right, lime at the
        // bottom left.
        assert_eq!(corners(&image), "brgb");
        assert_eq!(profile, None);
    }

    #[test]
    fn keeps_the_embedded_profile() {
        let header = read_header(SWAPPED).unwrap();
        assert_eq!(header.color_profile.as_deref(), Some("picos red-blue swap"));
        assert!(header.icc_profile);

        let (image, profile) = decode(SWAPPED).unwrap();
        // The stored values, which the profile says are blue.
        assert_eq!(image.get_pixel(8, 8).0, [255, 0, 0, 255]);
        let profile = profile.unwrap();
        assert_eq!(
            icc::profile_description(&profile).as_deref(),
            Some("picos red-blue swap")
        );
    }

    #[test]
    fn renders_lossy_files_into_their_profile() {
        // XYB pixels, which `moxcms` converts into the embedded profile.
        let (image, profile) = decode(SWAPPED_LOSSY).unwrap();
        let [r, g, b, _] = image.get_pixel(8, 8).0;
        assert!(r > 240 && g < 16 && b < 16, "{:?}", [r, g, b]);
        assert_eq!(
            profile.and_then(|profile| icc::profile_description(&profile)),
            Some("picos red-blue swap".to_owned())
        );
    }

    #[test]
    fn deep_files_decode_to_16_bits() {
        let (image, profile) = decode(DEEP).unwrap();
        let DynamicImage::ImageLuma16(gray) = image else {
            panic!("expected 16-bit gray, got {:?}", image.color());
        };
        assert_eq!(gray.get_pixel(1, 0).0, [512]);
        assert_eq!(gray.get_pixel(15, 7).0, [127 * 512]);
        assert_eq!(profile, None);
    }

    #[test]
    fn hdr_is_tone_mapped_into_display_p3() {
        let header = read_header(HDR).unwrap();
        assert_eq!(header.color_profile.as_deref(), Some("Rec. 2100 PQ"));
        assert!(header.icc_profile);

        let (image, profile) = decode(HDR).unwrap();
        let DynamicImage::ImageRgb16(rgb) = image else {
            panic!("expected 16-bit RGB, got {:?}", image.color());
        };
        let [r, g, b] = rgb.get_pixel(4, 4).0;
        // Warm, and tone-mapped rather than clipped: only the brightest
        // channel reaches the top.
        assert!(r > g && g > b && b > 0, "{:?}", [r, g, b]);
        assert!(g < u16::MAX, "{:?}", [r, g, b]);
        let profile = profile.unwrap();
        assert!(icc::describes_rgb(&profile));
    }

    #[test]
    fn animations_show_their_first_frame() {
        let (image, _) = decode(ANIMATED).unwrap();
        assert_eq!(image.dimensions(), (12, 10));
        assert_eq!(image.get_pixel(6, 5).0, [255, 0, 0, 255]);
    }

    #[test]
    fn reads_the_exif_box() {
        let embedded = read_embedded(QUADRANTS_ROTATED).unwrap();
        let exif = exif::Reader::new()
            .read_raw(embedded.exif.unwrap())
            .unwrap();
        let make = exif.get_field(exif::Tag::Make, exif::In::PRIMARY).unwrap();
        assert_eq!(make.display_value().to_string(), "\"picos\"");
        assert_eq!(read_embedded(DEEP).unwrap().exif, None);
    }

    #[test]
    fn damaged_files_fail_without_panicking() {
        for fixture in [QUADRANTS_ROTATED, SWAPPED, DEEP, HDR, ANIMATED] {
            let mut cut_short = 0;
            for length in 0..fixture.len() {
                let cut = &fixture[..length];
                let _ = read_header(cut);
                cut_short += usize::from(decode(cut).is_err());
            }
            // Every cut that loses part of the first frame fails; only
            // trailing boxes may go missing unnoticed.
            assert!(
                cut_short > fixture.len() / 2,
                "{cut_short} of {}",
                fixture.len()
            );
            let mut flipped = fixture.to_vec();
            for at in (0..flipped.len()).step_by(7) {
                flipped[at] ^= 0x5A;
                let _ = read_header(flipped.as_slice());
                let _ = decode(flipped.as_slice());
            }
        }
    }
}
