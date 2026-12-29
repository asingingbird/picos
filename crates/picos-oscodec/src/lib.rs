//! HEIC and HEIF pictures through the operating system's own decoders,
//! which picos uses instead of shipping one (DESIGN.md §6.1, decided
//! 2026-12-09): Windows Imaging Component with Microsoft's HEIF Image
//! Extensions on Windows, ImageIO on macOS, and libheif on Linux where the
//! system has it, loaded at run time.
//!
//! picos reads the HEIF container itself (size, orientation, color
//! profile, EXIF, and how the pictures are compressed); this crate only
//! turns the primary picture into pixels, and says what the system lacks
//! when it cannot.
//!
//! This is the only picos crate that allows `unsafe`: every call it makes
//! goes through FFI. Each `unsafe` block says why it is sound.

use std::fmt;
use std::io;
use std::path::Path;

#[cfg(target_os = "macos")]
mod imageio;
#[cfg(target_os = "linux")]
mod libheif;
#[cfg(target_os = "macos")]
pub mod photos_picker;
#[cfg(windows)]
mod wic;

#[cfg(target_os = "macos")]
use imageio as platform;
#[cfg(target_os = "linux")]
use libheif as platform;
#[cfg(windows)]
use wic as platform;

/// Windows: sets `ORT_DISABLE_TELEMETRY=1` in the process environment if not
/// already set, before worker threads start or ONNX Runtime loads (DESIGN.md §8.3).
///
/// Must be called from `main` before spawning threads.
#[cfg(windows)]
pub fn ensure_ort_telemetry_disabled() {
    if std::env::var_os("ORT_DISABLE_TELEMETRY").is_none() {
        // SAFETY: Called from `main` at process startup before spawning threads;
        // on Windows `std::env::set_var` delegates to `SetEnvironmentVariableW`,
        // which synchronizes PEB access internally.
        unsafe {
            std::env::set_var("ORT_DISABLE_TELEMETRY", "1");
        }
    }
}

/// How an HEIF file's primary picture is compressed, which decides the
/// decoder it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// HEVC (H.265), as in HEIC: Windows and Linux decode it only with a
    /// decoder the user installs.
    Hevc,
    /// Anything else HEIF can hold (AV1, JPEG, uncompressed), which the
    /// system's HEIF decoder handles itself where it can.
    Other,
}

/// A decoded picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
    /// The ICC profile of the pixels as the decoder reports it, if it
    /// reports one; otherwise the file's own profile, if any, describes
    /// them.
    pub icc_profile: Option<Vec<u8>>,
    /// The EXIF orientation, 1 to 8, that still turns the pixels upright.
    /// 1 where the decoder applies the container's rotation and mirroring
    /// (`irot`, `imir`) itself, as WIC and libheif do; ImageIO reports it
    /// instead. The crop (`clap`) is always applied.
    pub orientation: u8,
}

/// Rows of pixels, top to bottom, alpha not premultiplied. Pictures with
/// an alpha plane come as RGBA, others as RGB; pictures stored with more
/// than 8 bits per channel come with 16.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pixels {
    Rgb8(Vec<u8>),
    Rgba8(Vec<u8>),
    Rgb16(Vec<u16>),
    Rgba16(Vec<u16>),
}

/// What the user can install so that the system decodes the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    /// Windows: Microsoft's HEIF Image Extensions, from the Microsoft Store.
    HeifImageExtensions,
    /// Windows: Microsoft's HEVC Video Extensions, from the Microsoft
    /// Store, which HEIC pictures need.
    HevcVideoExtensions,
    /// Linux: libheif (`libheif.so.1`, Debian's and Ubuntu's `libheif1`).
    Libheif,
    /// Linux: libheif's HEVC decoder, a plugin some distributions package
    /// on its own (Debian's and Ubuntu's `libheif-plugin-libde265`).
    LibheifHevc,
    /// Nothing picos knows of: the system has no decoder for this picture.
    NoDecoder,
}

impl fmt::Display for Hint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::HeifImageExtensions => {
                "this image needs Microsoft's HEIF Image Extensions from the Microsoft Store"
            }
            Self::HevcVideoExtensions => {
                "this image needs Microsoft's HEVC Video Extensions from the Microsoft Store"
            }
            Self::Libheif => "this image needs libheif (the libheif1 package)",
            Self::LibheifHevc => {
                "this image needs libheif's HEVC decoder (the libheif-plugin-libde265 package)"
            }
            Self::NoDecoder => "this system has no decoder for this image",
        })
    }
}

/// Why a picture was not decoded.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The system lacks a decoder; `hint` says what to install.
    #[error("{hint}")]
    CodecMissing { hint: Hint },
    /// The system's decoder does not support something the file uses, or
    /// the picture is too large for it.
    #[error("the system's HEIF decoder does not support this image: {0}")]
    Unsupported(String),
    /// The system's decoder found the file damaged, or failed on it.
    #[error("the system's HEIF decoder could not decode this image: {0}")]
    Damaged(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Whether this system can decode HEIF pictures compressed with `codec`,
/// without opening a file. Cheap after the first success, so callers can
/// ask before every file and show what to install instead of failing
/// later.
pub fn check(codec: Codec) -> Result<(), Error> {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    return platform::check(codec);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = codec;
        Err(Error::CodecMissing {
            hint: Hint::NoDecoder,
        })
    }
}

