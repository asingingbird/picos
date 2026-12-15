//! JPEG XL, decoded with `jxl-oxide` (DESIGN.md §6.1).
//!
//! `jxl-oxide` applies the codestream's orientation itself, so decoded
//! pixels are upright. Images are rendered into the color space the file
//! declares; lossy (XYB) color images in any but sRGB through linear sRGB
//! and `moxcms` ([`WideGamut`]). HDR images (PQ or HLG) are tone-mapped
//! into Display P3. An animation shows its first frame.

use std::io::{self, Read};
use std::sync::Arc;

use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;
use image::{DynamicImage, ImageBuffer, ImageError, Luma, LumaA, Pixel, Rgb, Rgba};
use jxl_oxide::color::{ColourEncoding, ColourSpace, Primaries, TransferFunction, WhitePoint};
use jxl_oxide::{
    AllocTracker, AuxBoxData, EnumColourEncoding, FrameBufferSample, ImageStream, InitializeResult,
    JxlImage, PixelFormat, RenderingIntent,
};
use moxcms::{ColorProfile, Layout, TransformF32Executor, TransformOptions};
use rayon::prelude::*;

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

/// Maximum decoded pixel + internal grid memory budget (512 MiB, matching
/// `image::Limits::default()`).
const MAX_DECODE_BYTES: usize = 512 * 1024 * 1024;
/// Maximum bytes read/allocated while parsing a JXL header or aux boxes.
const MAX_HEADER_BYTES: usize = 16 * 1024 * 1024;
/// Maximum input bytes read while decoding frame 0 or embedded metadata.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024;

/// Reads the header of the JPEG XL file `reader` starts with, without
/// decoding any frame.
pub(crate) fn read_header(reader: impl Read) -> Result<Header> {
    let mut reader = reader.take(MAX_HEADER_BYTES as u64);
    let mut uninit = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(MAX_HEADER_BYTES))
        .build_uninit();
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
    let wide = request_display_encoding(&mut image);
    Ok(Header {
        width: image.width(),
        height: image.height(),
        orientation,
        bit_depth,
        gray: format.is_grayscale(),
        alpha: format.has_alpha(),
        cmyk: format.has_black(),
        color_profile,
        icc_profile: output_profile(&image, wide.as_ref()).is_some(),
    })
}

/// Rejects a JXL image whose output pixel buffer would exceed [`MAX_DECODE_BYTES`].
fn check_output_budget(width: u32, height: u32, channels: usize, deep: bool) -> Result<usize> {
    let bytes_per_sample = if deep { 2usize } else { 1usize };
    let samples = usize::try_from(width)
        .ok()
        .and_then(|w| w.checked_mul(usize::try_from(height).ok()?))
        .and_then(|px| px.checked_mul(channels))
        .ok_or_else(|| decoding("the image is too large"))?;
    let total_bytes = samples
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| decoding("the image is too large"))?;
    if total_bytes > MAX_DECODE_BYTES {
        return Err(decoding("the image is too large"));
    }
    Ok(samples)
}

