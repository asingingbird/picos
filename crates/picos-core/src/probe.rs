use std::fs::File;
use std::io::{BufRead, BufReader, Seek};
use std::path::Path;

use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};
use serde::Serialize;

use crate::{Error, ImageFormat, Result, animation, avif};

/// What picos knows about an image before decoding its pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub format: ImageFormat,
    /// Width in pixels as displayed, after applying the EXIF orientation.
    pub width: u32,
    /// Height in pixels as displayed, after applying the EXIF orientation.
    pub height: u32,
    /// Orientation as an EXIF value, 1 (none) to 8. For AVIF, the
    /// equivalent of its rotation and mirroring properties.
    pub orientation: u8,
    pub file_size: u64,
    /// A GIF with two or more frames, or a WebP with an animation.
    pub animated: bool,
}

/// Reads the format, dimensions, and orientation of an image file without
/// decoding its pixels.
pub fn probe_file(path: &Path) -> Result<ImageInfo> {
    let file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    let format = ImageFormat::detect(reader.fill_buf()?).ok_or(Error::UnsupportedFormat)?;
    let animated = is_animated(format, &mut reader)?;

    let (orientation, (stored_width, stored_height)) = if format == ImageFormat::Avif {
        let header = avif::read_header(&avif::read_all(reader)?)?;
        (header.orientation, (header.width, header.height))
    } else {
        let mut decoder =
            ImageReader::with_format(reader, format.to_image_format()).into_decoder()?;
        (decoder.orientation()?, decoder.dimensions())
    };
    let (width, height) = if swaps_axes(orientation) {
        (stored_height, stored_width)
    } else {
        (stored_width, stored_height)
    };

    Ok(ImageInfo {
        format,
        width,
        height,
        orientation: orientation.to_exif(),
        file_size,
        animated,
    })
}

/// Whether the file `reader` starts with is animated. Leaves `reader` at
/// the start of the file.
fn is_animated(format: ImageFormat, reader: &mut BufReader<File>) -> Result<bool> {
    Ok(match format {
        ImageFormat::Gif => {
            let frames = animation::gif_frame_count(reader, 2)?;
            reader.rewind()?;
            frames >= 2
        }
        ImageFormat::Webp => animation::webp_is_animated(reader.fill_buf()?),
        _ => false,
    })
}

/// Whether applying `orientation` turns a W×H image into an H×W one.
pub(crate) fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat as CrateFormat, RgbImage};

    use super::*;

    /// Encodes a solid JPEG of the given stored size.
    pub(crate) fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(
            width,
            height,
            image::Rgb([200, 120, 40]),
        ));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, CrateFormat::Jpeg).unwrap();
        bytes.into_inner()
    }

    /// Inserts a minimal big-endian EXIF APP1 segment carrying only the
    /// orientation tag right after the JPEG start-of-image marker.
    pub(crate) fn with_exif_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"MM\0\x2a\0\0\0\x08"); // header, IFD at offset 8
        tiff.extend_from_slice(&1u16.to_be_bytes()); // one entry
        tiff.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation tag
        tiff.extend_from_slice(&3u16.to_be_bytes()); // type SHORT
        tiff.extend_from_slice(&1u32.to_be_bytes()); // count
        tiff.extend_from_slice(&[0, orientation, 0, 0]); // value, left-aligned
        tiff.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
        with_exif(jpeg, &tiff)
    }

    /// Inserts an EXIF APP1 segment holding `tiff` (TIFF-structured EXIF
    /// data) right after the JPEG start-of-image marker.
    pub(crate) fn with_exif(jpeg: &[u8], tiff: &[u8]) -> Vec<u8> {
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(tiff);
        let length = u16::try_from(payload.len() + 2).unwrap();

        let mut out = jpeg[..2].to_vec(); // SOI
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&payload);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn probe_bytes(name: &str, bytes: &[u8]) -> Result<ImageInfo> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        probe_file(&path)
    }

    #[test]
    fn reports_stored_size_without_orientation() {
        let info = probe_bytes("plain.jpg", &jpeg_bytes(64, 32)).unwrap();
        assert_eq!(info.format, ImageFormat::Jpeg);
        assert_eq!((info.width, info.height), (64, 32));
        assert_eq!(info.orientation, 1);
    }

    #[test]
    fn rotated_orientation_swaps_reported_size() {
        for (orientation, expected) in [(6, (32, 64)), (8, (32, 64)), (3, (64, 32))] {
            let bytes = with_exif_orientation(&jpeg_bytes(64, 32), orientation);
            let info = probe_bytes("rotated.jpg", &bytes).unwrap();
            assert_eq!(info.orientation, orientation);
            assert_eq!(
                (info.width, info.height),
                expected,
                "orientation {orientation}"
            );
        }
    }

    #[test]
    fn mislabeled_file_is_probed_by_content() {
        let info = probe_bytes("actually_jpeg.png", &jpeg_bytes(8, 8)).unwrap();
        assert_eq!(info.format, ImageFormat::Jpeg);
    }

    #[test]
    fn non_image_is_rejected() {
        let error = probe_bytes("notes.jpg", b"not an image at all").unwrap_err();
        assert!(matches!(error, Error::UnsupportedFormat), "{error:?}");
    }

    #[test]
    fn animated_gif_and_webp_are_reported() {
        use crate::animation::tests::{animated_webp_bytes, gif_bytes, still_webp_bytes};

        let gif = probe_bytes("moving.gif", &gif_bytes(3)).unwrap();
        assert_eq!(gif.format, ImageFormat::Gif);
        assert_eq!((gif.width, gif.height), (16, 8));
        assert!(gif.animated);
        assert!(!probe_bytes("still.gif", &gif_bytes(1)).unwrap().animated);

        let webp = probe_bytes("moving.webp", &animated_webp_bytes(2)).unwrap();
        assert_eq!(webp.format, ImageFormat::Webp);
        assert_eq!((webp.width, webp.height), (12, 10));
        assert!(webp.animated);
        assert!(
            !probe_bytes("still.webp", &still_webp_bytes())
                .unwrap()
                .animated
        );

        assert!(
            !probe_bytes("photo.jpg", &jpeg_bytes(8, 8))
                .unwrap()
                .animated
        );
    }

    #[test]
    fn avif_is_probed_by_content_with_its_orientation() {
        use crate::avif::tests::{QUADRANTS, TRANSVERSE};

        let info = probe_bytes("turned.avif", TRANSVERSE).unwrap();
        assert_eq!(info.format, ImageFormat::Avif);
        assert_eq!((info.width, info.height), (48, 64));
        assert_eq!(info.orientation, 7);
        assert!(!info.animated);

        let info = probe_bytes("mislabeled.jpg", QUADRANTS).unwrap();
        assert_eq!(info.format, ImageFormat::Avif);
        assert_eq!((info.width, info.height, info.orientation), (64, 48, 1));
    }
}
