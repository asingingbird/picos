use std::fs::File;
use std::io::{BufRead, BufReader, Seek};
use std::path::Path;

use image::ImageDecoder;
use image::metadata::Orientation;
use serde::Serialize;

use crate::{
    Error, ImageFormat, MotionKind, MotionSource, Result, VideoInfo, animation, avif, heif, icc,
    jxl, motion, raw, video,
};

/// What picos knows about an image or video before decoding its pixels.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub format: ImageFormat,
    /// Width in pixels as displayed, after applying the EXIF orientation.
    pub width: u32,
    /// Height in pixels as displayed, after applying the EXIF orientation.
    pub height: u32,
    /// Orientation as an EXIF value, 1 (none) to 8. For AVIF, the
    /// equivalent of its rotation and mirroring properties; for a RAW file,
    /// the orientation it records for its preview.
    pub orientation: u8,
    pub file_size: u64,
    /// A GIF with two or more frames, or a WebP with an animation.
    pub animated: bool,
    /// The file embeds an ICC profile for its RGB pixels, which picos keeps
    /// in every copy it encodes (`render::Decoded::icc_profile`).
    pub icc_profile: bool,
    /// Apple Live Photo (companion `.mov`) or Android Motion Photo (embedded MP4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionKind>,
    /// Container metadata when `format` is a standalone video.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoInfo>,
}

impl ImageInfo {
    /// Whether the webview on this OS shows the original file as it should
    /// look; otherwise picos decodes it in Rust and serves renditions. On
    /// top of the formats no webview decodes ([`ImageFormat::webview_native`]),
    /// WebKitGTK ignores the profile of a WebP (DESIGN.md §6.1, item 7), so
    /// on Linux a still WebP with one is decoded in Rust. An animated one
    /// stays with the webview, which alone plays it.
    pub fn webview_native(&self) -> bool {
        self.webview_native_on(cfg!(target_os = "linux"))
    }

    fn webview_native_on(&self, webkitgtk: bool) -> bool {
        let profile_ignored =
            webkitgtk && self.format == ImageFormat::Webp && self.icc_profile && !self.animated;
        self.format.webview_native() && !profile_ignored
    }
}

/// Reads the format, dimensions, orientation, and color profile of an image
/// file without decoding its pixels. A RAW file is described by the JPEG
/// preview picos shows for it (`raw::find_preview`).
pub fn probe_file(path: &Path) -> Result<ImageInfo> {
    Ok(probe_file_with_motion(path)?.0)
}

/// Like [`probe_file`], and also returns the detected Live Photo or Motion
/// Photo video source so the caller can stream or extract it without probing
/// the file again.
pub fn probe_file_with_motion(path: &Path) -> Result<(ImageInfo, Option<MotionSource>)> {
    probe_file_with_motion_filter(path, |_| true)
}