/// Decodes the first frame of the JPEG XL file `reader` holds, upright,
/// with the RGB profile its pixels are in (`None` for sRGB).
pub(crate) fn decode(reader: impl Read) -> Result<(DynamicImage, Option<Vec<u8>>)> {
    let mut reader = reader.take(MAX_INPUT_BYTES);
    let mut uninit = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(MAX_DECODE_BYTES))
        .build_uninit();
    let mut chunk = vec![0; 64 * 1024];
    let mut valid = 0;
    let mut image = loop {
        let read = reader.read(&mut chunk[valid..])?;
        if read == 0 {
            return Err(decoding("the file ends inside its header"));
        }
        valid += read;
        let consumed = uninit.feed_bytes(&chunk[..valid]).map_err(jxl_error)?;
        chunk.copy_within(consumed..valid, 0);
        valid -= consumed;
        match uninit.try_init().map_err(jxl_error)? {
            InitializeResult::NeedMoreData(more) => uninit = more,
            InitializeResult::Initialized(image) => break image,
        }
    };

    let format = image.pixel_format();
    let deep = image.image_header().metadata.bit_depth.bits_per_sample() > 8;
    let header_channels = match format {
        PixelFormat::Gray => 1,
        PixelFormat::Graya => 2,
        PixelFormat::Rgb => 3,
        PixelFormat::Rgba | PixelFormat::Cmyk => 4,
        PixelFormat::Cmyka => 5,
    };
    check_output_budget(image.width(), image.height(), header_channels, deep)?;

    // Feed only until the first keyframe is loaded so animations do not buffer
    // subsequent frames in memory.
    while image.num_loaded_keyframes() == 0 {
        if valid > 0 {
            let consumed = image.feed_bytes(&chunk[..valid]).map_err(jxl_error)?;
            chunk.copy_within(consumed..valid, 0);
            valid -= consumed;
            if image.num_loaded_keyframes() > 0 {
                break;
            }
        }
        if valid == chunk.len() {
            return Err(decoding("stalled while decoding JPEG XL"));
        }
        let read = reader.read(&mut chunk[valid..])?;
        if read == 0 {
            image.finalize().map_err(jxl_error)?;
            break;
        }
        valid += read;
    }

    if image.num_loaded_keyframes() == 0 {
        return Err(decoding("the file ends before its first frame"));
    }
    let wide = request_display_encoding(&mut image);
    let profile = output_profile(&image, wide.as_ref());
    let format = image.pixel_format();
    let metadata = &image.image_header().metadata;
    let deep = metadata.bit_depth.bits_per_sample() > 8;
    let associated_alpha = format.has_alpha()
        && metadata
            .ec_info
            .iter()
            .find_map(|ec| ec.alpha_associated())
            .unwrap_or(false);

    let render = image.render_frame(0).map_err(jxl_error)?;
    let mut stream = render.stream();
    let (width, height) = (stream.width(), stream.height());
    let channels =
        usize::try_from(stream.channels()).map_err(|_| decoding("the image is too large"))?;
    let samples = check_output_budget(width, height, channels, deep)?;
    let image = if deep {
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(samples)
            .map_err(|_| decoding("the image is too large"))?;
        pixels.resize(samples, 0u16);
        write(
            &mut stream,
            wide.as_ref(),
            associated_alpha,
            channels,
            &mut pixels,
        )?;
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
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(samples)
            .map_err(|_| decoding("the image is too large"))?;
        pixels.resize(samples, 0u8);
        write(
            &mut stream,
            wide.as_ref(),
            associated_alpha,
            channels,
            &mut pixels,
        )?;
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
    let image = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(MAX_HEADER_BYTES))
        .read(reader.take(MAX_INPUT_BYTES))
        .map_err(jxl_error)?;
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
/// color space the file declares. Lossy (XYB) color pixels in any color
/// space but sRGB render into linear sRGB, which the returned
/// [`WideGamut`] converts into it.
fn request_display_encoding(image: &mut JxlImage) -> Option<WideGamut> {
    let format = image.pixel_format();
    if image.hdr_type().is_some() {
        image.request_color_encoding(EnumColourEncoding::display_p3(RenderingIntent::Relative));
    } else if format.has_black() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    } else if image.image_header().metadata.xyb_encoded {
        let embedded = image.original_icc().map(<[u8]>::to_vec);
        if format.is_grayscale() {
            // Gray has no gamut to lose: `jxl-oxide` renders it into its
            // profile through `moxcms`. A profile `moxcms` cannot read
            // leaves the pixels in sRGB.
            if let Some(profile) = embedded {
                let _ = image.request_icc(&profile);
            }
        } else {
            // The embedded profile, or one for the enumerated color space.
            let profile = match embedded {
                Some(profile) => profile,
                None if renders_srgb(image) => return None,
                None => image.rendered_icc(),
            };
            return WideGamut::request(image, profile);
        }
    }
    None
}

/// Floating-point samples [`WideGamut`] streams and converts at a time,
/// 3 MB of them: whole RGB and RGBA pixels.
const BAND: usize = 12 << 16;

