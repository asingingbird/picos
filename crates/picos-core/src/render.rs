//! Decoding, resizing, and encoding images for display.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek};
use std::path::Path;

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{self, PngEncoder};
use image::metadata::Orientation;
use image::{
    DynamicImage, GrayImage, ImageDecoder, ImageEncoder, ImageError, ImageReader, RgbImage,
};
use jpeg_decoder::PixelFormat;

use crate::format::RawFormat;
use crate::{Error, ImageFormat, Result, avif, heif, icc, jxl, raw};

/// How a rendition is encoded for the webview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    Jpeg {
        quality: u8,
    },
    /// PNG with the fastest compression setting; used for images with alpha.
    Png,
    /// Uncompressed 8-bit RGBA, row-major, no header. It cannot carry a
    /// color profile; only the bench reads it.
    RawRgba8,
}

/// Pixels decoded from a file, and the color profile they are in.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub image: DynamicImage,
    /// The file's embedded ICC profile, when it describes RGB pixels
    /// (`icc::describes_rgb`); `None` means sRGB. JPEG and PNG encodings
    /// embed it, so the webview converts the colors as it does for the
    /// original file (DESIGN.md §6.1, item 7).
    pub icc_profile: Option<Vec<u8>>,
}

/// Encoded pixels ready to send to the webview.
#[derive(Debug, Clone)]
pub struct Encoded {
    pub width: u32,
    pub height: u32,
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
}

/// JPEG quality for display renditions: visually lossless at screen size
/// and several times smaller than PNG.
pub const DISPLAY_JPEG_QUALITY: u8 = 90;

/// JPEG quality for thumbnails: small files, and artifacts are invisible at
/// thumbnail size.
pub const THUMBNAIL_JPEG_QUALITY: u8 = 80;

/// Decodes `path` into pixels with its orientation applied, and reads its
/// color profile. The format is detected from the content, not the name,
/// except for RAW files that start like any TIFF
/// ([`ImageFormat::detect_named`]). A RAW file decodes to its largest
/// embedded JPEG preview; an HEIF file through the system's decoder
/// (`heif.rs`).
pub fn decode_file(path: &Path) -> Result<Decoded> {
    let mut reader = BufReader::new(File::open(path)?);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    match format {
        ImageFormat::Avif => {
            let data = avif::read_all(reader)?;
            return Ok(Decoded {
                image: avif::decode(&data)?,
                icc_profile: avif::icc_profile(&data)
                    .filter(|profile| icc::describes_rgb(profile))
                    .map(<[u8]>::to_vec),
            });
        }
        ImageFormat::Jxl => {
            let (image, icc_profile) = jxl::decode(reader)?;
            return Ok(Decoded { image, icc_profile });
        }
        ImageFormat::Heif => {
            let (image, icc_profile) = heif::decode(path, reader)?;
            return Ok(Decoded { image, icc_profile });
        }
        ImageFormat::Raw(raw) => return decode_preview(&mut reader, raw),
        ImageFormat::Video(_) => return Err(Error::UnsupportedFormat),
        _ => {}
    }
    let (mut decoder, icc_profile) = open_decoder(reader, format)?;
    let orientation = decoder.orientation()?;
    let icc_profile = icc_profile.filter(|profile| icc::describes_rgb(profile));
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(Decoded { image, icc_profile })
}

/// Decodes the preview [`raw::find_preview`] picks in the RAW file
/// `reader` holds, turned as the RAW file says.
fn decode_preview<R: Read + Seek>(reader: &mut R, format: RawFormat) -> Result<Decoded> {
    let preview = raw::find_preview(reader, format)?;
    let jpeg = raw::read_preview(reader, &preview)?;
    let mut decoder = JpegDecoder::new(Cursor::new(jpeg))?;
    decoder.set_limits(image::Limits::default())?;
    let icc_profile = decoder
        .icc_profile()
        .ok()
        .flatten()
        .filter(|profile| icc::describes_rgb(profile));
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(preview.orientation);
    Ok(Decoded { image, icc_profile })
}