/// Decodes the primary picture of the HEIF file at `path`, which is
/// compressed with `codec`.
pub fn decode(path: &Path, codec: Codec) -> Result<Image, Error> {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    return platform::decode(path, codec);
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (path, codec);
        Err(Error::CodecMissing {
            hint: Hint::NoDecoder,
        })
    }
}

/// Whether the system's decoder turns 8-bit HEVC pictures coded with the
/// BT.601 matrix into RGB with the BT.709 one when they carry the `colr`
/// properties `colr` (each property's payload, after its box header), so
/// that picos can undo it. WIC does for most color descriptions (DESIGN.md
/// §6.1); it is asked by decoding a picture of known colors with those
/// properties, once per distinct set. `false` where the picture cannot be
/// decoded, and on macOS and Linux, where picos leaves the decoder's
/// colors as they are.
pub fn uses_bt709_for_bt601(colr: &[&[u8]]) -> bool {
    #[cfg(windows)]
    return wic::uses_bt709_for_bt601(colr);
    #[cfg(not(windows))]
    {
        let _ = colr;
        false
    }
}

impl Image {
    /// Checks that `pixels` holds `width` × `height` pixels.
    #[cfg_attr(
        not(any(windows, target_os = "macos", target_os = "linux")),
        allow(dead_code)
    )]
    fn new(
        width: u32,
        height: u32,
        pixels: Pixels,
        icc_profile: Option<Vec<u8>>,
        orientation: u8,
    ) -> Result<Self, Error> {
        let (samples, channels) = match &pixels {
            Pixels::Rgb8(samples) => (samples.len(), 3),
            Pixels::Rgba8(samples) => (samples.len(), 4),
            Pixels::Rgb16(samples) => (samples.len(), 3),
            Pixels::Rgba16(samples) => (samples.len(), 4),
        };
        if sample_count(width, height, channels) != Some(samples) {
            return Err(Error::Damaged(
                "decoded pixels do not match the image size".to_owned(),
            ));
        }
        Ok(Self {
            width,
            height,
            pixels,
            icc_profile,
            orientation,
        })
    }
}

/// Shared decode pixel-buffer memory budget across WIC, ImageIO, and libheif
/// (512 MiB, matching `image::Limits::default()`).
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
const MAX_DECODE_BYTES: usize = 512 * 1024 * 1024;

/// How many samples `width` × `height` pixels of `channels` channels
/// hold, if that fits in memory.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
fn sample_count(width: u32, height: u32, channels: usize) -> Option<usize> {
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(channels)
}

/// Computes `(row_bytes, total_bytes)` for a `width` × `height` frame and
/// rejects frames exceeding [`MAX_DECODE_BYTES`].
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
fn checked_buffer_bytes(
    width: u32,
    height: u32,
    channels: usize,
    bytes_per_sample: usize,
) -> Result<(usize, usize), Error> {
    let row = sample_count(width, 1, channels)
        .and_then(|samples| samples.checked_mul(bytes_per_sample))
        .ok_or_else(too_large)?;
    let total = row
        .checked_mul(usize::try_from(height).map_err(|_| too_large())?)
        .ok_or_else(too_large)?;
    if total > MAX_DECODE_BYTES {
        return Err(too_large());
    }
    Ok((row, total))
}

/// Allocates a `Vec` of `capacity` fallibly, returning [`too_large`] on OOM.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
fn try_vec<T>(capacity: usize) -> Result<Vec<T>, Error> {
    let mut vec = Vec::new();
    vec.try_reserve_exact(capacity).map_err(|_| too_large())?;
    Ok(vec)
}

/// The error for a picture whose pixels would not fit in memory.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
fn too_large() -> Error {
    Error::Unsupported("the image is too large".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_say_what_to_install() {
        let message = Error::CodecMissing {
            hint: Hint::HevcVideoExtensions,
        }
        .to_string();
        assert!(message.contains("HEVC Video Extensions"), "{message}");
        assert!(message.contains("Microsoft Store"), "{message}");
        assert!(Hint::Libheif.to_string().contains("libheif1"));
        assert!(Hint::LibheifHevc.to_string().contains("libde265"));
    }

    #[test]
    fn images_match_their_size() {
        assert!(Image::new(2, 1, Pixels::Rgba8(vec![0; 8]), None, 1).is_ok());
        assert!(Image::new(2, 1, Pixels::Rgb16(vec![0; 6]), None, 1).is_ok());
        assert!(Image::new(2, 1, Pixels::Rgb8(vec![0; 8]), None, 1).is_err());
        assert!(Image::new(2, 1, Pixels::Rgba16(vec![0; 7]), None, 1).is_err());
        if usize::BITS == 64 {
            assert_eq!(sample_count(u32::MAX, u32::MAX, 4), None, "past usize::MAX");
        }
    }

    #[test]
    fn checked_buffer_bytes_rejects_over_budget_frames() {
        assert!(checked_buffer_bytes(4000, 3000, 4, 1).is_ok());
        assert!(matches!(
            checked_buffer_bytes(20_000, 20_000, 4, 1),
            Err(Error::Unsupported(_))
        ));
        assert!(matches!(
            checked_buffer_bytes(10_000, 10_000, 4, 2),
            Err(Error::Unsupported(_))
        ));
    }
}
