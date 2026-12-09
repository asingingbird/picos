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

pub type Result<T, E = Error> = std::result::Result<T, E>;
