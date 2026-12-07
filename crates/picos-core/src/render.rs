//! Decoding, resizing, and encoding images for display.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor};
use std::path::Path;

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{self, PngEncoder};
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::{Error, ImageFormat, Result, avif};

/// How a rendition is encoded for the webview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    Jpeg {
        quality: u8,
    },
    /// PNG with the fastest compression setting; used for images with alpha.
    Png,
    /// Uncompressed 8-bit RGBA, row-major, no header.
    RawRgba8,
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

/// Decodes `path` into pixels with its orientation applied. The format is
/// detected from the content, not the name.
pub fn decode_file(path: &Path) -> Result<DynamicImage> {
    let mut reader = BufReader::new(File::open(path)?);
    let format = ImageFormat::detect(reader.fill_buf()?).ok_or(Error::UnsupportedFormat)?;
    if format == ImageFormat::Avif {
        return avif::decode(&avif::read_all(reader)?);
    }
    let mut decoder = ImageReader::with_format(reader, format.to_image_format()).into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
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

/// Encodes `image` as 8-bit pixels in the requested encoding.
pub fn encode(image: &DynamicImage, encoding: Encoding) -> Result<Encoded> {
    let (width, height) = (image.width(), image.height());
    let (mime_type, bytes) = match encoding {
        Encoding::Jpeg { quality } => {
            let mut out = Cursor::new(Vec::new());
            to_8bit(image, false)
                .write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))?;
            ("image/jpeg", out.into_inner())
        }
        Encoding::Png => {
            let mut out = Cursor::new(Vec::new());
            let encoder = PngEncoder::new_with_quality(
                &mut out,
                png::CompressionType::Fast,
                png::FilterType::Sub,
            );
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

/// Decodes `path`, fits it inside `max_width` × `max_height`, and encodes
/// it. `encoding` defaults to [`default_encoding`].
pub fn render_file(
    path: &Path,
    max_width: u32,
    max_height: u32,
    encoding: Option<Encoding>,
) -> Result<Encoded> {
    let image = decode_fitted(path, max_width, max_height)?;
    let encoding = encoding.unwrap_or_else(|| default_encoding(&image));
    encode(&image, encoding)
}

/// Decodes `path` and fits it inside `side` × `side`: JPEG at
/// [`THUMBNAIL_JPEG_QUALITY`] for opaque images, fast PNG for images with
/// an alpha channel.
pub fn render_thumbnail(path: &Path, side: u32) -> Result<Encoded> {
    let image = decode_fitted(path, side, side)?;
    let encoding = if image.color().has_alpha() {
        Encoding::Png
    } else {
        Encoding::Jpeg {
            quality: THUMBNAIL_JPEG_QUALITY,
        }
    };
    encode(&image, encoding)
}

/// Decodes `path` with its orientation applied and fits it inside
/// `max_width` × `max_height`. JPEGs are decoded at full size: decoding at
/// a reduced DCT scale with `jpeg-decoder` measured no faster
/// (`examples/jpeg_scaling.rs`).
fn decode_fitted(path: &Path, max_width: u32, max_height: u32) -> Result<DynamicImage> {
    let image = decode_file(path)?;
    let (width, height) = fit_within(image.width(), image.height(), max_width, max_height);
    // A full-resolution request keeps the decoded pixels instead of a copy.
    if (width, height) == (image.width(), image.height()) {
        Ok(image)
    } else {
        resize(&image, width, height)
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::probe::tests::{jpeg_bytes, with_exif_orientation};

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
        let encoded = encode(&resized, default_encoding(&resized)).unwrap();
        assert_eq!(encoded.mime_type, "image/png");
        let decoded = image::load_from_memory(&encoded.bytes).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (20, 10));
        assert_eq!(decoded.get_pixel(10, 5)[3], 0);
    }

    #[test]
    fn raw_rgba_has_four_bytes_per_pixel() {
        let image = DynamicImage::ImageRgb8(image::RgbImage::new(7, 3));
        let encoded = encode(&image, Encoding::RawRgba8).unwrap();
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
}