/// A decoder for the image file `reader` holds (not AVIF, JPEG XL, or
/// RAW), and the ICC profile the file embeds: a TIFF's read directly
/// (`icc::tiff_profile`), any other by the decoder. A damaged profile
/// counts as none.
pub(crate) fn open_decoder(
    mut reader: BufReader<File>,
    format: ImageFormat,
) -> Result<(impl ImageDecoder, Option<Vec<u8>>)> {
    let image_format = format.to_image_format().ok_or(Error::UnsupportedFormat)?;
    let tiff = if format == ImageFormat::Tiff {
        Some(icc::tiff_profile(&mut reader)?)
    } else {
        None
    };
    let mut decoder = ImageReader::with_format(reader, image_format).into_decoder()?;
    let profile = match tiff {
        Some(profile) => profile,
        None => decoder.icc_profile().ok().flatten(),
    };
    Ok((decoder, profile))
}

/// The largest size inside `max_width` × `max_height` with the aspect ratio
/// of `width` × `height`. Never larger than the source and never zero.
pub fn fit_within(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let scale = f64::min(
        f64::from(max_width) / f64::from(width),
        f64::from(max_height) / f64::from(height),
    );
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (scaled(width), scaled(height))
}

/// Resizes `image` to exactly `width` × `height` with a Lanczos3 filter.
pub fn resize(image: &DynamicImage, width: u32, height: u32) -> Result<DynamicImage> {
    // Display renditions are 8-bit; converting first also keeps the resizer
    // on its fastest SIMD paths.
    let source = to_8bit(image, image.color().has_alpha());
    let mut target = DynamicImage::new(width, height, source.color());
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new().resize(&*source, &mut target, &options)?;
    Ok(target)
}

/// `image` as 8-bit RGBA or RGB, converted only when it is not already.
pub(crate) fn into_8bit(image: DynamicImage) -> DynamicImage {
    match image {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_) => image,
        _ if image.color().has_alpha() => DynamicImage::ImageRgba8(image.to_rgba8()),
        _ => DynamicImage::ImageRgb8(image.to_rgb8()),
    }
}

/// `image` as 8-bit RGBA (`alpha`) or RGB, borrowed when it already is, so a
/// full-size image is not copied for nothing.
fn to_8bit(image: &DynamicImage, alpha: bool) -> Cow<'_, DynamicImage> {
    match (image, alpha) {
        (DynamicImage::ImageRgba8(_), true) | (DynamicImage::ImageRgb8(_), false) => {
            Cow::Borrowed(image)
        }
        (_, true) => Cow::Owned(DynamicImage::ImageRgba8(image.to_rgba8())),
        (_, false) => Cow::Owned(DynamicImage::ImageRgb8(image.to_rgb8())),
    }
}

/// JPEG for opaque images, fast PNG for images with an alpha channel.
pub fn default_encoding(image: &DynamicImage) -> Encoding {
    if image.color().has_alpha() {
        Encoding::Png
    } else {
        Encoding::Jpeg {
            quality: DISPLAY_JPEG_QUALITY,
        }
    }
}

/// Encodes `image` as 8-bit pixels in the requested encoding. JPEG and PNG
/// embed `icc_profile`, the profile the pixels are in (`None` for sRGB).
pub fn encode(
    image: &DynamicImage,
    icc_profile: Option<&[u8]>,
    encoding: Encoding,
) -> Result<Encoded> {
    let (width, height) = (image.width(), image.height());
    let (mime_type, bytes) = match encoding {
        Encoding::Jpeg { quality } => {
            let mut out = Cursor::new(Vec::new());
            let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
            embed(&mut encoder, icc_profile)?;
            to_8bit(image, false).write_with_encoder(encoder)?;
            ("image/jpeg", out.into_inner())
        }
        Encoding::Png => {
            let mut out = Cursor::new(Vec::new());
            let mut encoder = PngEncoder::new_with_quality(
                &mut out,
                png::CompressionType::Fast,
                png::FilterType::Sub,
            );
            embed(&mut encoder, icc_profile)?;
            to_8bit(image, image.color().has_alpha()).write_with_encoder(encoder)?;
            ("image/png", out.into_inner())
        }
        Encoding::RawRgba8 => ("application/octet-stream", image.to_rgba8().into_raw()),
    };
    Ok(Encoded {
        width,
        height,
        mime_type,
        bytes,
    })
}

