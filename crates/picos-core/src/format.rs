use std::path::Path;

use serde::Serialize;

/// Image formats picos can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Jpeg,
    Png,
    Gif,
    Webp,
    Bmp,
    Ico,
    Tiff,
    Avif,
}

impl ImageFormat {
    pub const ALL: [Self; 8] = [
        Self::Jpeg,
        Self::Png,
        Self::Gif,
        Self::Webp,
        Self::Bmp,
        Self::Ico,
        Self::Tiff,
        Self::Avif,
    ];

    /// Lowercase file extensions for this format.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
            Self::Png => &["png"],
            Self::Gif => &["gif"],
            Self::Webp => &["webp"],
            Self::Bmp => &["bmp"],
            Self::Ico => &["ico"],
            Self::Tiff => &["tif", "tiff"],
            Self::Avif => &["avif"],
        }
    }

    /// Looks up a format by file extension, ignoring case.
    pub fn from_extension(extension: &str) -> Option<Self> {
        let extension = extension.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|format| format.extensions().contains(&extension.as_str()))
    }

    /// Looks up a format by the extension of `path`, ignoring case.
    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::from_extension)
    }

    /// Detects the format from the first bytes of a file. The extension is
    /// deliberately not consulted: a mislabeled file is decoded as what it is.
    pub fn detect(header: &[u8]) -> Option<Self> {
        image::guess_format(header)
            .ok()
            .and_then(Self::from_image_format)
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ico => "image/x-icon",
            Self::Tiff => "image/tiff",
            Self::Avif => "image/avif",
        }
    }

    /// Whether every desktop webview picos runs in (WebView2, WKWebView,
    /// WebKitGTK) decodes this format in an `<img>` element. Other formats
    /// are decoded in Rust before display.
    pub fn webview_native(self) -> bool {
        !matches!(self, Self::Tiff | Self::Avif)
    }

    pub(crate) fn to_image_format(self) -> image::ImageFormat {
        match self {
            Self::Jpeg => image::ImageFormat::Jpeg,
            Self::Png => image::ImageFormat::Png,
            Self::Gif => image::ImageFormat::Gif,
            Self::Webp => image::ImageFormat::WebP,
            Self::Bmp => image::ImageFormat::Bmp,
            Self::Ico => image::ImageFormat::Ico,
            Self::Tiff => image::ImageFormat::Tiff,
            Self::Avif => image::ImageFormat::Avif,
        }
    }

    fn from_image_format(format: image::ImageFormat) -> Option<Self> {
        match format {
            image::ImageFormat::Jpeg => Some(Self::Jpeg),
            image::ImageFormat::Png => Some(Self::Png),
            image::ImageFormat::Gif => Some(Self::Gif),
            image::ImageFormat::WebP => Some(Self::Webp),
            image::ImageFormat::Bmp => Some(Self::Bmp),
            image::ImageFormat::Ico => Some(Self::Ico),
            image::ImageFormat::Tiff => Some(Self::Tiff),
            image::ImageFormat::Avif => Some(Self::Avif),
            _ => None,
        }
    }
}

/// Every file extension picos can open, lowercase.
pub fn supported_extensions() -> impl Iterator<Item = &'static str> {
    ImageFormat::ALL
        .into_iter()
        .flat_map(|format| format.extensions().iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_lookup_ignores_case() {
        assert_eq!(ImageFormat::from_extension("JPG"), Some(ImageFormat::Jpeg));
        assert_eq!(ImageFormat::from_extension("TiFf"), Some(ImageFormat::Tiff));
        assert_eq!(ImageFormat::from_extension("txt"), None);
        assert_eq!(
            ImageFormat::from_path(Path::new("dir.v2/Photo.WEBP")),
            Some(ImageFormat::Webp)
        );
        assert_eq!(ImageFormat::from_path(Path::new("no_extension")), None);
    }

    #[test]
    fn detection_uses_content_not_name() {
        let png_magic = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        assert_eq!(ImageFormat::detect(png_magic), Some(ImageFormat::Png));
        assert_eq!(
            ImageFormat::detect(b"\xff\xd8\xff\xe0\0\x10JFIF"),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(ImageFormat::detect(b"plain text"), None);
        assert_eq!(
            ImageFormat::detect(b"\0\0\0\x1cftypavif\0\0\0\0mif1avifmiaf"),
            Some(ImageFormat::Avif)
        );
    }

    #[test]
    fn every_format_round_trips_through_image_crate() {
        for format in ImageFormat::ALL {
            assert_eq!(
                ImageFormat::from_image_format(format.to_image_format()),
                Some(format)
            );
        }
    }
}