/// Samples one thread converts at a time: whole RGB and RGBA pixels.
const TASK: usize = 12 << 10;

/// Converts lossy (XYB) color pixels into a color space other than sRGB,
/// which `jxl-oxide` 0.12 does not do without losing every color outside
/// sRGB: it fits them into sRGB's gamut before converting into the color
/// space requested (Display P3 red (255, 0, 0) comes out (217, 55, 51)),
/// and its `moxcms` transforms clip them to it. Linear sRGB holds those
/// colors as samples below 0 or above 1, so `jxl-oxide` renders into it,
/// and `moxcms`, with its extended range, converts from it.
struct WideGamut {
    /// The RGB profile the pixels are converted into.
    profile: Vec<u8>,
    transform: Arc<TransformF32Executor>,
}

impl WideGamut {
    /// Has `image` render into linear sRGB, for conversion into `profile`.
    /// `None`, with `image` rendering into sRGB, when `profile` does not
    /// describe RGB or `moxcms` cannot convert into it.
    fn request(image: &mut JxlImage, profile: Vec<u8>) -> Option<Self> {
        image.request_color_encoding(EnumColourEncoding::srgb_linear(RenderingIntent::Relative));
        let layout = if image.pixel_format().has_alpha() {
            Layout::Rgba
        } else {
            Layout::Rgb
        };
        let options = TransformOptions {
            allow_extended_range_rgb_xyz: true,
            ..TransformOptions::default()
        };
        let transform = icc::describes_rgb(&profile)
            .then(|| {
                let linear = ColorProfile::new_from_slice(&image.rendered_icc()).ok()?;
                let target = ColorProfile::new_from_slice(&profile).ok()?;
                linear
                    .create_transform_f32(layout, &target, layout, options)
                    .ok()
            })
            .flatten();
        let Some(transform) = transform else {
            image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
            return None;
        };
        Some(Self { profile, transform })
    }

    /// Writes the pixels `stream` renders into `pixels`, converted. The
    /// floating-point samples are streamed a band at a time, which keeps
    /// their copy small, and each band is converted on every core.
    fn write<S: Sample>(
        &self,
        stream: &mut ImageStream<'_>,
        associated_alpha: bool,
        pixels: &mut [S],
    ) -> Result<()> {
        let mut band = vec![0f32; BAND.min(pixels.len())];
        for pixels in pixels.chunks_mut(BAND) {
            let band = &mut band[..pixels.len()];
            stream.write_to_buffer(band);
            if associated_alpha {
                unpremultiply_f32_rgba(band);
            }
            band.par_chunks(TASK)
                .zip(pixels.par_chunks_mut(TASK))
                .try_for_each_init(
                    || vec![0f32; TASK],
                    |converted, (linear, pixels)| {
                        let converted = &mut converted[..linear.len()];
                        self.transform.transform(linear, converted)?;
                        for (pixel, &value) in pixels.iter_mut().zip(converted.iter()) {
                            *pixel = S::quantize(value);
                        }
                        Ok(())
                    },
                )
                .map_err(|error: moxcms::CmsError| decoding(error))?;
        }
        Ok(())
    }
}

/// Unpremultiplies associated linear-light RGBA floats before `moxcms`
/// applies nonlinear transfer functions.
fn unpremultiply_f32_rgba(buf: &mut [f32]) {
    for px in buf.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0.0 && a < 1.0 {
            let inv = 1.0 / a;
            px[0] *= inv;
            px[1] *= inv;
            px[2] *= inv;
        } else if a <= 0.0 {
            px[0] = 0.0;
            px[1] = 0.0;
            px[2] = 0.0;
        }
    }
}

/// A sample type of decoded pixels.
trait Sample: FrameBufferSample + Send {
    /// `value`, from 0 to 1, rounded to the nearest sample as `jxl-oxide`
    /// rounds its own.
    fn quantize(value: f32) -> Self;