/// Has `encoder` embed `icc_profile`, if any.
fn embed(encoder: &mut impl ImageEncoder, icc_profile: Option<&[u8]>) -> Result<()> {
    if let Some(profile) = icc_profile {
        encoder
            .set_icc_profile(profile.to_vec())
            .map_err(ImageError::Unsupported)?;
    }
    Ok(())
}

/// Decodes `path`, fits it inside `max_width` × `max_height`, and encodes
/// it. `encoding` defaults to [`default_encoding`]. Display renditions
/// decode JPEGs at full size: decoding at a reduced DCT scale with
/// `jpeg-decoder` measured no faster (`examples/jpeg_scaling.rs`), and only
/// thumbnails need its memory savings.
pub fn render_file(
    path: &Path,
    max_width: u32,
    max_height: u32,
    encoding: Option<Encoding>,
) -> Result<Encoded> {
    render(decode_file(path)?, max_width, max_height, encoding)
}

/// Fits `decoded` inside `max_width` × `max_height` and encodes it, in its
/// color profile. `encoding` defaults to [`default_encoding`].
pub fn render(
    decoded: Decoded,
    max_width: u32,
    max_height: u32,
    encoding: Option<Encoding>,
) -> Result<Encoded> {
    let Decoded { image, icc_profile } = fit(decoded, max_width, max_height)?;
    let encoding = encoding.unwrap_or_else(|| default_encoding(&image));
    encode(&image, icc_profile.as_deref(), encoding)
}

/// Decodes `path` and fits it inside `side` × `side`: JPEG at
/// [`THUMBNAIL_JPEG_QUALITY`] for opaque images, fast PNG for images with
/// an alpha channel.
pub fn render_thumbnail(path: &Path, side: u32) -> Result<Encoded> {
    let decoded = match decode_jpeg_reduced(path, side)? {
        Some(decoded) => decoded,
        None => fit(decode_file(path)?, side, side)?,
    };
    let Decoded { image, icc_profile } = decoded;
    let encoding = if image.color().has_alpha() {
        Encoding::Png
    } else {
        Encoding::Jpeg {
            quality: THUMBNAIL_JPEG_QUALITY,
        }
    };
    encode(&image, icc_profile.as_deref(), encoding)
}

/// Decodes the 8-bit gray or color JPEG at `path`, or the preview of the
/// RAW file at `path`, at the smallest DCT scale (1/8, 1/4, 1/2, or full)
/// whose size still covers its fit inside `side` × `side`, then fits it
/// and applies its orientation. A 24 MP photo's thumbnail is then decoded
/// into about 1 MB of pixels instead of 72 MB, faster for baseline JPEGs
/// and about 10 % slower for progressive ones (docs/perf/p1.md,
/// "Thumbnails at reduced scale"). `None` for any other file, which takes
/// the full path instead: other formats, JPEGs whose pixels are not 8-bit
/// gray or RGB (CMYK, or more than 8 bits), and JPEGs jpeg-decoder fails
/// on.
fn decode_jpeg_reduced(path: &Path, side: u32) -> Result<Option<Decoded>> {
    let mut reader = BufReader::new(File::open(path)?);
    match ImageFormat::detect_named(reader.fill_buf()?, path) {
        Some(ImageFormat::Jpeg) => jpeg_reduced(reader, side, None),
        Some(ImageFormat::Raw(raw)) => {
            let preview = raw::find_preview(&mut reader, raw)?;
            let jpeg = raw::read_preview(&mut reader, &preview)?;
            jpeg_reduced(Cursor::new(jpeg), side, Some(preview.orientation))
        }
        _ => Ok(None),
    }
}