/// Like [`probe_file_with_motion`], consulting `allow_sidecar` before opening
/// or probing any companion `.mov` file.
pub fn probe_file_with_motion_filter(
    path: &Path,
    allow_sidecar: impl Fn(&Path) -> bool,
) -> Result<(ImageInfo, Option<MotionSource>)> {
    let file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    if let ImageFormat::Video(video_fmt) = format {
        let probed = video::probe_video(path, video_fmt)?;
        return Ok((
            ImageInfo {
                format,
                width: probed.width,
                height: probed.height,
                orientation: probed.orientation,
                file_size,
                animated: false,
                icc_profile: false,
                motion: None,
                video: Some(probed.info),
            },
            None,
        ));
    }
    let animated = is_animated(format, &mut reader)?;

    let (orientation, (stored_width, stored_height), icc_profile) = match format {
        ImageFormat::Avif => {
            let data = avif::read_all(reader)?;
            let header = avif::read_header(&data)?;
            let profile = avif::icc_profile(&data).is_some_and(icc::describes_rgb);
            (header.orientation, (header.width, header.height), profile)
        }
        ImageFormat::Jxl => {
            // `jxl-oxide` reports the upright size.
            let header = jxl::read_header(reader)?;
            let upright = (header.width, header.height);
            let stored = if swaps_axes(header.orientation) {
                (upright.1, upright.0)
            } else {
                upright
            };
            (header.orientation, stored, header.icc_profile)
        }
        ImageFormat::Heif => {
            let head = heif::read_head(&mut reader)?;
            let header = heif::read_header(&head)?;
            // A system without a decoder says so when the file opens.
            heif::check_decoder(&header)?;
            let profile = heif::icc_profile(&head).is_some_and(icc::describes_rgb);
            (header.orientation, (header.width, header.height), profile)
        }
        ImageFormat::Raw(raw) => {
            let preview = raw::find_preview(&mut reader, raw)?;
            let stored = (preview.width, preview.height);
            (preview.orientation, stored, preview.icc_profile)
        }
        _ => {
            let (mut decoder, profile) = crate::render::open_decoder(reader, format)?;
            let profile = profile.is_some_and(|profile| icc::describes_rgb(&profile));
            (decoder.orientation()?, decoder.dimensions(), profile)
        }
    };
    let (width, height) = if swaps_axes(orientation) {
        (stored_height, stored_width)
    } else {
        (stored_width, stored_height)
    };
    let motion_source = motion::detect_with_allow(path, format, allow_sidecar);

    Ok((
        ImageInfo {
            format,
            width,
            height,
            orientation: orientation.to_exif(),
            file_size,
            animated,
            icc_profile,
            motion: motion_source.as_ref().map(MotionSource::kind),
            video: None,
        },
        motion_source,
    ))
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

    #[test]
    fn jxl_is_probed_with_its_orientation() {
        use crate::jxl::tests::{QUADRANTS_ROTATED, SWAPPED};

        let info = probe_bytes("turned.jxl", QUADRANTS_ROTATED).unwrap();
        assert_eq!(info.format, ImageFormat::Jxl);
        assert_eq!((info.width, info.height, info.orientation), (48, 64, 6));
        assert!(!info.icc_profile && !info.webview_native());
        let info = probe_bytes("mislabeled.png", SWAPPED).unwrap();
        assert_eq!((info.format, info.icc_profile), (ImageFormat::Jxl, true));
    }

    #[test]
    fn raw_is_probed_through_its_preview() {
        use crate::format::RawFormat;
        use crate::raw::tests::{cr3, dng, nef};

        // The preview is stored 64 × 48 and turned a quarter.
        let info = probe_bytes("DSC_0001.NEF", &nef()).unwrap();
        assert_eq!(info.format, ImageFormat::Raw(RawFormat::Nef));
        assert_eq!((info.width, info.height, info.orientation), (48, 64, 6));
        assert!(!info.webview_native());
        let info = probe_bytes("IMG_0001.CR3", &cr3()).unwrap();
        assert_eq!(info.format, ImageFormat::Raw(RawFormat::Cr3));
        assert_eq!((info.width, info.height, info.orientation), (64, 48, 3));
        let error = probe_bytes("sensor-only.dng", &dng(false)).unwrap_err();
        assert!(matches!(error, Error::NoPreview), "{error:?}");
    }

    #[test]
    fn reports_an_embedded_rgb_profile() {
        use image::codecs::webp::WebPEncoder;
        use image::{ExtendedColorType, ImageEncoder, Rgb, Rgba, RgbaImage};

        use crate::animation::tests::still_webp_bytes;
        use crate::icc::tests::rgb_profile;
        use crate::render::tests::write_tagged_png;

        let icc = rgb_profile("Display P3");
        let image = RgbaImage::from_pixel(12, 10, Rgba([10, 90, 200, 255]));
        let mut webp = Vec::new();
        let mut encoder = WebPEncoder::new_lossless(&mut webp);
        encoder.set_icc_profile(icc.clone()).unwrap();
        encoder
            .encode(image.as_raw(), 12, 10, ExtendedColorType::Rgba8)
            .unwrap();
        let info = probe_bytes("p3.webp", &webp).unwrap();
        assert_eq!((info.format, info.animated), (ImageFormat::Webp, false));
        assert!(info.icc_profile);
        assert!(
            !probe_bytes("still.webp", &still_webp_bytes())
                .unwrap()
                .icc_profile
        );

        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("p3.png");
        write_tagged_png(&png, RgbImage::from_pixel(4, 4, Rgb([1, 2, 3])).into(), icc);
        assert!(probe_file(&png).unwrap().icc_profile);
        assert!(
            !probe_bytes("plain.jpg", &jpeg_bytes(8, 8))
                .unwrap()
                .icc_profile
        );
    }

    #[test]
    fn tiff_profiles_are_read_whole() {
        use image::ImageEncoder;
        use image::codecs::tiff::TiffEncoder;

        use crate::icc::tests::rgb_profile;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p3.tiff");
        let icc = rgb_profile("Display P3");
        let mut encoder = TiffEncoder::new(std::fs::File::create(&path).unwrap());
        encoder.set_icc_profile(icc.clone()).unwrap();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(6, 4, image::Rgb([9, 80, 200])))
            .write_with_encoder(encoder)
            .unwrap();

        assert!(probe_file(&path).unwrap().icc_profile);
        let decoded = crate::render::decode_file(&path).unwrap();
        assert_eq!(decoded.icc_profile, Some(icc));
        let metadata = crate::metadata::read_metadata(&path).unwrap();
        assert_eq!(metadata.color_profile.as_deref(), Some("Display P3"));
    }

    #[test]
    fn webkitgtk_leaves_still_webps_with_a_profile_to_rust() {
        let info = |format, animated, icc_profile| ImageInfo {
            format,
            width: 8,
            height: 8,
            orientation: 1,
            file_size: 100,
            animated,
            icc_profile,
            motion: None,
            video: None,
        };
        let tagged_webp = info(ImageFormat::Webp, false, true);
        assert!(tagged_webp.webview_native_on(false));
        assert!(!tagged_webp.webview_native_on(true));
        // WebKitGTK plays animations, and applies profiles in JPEG and PNG.
        assert!(info(ImageFormat::Webp, true, true).webview_native_on(true));
        assert!(info(ImageFormat::Webp, false, false).webview_native_on(true));
        assert!(info(ImageFormat::Jpeg, false, true).webview_native_on(true));
        assert!(info(ImageFormat::Png, false, true).webview_native_on(true));
        // No webview decodes TIFF.
        assert!(!info(ImageFormat::Tiff, false, false).webview_native_on(false));
    }
}