    /// Converts premultiplied (associated) alpha pixels in `pixels` to
    /// straight alpha in place.
    fn unpremultiply(pixels: &mut [Self], channels: usize);
}

impl Sample for u8 {
    fn quantize(value: f32) -> Self {
        (value * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    }

    fn unpremultiply(pixels: &mut [Self], channels: usize) {
        if channels < 2 {
            return;
        }
        for px in pixels.chunks_exact_mut(channels) {
            let a = u32::from(px[channels - 1]);
            if a == 0 {
                px[..channels - 1].fill(0);
            } else if a < 255 {
                for c in &mut px[..channels - 1] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
}

impl Sample for u16 {
    fn quantize(value: f32) -> Self {
        (value * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16
    }

    fn unpremultiply(pixels: &mut [Self], channels: usize) {
        if channels < 2 {
            return;
        }
        for px in pixels.chunks_exact_mut(channels) {
            let a = u32::from(px[channels - 1]);
            if a == 0 {
                px[..channels - 1].fill(0);
            } else if a < 65535 {
                for c in &mut px[..channels - 1] {
                    *c = ((u32::from(*c) * 65535 + a / 2) / a).min(65535) as u16;
                }
            }
        }
    }
}

/// Writes the pixels `stream` renders into `pixels`, converted by `wide`
/// when it is set, unpremultiplying associated alpha into straight alpha.
fn write<S: Sample>(
    stream: &mut ImageStream<'_>,
    wide: Option<&WideGamut>,
    associated_alpha: bool,
    channels: usize,
    pixels: &mut [S],
) -> Result<()> {
    match wide {
        Some(wide) => wide.write(stream, associated_alpha, pixels),
        None => {
            stream.write_to_buffer(pixels);
            if associated_alpha {
                S::unpremultiply(pixels, channels);
            }
            Ok(())
        }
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

/// Whether `image` renders into sRGB.
fn renders_srgb(image: &JxlImage) -> bool {
    // CICP primaries 1 (BT.709) with transfer 13 (sRGB) is sRGB.
    image
        .rendered_cicp()
        .is_some_and(|[primaries, transfer, ..]| primaries == 1 && transfer == 13)
}

/// The RGB profile the pixels of `image` are in once rendered, and
/// converted by `wide` when it is set; `None` for sRGB.
fn output_profile(image: &JxlImage, wide: Option<&WideGamut>) -> Option<Vec<u8>> {
    if let Some(wide) = wide {
        return Some(wide.profile.clone());
    }
    if renders_srgb(image) {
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
    // - p3-lossy: 16 × 8, Display P3 red (255, 0, 0) on the left half and
    //   green (0, 255, 0) on the right, both outside sRGB, at distance 1
    //   (XYB) with Display P3 declared by enumeration, not a profile:
    //   `imagecodecs.jpegxl_encode(..., distance=1.0, primaries='P3')`.
    //   p3-lossy-alpha16 is the same in 16 bits with alpha, the green half
    //   at alpha 32768.
    pub(crate) const QUADRANTS_ROTATED: &[u8] = include_bytes!("../fixtures/quadrants-rotated.jxl");
    pub(crate) const SWAPPED: &[u8] = include_bytes!("../fixtures/swapped.jxl");
    const SWAPPED_LOSSY: &[u8] = include_bytes!("../fixtures/swapped-lossy.jxl");
    const P3_LOSSY: &[u8] = include_bytes!("../fixtures/p3-lossy.jxl");
    const P3_LOSSY_ALPHA16: &[u8] = include_bytes!("../fixtures/p3-lossy-alpha16.jxl");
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

    /// Whether the RGB `profile` is Display P3: it leaves Display P3
    /// colors, saturated and gray, as they are.
    fn is_display_p3(profile: &[u8]) -> bool {
        let transform = ColorProfile::new_from_slice(profile)
            .unwrap()
            .create_transform_8bit(
                Layout::Rgb,
                &ColorProfile::new_display_p3(),
                Layout::Rgb,
                TransformOptions::default(),
            )
            .unwrap();
        let colors = [254, 5, 0, 0, 255, 3, 128, 128, 128];
        let mut converted = [0; 9];
        transform.transform(&colors, &mut converted).unwrap();
        colors
            .iter()
            .zip(converted)
            .all(|(&a, b)| a.abs_diff(b) <= 2)
    }

    #[test]
    fn lossy_files_keep_colors_outside_srgb() {
        // libjxl and macOS decode the halves as Display P3 (254, 5, 0) and
        // (0, 255, 3). `jxl-oxide` alone fits them into sRGB's gamut first:
        // (217, 55, 51) and (112, 242, 113), duller on a wide-gamut screen.
        let header = read_header(P3_LOSSY).unwrap();
        assert_eq!(header.color_profile.as_deref(), Some("Display P3"));
        assert!(header.icc_profile);
        let (image, profile) = decode(P3_LOSSY).unwrap();
        let DynamicImage::ImageRgb8(rgb) = image else {
            panic!("expected 8-bit RGB, got {:?}", image.color());
        };
        let red = rgb.get_pixel(4, 4).0;
        assert!(red[0] > 250 && red[1] < 10 && red[2] < 10, "{red:?}");
        let green = rgb.get_pixel(12, 4).0;
        assert!(
            green[0] < 10 && green[1] > 250 && green[2] < 10,
            "{green:?}"
        );
        assert!(is_display_p3(&profile.unwrap()));

        let header = read_header(P3_LOSSY_ALPHA16).unwrap();
        assert_eq!((header.bit_depth, header.alpha), (16, true));
        assert!(header.icc_profile);
        let (image, profile) = decode(P3_LOSSY_ALPHA16).unwrap();
        let DynamicImage::ImageRgba16(rgba) = image else {
            panic!("expected 16-bit RGBA, got {:?}", image.color());
        };
        // 10 of 255 is 2570 of 65535.
        let red = rgba.get_pixel(4, 4).0;
        assert!(red[0] > 64250 && red[1] < 2570 && red[2] < 2570, "{red:?}");
        assert_eq!(red[3], u16::MAX);
        let green = rgba.get_pixel(12, 4).0;
        assert!(
            green[0] < 2570 && green[1] > 64250 && green[2] < 2570,
            "{green:?}"
        );
        assert!(green[3].abs_diff(32768) < 256, "{green:?}");
        assert!(is_display_p3(&profile.unwrap()));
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
        for fixture in [QUADRANTS_ROTATED, SWAPPED, P3_LOSSY, DEEP, HDR, ANIMATED] {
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

    #[test]
    fn unpremultiply_restores_straight_alpha() {
        let mut floats = [0.5f32, 0.25, 0.0, 0.5, 0.2, 0.3, 0.4, 0.0];
        unpremultiply_f32_rgba(&mut floats);
        assert!((floats[0] - 1.0).abs() < 1e-6);
        assert!((floats[1] - 0.5).abs() < 1e-6);
        assert_eq!(floats[4..8], [0.0, 0.0, 0.0, 0.0]);

        let mut bytes = [64u8, 128, 0, 128, 10, 20, 30, 0];
        u8::unpremultiply(&mut bytes, 4);
        assert_eq!(bytes[0..4], [128, 255, 0, 128]);
        assert_eq!(bytes[4..8], [0, 0, 0, 0]);
    }

    #[test]
    fn output_budget_rejects_oversized_jxl_frames() {
        // 20,000 × 20,000 × 3 = 1.2 GB > 512 MiB cap.
        assert!(check_output_budget(20_000, 20_000, 3, false).is_err());
        // 16-bit RGBA 10,000 × 10,000 × 4 × 2 = 800 MB > 512 MiB cap.
        assert!(check_output_budget(10_000, 10_000, 4, true).is_err());
        // Arithmetic overflow rejected.
        assert!(check_output_budget(u32::MAX, u32::MAX, 4, true).is_err());
        // Reasonable 4K RGBA 8-bit (~33 MB) allowed.
        assert!(check_output_budget(3840, 2160, 4, false).is_ok());
    }
}