/// [`decode_jpeg_reduced`] for the JPEG `reader` holds, turned by
/// `orientation` when given, else by its own EXIF orientation.
fn jpeg_reduced(
    reader: impl Read,
    side: u32,
    orientation: Option<Orientation>,
) -> Result<Option<Decoded>> {
    const MAX_REDUCED_DECODE_BYTES: usize = 512 * 1024 * 1024;
    const MAX_PROGRESSIVE_COEFF_BYTES: u64 = 256 * 1024 * 1024;

    let mut decoder = jpeg_decoder::Decoder::new(reader);
    decoder.set_max_decoding_buffer_size(MAX_REDUCED_DECODE_BYTES);
    let Some(info) = decoder.read_info().ok().and_then(|()| decoder.info()) else {
        return Ok(None);
    };
    if !matches!(info.pixel_format, PixelFormat::L8 | PixelFormat::RGB24) {
        return Ok(None);
    }
    // A square fits the same whichever way the orientation turns the image.
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let channels: u64 = if info.pixel_format == PixelFormat::L8 {
        1
    } else {
        3
    };
    // Progressive JPEGs allocate full-resolution `i16` DCT coefficient planes
    // before downscaling, bypassing `scale()`. Fall back to `decode_file`
    // (which enforces `image::Limits::default()`) when those planes would blow
    // the memory budget.
    if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive {
        let aligned_w = u64::from(width).div_ceil(16) * 16;
        let aligned_h = u64::from(height).div_ceil(16) * 16;
        let coeff_bytes = aligned_w
            .checked_mul(aligned_h)
            .and_then(|px| px.checked_mul(channels))
            .and_then(|s| s.checked_mul(2));
        if coeff_bytes.is_none_or(|b| b > MAX_PROGRESSIVE_COEFF_BYTES) {
            return Ok(None);
        }
    }
    let (fitted_width, fitted_height) = fit_within(width, height, side, side);
    let (covering_width, covering_height) = [1, 2, 4, 8]
        .into_iter()
        .map(|eighths| {
            (
                (width * eighths).div_ceil(8),
                (height * eighths).div_ceil(8),
            )
        })
        .find(|&(w, h)| w >= fitted_width && h >= fitted_height)
        .unwrap_or((width, height));
    let (Ok(covering_width), Ok(covering_height)) = (
        u16::try_from(covering_width),
        u16::try_from(covering_height),
    ) else {
        return Ok(None);
    };
    let Ok((scaled_width, scaled_height)) = decoder.scale(covering_width, covering_height) else {
        return Ok(None);
    };
    let Ok(pixels) = decoder.decode() else {
        return Ok(None);
    };

    let (scaled_width, scaled_height) = (u32::from(scaled_width), u32::from(scaled_height));
    let image = if info.pixel_format == PixelFormat::L8 {
        GrayImage::from_raw(scaled_width, scaled_height, pixels).map(DynamicImage::ImageLuma8)
    } else {
        RgbImage::from_raw(scaled_width, scaled_height, pixels).map(DynamicImage::ImageRgb8)
    };
    let Some(image) = image else {
        return Ok(None);
    };
    let mut image = if (scaled_width, scaled_height) == (fitted_width, fitted_height) {
        image
    } else {
        resize(&image, fitted_width, fitted_height)?
    };
    let orientation = orientation.unwrap_or_else(|| {
        decoder
            .exif_data()
            .and_then(Orientation::from_exif_chunk)
            .unwrap_or(Orientation::NoTransforms)
    });
    image.apply_orientation(orientation);
    let icc_profile = decoder
        .icc_profile()
        .filter(|profile| icc::describes_rgb(profile));
    Ok(Some(Decoded { image, icc_profile }))
}

