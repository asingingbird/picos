use crate::ImageFormat;

/// Errors returned by `picos-core`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The file's contents do not match any format picos can open.
    #[error("unsupported or unrecognized image format")]
    UnsupportedFormat,

    #[error("could not decode image: {0}")]
    Decode(#[from] image::ImageError),

    #[error("could not resize image: {0}")]
    Resize(String),

    /// Encoding a copy failed, or the file it starts from is not the
    /// container it claims to be.
    #[error("could not write image: {0}")]
    Encode(String),

    /// An editing operation that cannot apply to the image it is given.
    #[error("invalid edit: {0}")]
    InvalidEdit(&'static str),

    /// A RAW file without a JPEG preview picos can show: picos displays
    /// RAW files through the preview the camera embeds and does not decode
    /// sensor data (DESIGN.md §6.1).
    #[error("this RAW file has no preview picos can show")]
    NoPreview,

    /// An HEIC or HEIF file this system has no decoder for: picos decodes
    /// them with the operating system's own (DESIGN.md §6.1). The hint
    /// says what the user can install.
    #[error("{0}")]
    CodecMissing(picos_oscodec::Hint),

    /// Remove Metadata was asked of a format whose container picos does
    /// not rewrite; it would have to encode the pixels again.
    #[error("picos cannot remove metadata from {0:?} files")]
    ScrubUnsupported(ImageFormat),
}

impl From<fast_image_resize::ResizeError> for Error {
    fn from(error: fast_image_resize::ResizeError) -> Self {
        Self::Resize(error.to_string())
    }
}

/// The system's HEIF decoder's errors: a missing decoder as such, I/O as
/// I/O, the rest as the decode errors other formats report.
impl From<picos_oscodec::Error> for Error {
    fn from(error: picos_oscodec::Error) -> Self {
        use image::error::{
            DecodingError, ImageFormatHint, UnsupportedError, UnsupportedErrorKind,
        };

        let format = || ImageFormatHint::Name("HEIF".to_owned());
        match error {
            picos_oscodec::Error::CodecMissing { hint } => Self::CodecMissing(hint),
            picos_oscodec::Error::Io(error) => Self::Io(error),
            picos_oscodec::Error::Unsupported(feature) => Self::Decode(
                image::ImageError::Unsupported(UnsupportedError::from_format_and_kind(
                    format(),
                    UnsupportedErrorKind::GenericFeature(feature),
                )),
            ),
            picos_oscodec::Error::Damaged(message) => Self::Decode(image::ImageError::Decoding(
                DecodingError::new(format(), message),
            )),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