/// `decoded` fitted inside `max_width` × `max_height`.
fn fit(decoded: Decoded, max_width: u32, max_height: u32) -> Result<Decoded> {
    let (width, height) = fit_within(
        decoded.image.width(),
        decoded.image.height(),
        max_width,
        max_height,
    );
    // A full-resolution request keeps the decoded pixels instead of a copy.
    if (width, height) == (decoded.image.width(), decoded.image.height()) {
        Ok(decoded)
    } else {
        Ok(Decoded {
            image: resize(&decoded.image, width, height)?,
            icc_profile: decoded.icc_profile,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use image::{Luma, Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;
    use crate::icc::tests::{profile, rgb_profile, text_description, with_header};
    use crate::probe::tests::{jpeg_bytes, with_exif_orientation};

    /// Writes `image` to `path` as a PNG with `icc` embedded.
    pub(crate) fn write_tagged_png(path: &Path, image: DynamicImage, icc: Vec<u8>) {
        let mut encoder = PngEncoder::new(File::create(path).unwrap());
        encoder.set_icc_profile(icc).unwrap();
        image.write_with_encoder(encoder).unwrap();
    }

    /// The ICC profile embedded in an encoded JPEG or PNG.
    pub(crate) fn embedded_profile(encoded: &Encoded) -> Option<Vec<u8>> {
        ImageReader::new(Cursor::new(&encoded.bytes))
            .with_guessed_format()
            .unwrap()
            .into_decoder()
            .unwrap()
            .icc_profile()
            .unwrap()
    }

    #[test]
    fn fit_keeps_aspect_ratio_and_never_upscales() {
        assert_eq!(fit_within(6000, 4000, 1500, 1500), (1500, 1000));
        assert_eq!(fit_within(4000, 6000, 1500, 1500), (1000, 1500));
        assert_eq!(fit_within(800, 600, 1500, 1500), (800, 600));
        assert_eq!(fit_within(10_000, 1, 100, 100), (100, 1));
    }

    #[test]
    fn render_applies_orientation_before_fitting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        std::fs::write(&path, with_exif_orientation(&jpeg_bytes(400, 200), 6)).unwrap();

        let encoded = render_file(&path, 100, 100, None).unwrap();
        assert_eq!((encoded.width, encoded.height), (50, 100));
        assert_eq!(encoded.mime_type, "image/jpeg");
        let decoded = image::load_from_memory(&encoded.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (50, 100));
    }

    #[test]
    fn alpha_images_default_to_png_and_keep_transparency() {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 20, Rgba([0, 0, 255, 0])));
        let resized = resize(&image, 20, 10).unwrap();
        let encoded = encode(&resized, None, default_encoding(&resized)).unwrap();
        assert_eq!(encoded.mime_type, "image/png");
        let decoded = image::load_from_memory(&encoded.bytes).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (20, 10));
        assert_eq!(decoded.get_pixel(10, 5)[3], 0);
    }

    #[test]
    fn jpeg_thumbnails_decode_reduced_with_their_colors_and_profile() {
        let dir = tempfile::tempdir().unwrap();
        let icc = rgb_profile("Display P3");
        let path = dir.path().join("p3.jpg");
        let mut encoder = JpegEncoder::new_with_quality(File::create(&path).unwrap(), 90);
        encoder.set_icc_profile(icc.clone()).unwrap();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(1200, 800, Rgb([200, 120, 40])))
            .write_with_encoder(encoder)
            .unwrap();

        let reduced = decode_jpeg_reduced(&path, 256)
            .unwrap()
            .expect("an RGB JPEG");
        assert_eq!((reduced.image.width(), reduced.image.height()), (256, 171));
        assert_eq!(reduced.icc_profile.as_ref(), Some(&icc));
        let [r, g, b] = reduced.image.to_rgb8().get_pixel(128, 85).0;
        let near = |value: u8, expected: u8| value.abs_diff(expected) <= 3;
        assert!(
            near(r, 200) && near(g, 120) && near(b, 40),
            "{:?}",
            [r, g, b]
        );
        let thumbnail = render_thumbnail(&path, 256).unwrap();
        assert_eq!(embedded_profile(&thumbnail), Some(icc));

        // Every other format takes the full path.
        let png = dir.path().join("plain.png");
        RgbImage::from_pixel(600, 400, Rgb([1, 2, 3]))
            .save(&png)
            .unwrap();
        assert!(decode_jpeg_reduced(&png, 256).unwrap().is_none());
        assert_eq!(render_thumbnail(&png, 256).unwrap().width, 256);
    }

    #[test]
    fn renditions_and_thumbnails_keep_the_profile_of_rgb_images() {
        let dir = tempfile::tempdir().unwrap();
        let icc = rgb_profile("Display P3");
        let opaque = dir.path().join("p3.png");
        let image = RgbImage::from_pixel(400, 200, Rgb([255, 90, 0]));
        write_tagged_png(&opaque, image.into(), icc.clone());
        let clear = dir.path().join("p3-alpha.png");
        let image = RgbaImage::from_pixel(300, 100, Rgba([255, 90, 0, 128]));
        write_tagged_png(&clear, image.into(), icc.clone());

        let display = render_file(&opaque, 100, 100, None).unwrap();
        assert_eq!(display.mime_type, "image/jpeg");
        assert_eq!(embedded_profile(&display), Some(icc.clone()));
        let full = render_file(&opaque, u32::MAX, u32::MAX, Some(Encoding::Png)).unwrap();
        assert_eq!((full.width, full.mime_type), (400, "image/png"));
        assert_eq!(embedded_profile(&full), Some(icc.clone()));
        let thumbnail = render_thumbnail(&opaque, 64).unwrap();
        assert_eq!(embedded_profile(&thumbnail), Some(icc.clone()));
        let thumbnail = render_thumbnail(&clear, 64).unwrap();
        assert_eq!(thumbnail.mime_type, "image/png");
        assert_eq!(embedded_profile(&thumbnail), Some(icc));

        let plain = dir.path().join("plain.jpg");
        std::fs::write(&plain, jpeg_bytes(400, 200)).unwrap();
        let display = render_file(&plain, 100, 100, None).unwrap();
        assert_eq!(embedded_profile(&display), None);
    }

    #[test]
    fn profiles_that_do_not_describe_rgb_pixels_are_dropped() {
        // Renditions are RGB, so a gray profile would misdescribe them.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gray.png");
        let gray = profile(&[(b"desc", text_description("Gray Gamma 2.2"))]);
        let gray = with_header(&gray, b"mntr", b"GRAY");
        let image = image::ImageBuffer::<Luma<u16>, _>::from_pixel(40, 20, Luma([40_000]));
        write_tagged_png(&path, DynamicImage::ImageLuma16(image), gray);

        assert_eq!(decode_file(&path).unwrap().icc_profile, None);
        let display = render_file(&path, 20, 20, None).unwrap();
        assert_eq!(embedded_profile(&display), None);
    }

    #[test]
    fn raw_rgba_has_four_bytes_per_pixel() {
        let image = DynamicImage::ImageRgb8(image::RgbImage::new(7, 3));
        let encoded = encode(&image, None, Encoding::RawRgba8).unwrap();
        assert_eq!(encoded.bytes.len(), 7 * 3 * 4);
    }

    #[test]
    fn thumbnails_fit_a_square_and_apply_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        std::fs::write(&path, with_exif_orientation(&jpeg_bytes(400, 200), 6)).unwrap();

        let thumbnail = render_thumbnail(&path, 64).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (32, 64));
        assert_eq!(thumbnail.mime_type, "image/jpeg");
        let decoded = image::load_from_memory(&thumbnail.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (32, 64));

        // Small images are not enlarged.
        let small = dir.path().join("small.jpg");
        std::fs::write(&small, jpeg_bytes(20, 10)).unwrap();
        let thumbnail = render_thumbnail(&small, 64).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (20, 10));
    }

    #[test]
    fn thumbnails_of_alpha_images_are_png_and_keep_transparency() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clear.png");
        RgbaImage::from_pixel(300, 100, Rgba([0, 0, 255, 0]))
            .save(&path)
            .unwrap();

        let thumbnail = render_thumbnail(&path, 60).unwrap();
        assert_eq!(thumbnail.mime_type, "image/png");
        let decoded = image::load_from_memory(&thumbnail.bytes)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (60, 20));
        assert_eq!(decoded.get_pixel(30, 10)[3], 0);
    }

    #[test]
    fn avif_renders_oriented() {
        use crate::avif::tests::{ALPHA, TRANSVERSE};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("turned.avif");
        std::fs::write(&path, TRANSVERSE).unwrap();
        let encoded = render_file(&path, 24, 24, None).unwrap();
        assert_eq!((encoded.width, encoded.height), (18, 24));
        assert_eq!(encoded.mime_type, "image/jpeg");
        // Displayed with lime at the top left, as libheif shows it.
        let decoded = image::load_from_memory(&encoded.bytes).unwrap().to_rgb8();
        let [r, g, b] = decoded.get_pixel(1, 1).0;
        assert!(g > 200 && r < 60 && b < 60, "{:?}", [r, g, b]);

        let path = dir.path().join("alpha.avif");
        std::fs::write(&path, ALPHA).unwrap();
        let thumbnail = render_thumbnail(&path, 16).unwrap();
        assert_eq!(thumbnail.mime_type, "image/png");
        assert_eq!((thumbnail.width, thumbnail.height), (16, 16));
    }

    /// The dominant channel at each corner of `image`: top-left, top-right,
    /// bottom-left, bottom-right.
    fn corners(image: &DynamicImage) -> String {
        let image = image.to_rgb8();
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .into_iter()
            .map(|(x, y)| match image.get_pixel(x, y).0 {
                [r, g, b] if r > 180 && g < 80 && b < 80 => 'r',
                [r, g, b] if g > 180 && r < 80 && b < 80 => 'g',
                [r, g, b] if b > 180 && r < 80 && g < 80 => 'b',
                _ => '?',
            })
            .collect()
    }

    #[test]
    fn raw_files_show_their_preview_upright() {
        use crate::raw::tests::{cr3, nef};

        let dir = tempfile::tempdir().unwrap();
        // Stored with red at the top left and turned a quarter clockwise:
        // red at the top right, lime at the bottom left.
        let path = dir.path().join("DSC_0001.NEF");
        std::fs::write(&path, nef()).unwrap();
        let decoded = decode_file(&path).unwrap();
        assert_eq!((decoded.image.width(), decoded.image.height()), (48, 64));
        assert_eq!(corners(&decoded.image), "brgb");

        // The thumbnail takes the reduced-scale path with the RAW's own
        // orientation, which its preview does not carry.
        let thumbnail = render_thumbnail(&path, 32).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (24, 32));
        let thumbnail = image::load_from_memory(&thumbnail.bytes).unwrap();
        assert_eq!(corners(&thumbnail), "brgb");

        // Upside down.
        let path = dir.path().join("IMG_0001.CR3");
        std::fs::write(&path, cr3()).unwrap();
        let decoded = decode_file(&path).unwrap();
        assert_eq!(corners(&decoded.image), "gbbr");
    }

    #[test]
    fn jxl_renders_upright_with_its_profile() {
        use crate::jxl::tests::{QUADRANTS_ROTATED, SWAPPED};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("turned.jxl");
        std::fs::write(&path, QUADRANTS_ROTATED).unwrap();
        let thumbnail = render_thumbnail(&path, 32).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (24, 32));
        let thumbnail = image::load_from_memory(&thumbnail.bytes).unwrap();
        assert_eq!(corners(&thumbnail), "brgb");

        // Renditions carry the profile, which the webview applies.
        let path = dir.path().join("swapped.jxl");
        std::fs::write(&path, SWAPPED).unwrap();
        let encoded = render_file(&path, 8, 8, None).unwrap();
        let mut decoder = JpegDecoder::new(Cursor::new(&encoded.bytes)).unwrap();
        let profile = decoder.icc_profile().unwrap().unwrap();
        assert_eq!(
            icc::profile_description(&profile).as_deref(),
            Some("picos red-blue swap")
        );
    }

    #[test]
    fn progressive_oversized_jpeg_thumbnail_is_refused() {
        // Minimal progressive JPEG (SOF2) declaring 65535 × 65535 3-channel
        // dimensions (~12.8 GB decoded) so the thumbnail reduced-decode path
        // must refuse it against the 512 MiB cap without OOMing.
        let mut bomb = Vec::new();
        bomb.extend_from_slice(&[0xFF, 0xD8]); // SOI
        bomb.extend_from_slice(&[
            0xFF, 0xC2, // SOF2 (progressive)
            0x00, 0x11, // length = 17
            0x08, // 8-bit precision
            0xFF, 0xFF, // height = 65535
            0xFF, 0xFF, // width = 65535
            0x03, // 3 components
            0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01,
        ]);
        bomb.extend_from_slice(&[0xFF, 0xD9]); // EOI

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.jpg");
        std::fs::write(&path, &bomb).unwrap();
        assert!(render_thumbnail(&path, 256).is_err());
        assert!(decode_file(&path).is_err());
    }
}
