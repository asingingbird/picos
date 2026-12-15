//! HEIF through libheif, loaded at run time where the system has it
//! (`libheif.so.1`, Debian's and Ubuntu's `libheif1`), so that picos
//! neither ships nor links it. libheif applies the container's crop,
//! rotation, and mirroring itself, and converts YCbCr into RGB as the file
//! signals.
//!
//! The functions picos calls exist with these signatures in every libheif
//! 1.x release since 1.4; `heif_init`, which loads decoder plugins, only
//! since 1.13, so it is optional.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use libloading::Library;

use crate::{Codec, Error, Hint, Image, Pixels, checked_buffer_bytes, too_large, try_vec};

pub(crate) fn check(codec: Codec) -> Result<(), Error> {
    let heif = Libheif::get()?;
    if codec == Codec::Hevc {
        // SAFETY: a plain query of a loaded library.
        if unsafe { (heif.have_decoder_for_format)(COMPRESSION_HEVC) } == 0 {
            return Err(Error::CodecMissing {
                hint: Hint::LibheifHevc,
            });
        }
    }
    Ok(())
}

pub(crate) fn decode(path: &Path, codec: Codec) -> Result<Image, Error> {
    check(codec)?;
    let heif = Libheif::get()?;
    // Read before libheif, whose message for a file it cannot open is its
    // own.
    std::fs::File::open(path)?;
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::Io(io::Error::from(io::ErrorKind::InvalidInput)))?;

    let context = Context::new(heif)?;
    let mut handle = std::ptr::null_mut();
    // SAFETY: `context` is live, `path` is NUL-terminated and outlives the
    // call, and no reading options are passed; `handle` is a local out
    // pointer, released by `Handle`'s drop.
    unsafe {
        heif.check((heif.read_from_file)(
            context.1,
            path.as_ptr(),
            std::ptr::null(),
        ))?;
        heif.check((heif.primary_image_handle)(context.1, &raw mut handle))?;
    }
    let handle = Handle(heif, handle);

    // SAFETY: plain queries of a live handle.
    let (alpha, premultiplied, deep) = unsafe {
        let alpha = (heif.has_alpha_channel)(handle.1) != 0;
        let premultiplied = alpha
            && heif
                .is_premultiplied_alpha
                .is_some_and(|query| query(handle.1) != 0);
        let deep = (heif.luma_bits_per_pixel)(handle.1) > 8;
        (alpha, premultiplied, deep)
    };
    let chroma = match (deep, alpha) {
        (false, false) => CHROMA_INTERLEAVED_RGB,
        (false, true) => CHROMA_INTERLEAVED_RGBA,
        (true, false) => CHROMA_INTERLEAVED_RRGGBB_LE,
        (true, true) => CHROMA_INTERLEAVED_RRGGBBAA_LE,
    };
    let mut decoded = std::ptr::null_mut();
    // SAFETY: `handle` is live; no decoding options are passed, so libheif
    // applies the container's transformations; `decoded` is a local out
    // pointer, released by `Decoded`'s drop.
    unsafe {
        heif.check((heif.decode_image)(
            handle.1,
            &raw mut decoded,
            COLORSPACE_RGB,
            chroma,
            std::ptr::null(),
        ))?;
    }
    let decoded = Decoded(heif, decoded);

    // SAFETY: plain queries of a live image.
    let (width, height, bits) = unsafe {
        (
            (heif.image_width)(decoded.1, CHANNEL_INTERLEAVED),
            (heif.image_height)(decoded.1, CHANNEL_INTERLEAVED),
            (heif.bits_per_pixel_range)(decoded.1, CHANNEL_INTERLEAVED),
        )
    };
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err(Error::Damaged("libheif decoded no picture".to_owned()));
    };
    let channels = if alpha { 4 } else { 3 };
    let channel_bytes = if deep { 2 } else { 1 };
    let (row, total) = checked_buffer_bytes(width, height, channels, channel_bytes)?;
    let mut stride: c_int = 0;
    // SAFETY: `decoded` is live and has an interleaved plane, as it was
    // decoded into one; `stride` is a local out pointer.
    let plane = unsafe { (heif.plane_readonly)(decoded.1, CHANNEL_INTERLEAVED, &raw mut stride) };
    let stride = usize::try_from(stride).unwrap_or(0);
    if plane.is_null() || stride < row {
        return Err(Error::Damaged("libheif decoded no pixels".to_owned()));
    }
    let mut bytes = try_vec::<u8>(total)?;
    for y in 0..height as usize {
        // SAFETY: libheif's plane holds `height` rows `stride` bytes apart,
        // each at least `row` bytes long, and lives as long as `decoded`.
        let line = unsafe { std::slice::from_raw_parts(plane.add(y * stride), row) };
        bytes.extend_from_slice(line);
    }

    let pixels = if deep {
        // Samples hold `bits` bits (10 or 12), stretched to 16 here.
        let max = (1u32 << bits.clamp(9, 16)) - 1;
        let chunks = bytes.as_chunks::<2>().0;
        let mut samples = try_vec::<u16>(chunks.len())?;
        samples.extend(chunks.iter().map(|sample| {
            let value = u32::from(u16::from_le_bytes(*sample)).min(max);
            ((value * 65535 + max / 2) / max) as u16
        }));
        if alpha {
            if premultiplied {
                unpremultiply_16(&mut samples);
            }
            Pixels::Rgba16(samples)
        } else {
            Pixels::Rgb16(samples)
        }
    } else if alpha {
        if premultiplied {
            unpremultiply_8(&mut bytes);
        }
        Pixels::Rgba8(bytes)
    } else {
        Pixels::Rgb8(bytes)
    };
    Image::new(width, height, pixels, icc_profile(heif, &handle), 1)
}

/// Converts premultiplied RGBA8 pixels to straight alpha.
fn unpremultiply_8(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(px[3]);
        if alpha == 0 {
            px[..3].fill(0);
        } else if alpha < 255 {
            for channel in &mut px[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

/// Converts premultiplied RGBA16 pixels to straight alpha.
fn unpremultiply_16(rgba: &mut [u16]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(px[3]);
        if alpha == 0 {
            px[..3].fill(0);
        } else if alpha < u32::from(u16::MAX) {
            for channel in &mut px[..3] {
                *channel = ((u32::from(*channel) * u32::from(u16::MAX) + alpha / 2) / alpha)
                    .min(u32::from(u16::MAX)) as u16;
            }
        }
    }
}

/// Maximum ICC profile size accepted from libheif (64 MiB).
const MAX_ICC_BYTES: usize = 64 * 1024 * 1024;

/// The ICC profile the file gives its primary picture, if any.
fn icc_profile(heif: &Libheif, handle: &Handle) -> Option<Vec<u8>> {
    // SAFETY: plain queries of a live handle; the profile is copied into a
    // non-empty fallibly allocated buffer of the size libheif reports for it.
    unsafe {
        if !matches!(
            (heif.color_profile_type)(handle.1),
            PROFILE_RICC | PROFILE_PROF
        ) {
            return None;
        }
        let length = (heif.raw_color_profile_size)(handle.1);
        if length == 0 || length > MAX_ICC_BYTES {
            return None;
        }
        let mut profile = try_vec::<u8>(length).ok()?;
        profile.resize(length, 0);
        heif.check((heif.raw_color_profile)(
            handle.1,
            profile.as_mut_ptr().cast(),
        ))
        .ok()?;
        Some(profile)
    }
}

// From libheif's `heif.h`.
const COLORSPACE_RGB: c_int = 1;
const CHROMA_INTERLEAVED_RGB: c_int = 10;
const CHROMA_INTERLEAVED_RGBA: c_int = 11;
const CHROMA_INTERLEAVED_RRGGBB_LE: c_int = 14;
const CHROMA_INTERLEAVED_RRGGBBAA_LE: c_int = 15;
const CHANNEL_INTERLEAVED: c_int = 10;
const COMPRESSION_HEVC: c_int = 1;
const PROFILE_RICC: u32 = u32::from_be_bytes(*b"rICC");
const PROFILE_PROF: u32 = u32::from_be_bytes(*b"prof");
const ERROR_OK: c_int = 0;
const ERROR_INPUT_DOES_NOT_EXIST: c_int = 1;
const ERROR_UNSUPPORTED_FILETYPE: c_int = 3;
const ERROR_UNSUPPORTED_FEATURE: c_int = 4;
const ERROR_MEMORY_ALLOCATION: c_int = 6;

/// `struct heif_error`, returned by value.
#[repr(C)]
struct HeifError {
    code: c_int,
    subcode: c_int,
    message: *const c_char,
}

/// The libheif functions picos calls.
struct Libheif {
    // Never unloaded: the functions below point into it.
    _library: Library,
    context_alloc: unsafe extern "C" fn() -> *mut c_void,
    context_free: unsafe extern "C" fn(*mut c_void),
    read_from_file: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void) -> HeifError,
    primary_image_handle: unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError,
    handle_release: unsafe extern "C" fn(*const c_void),
    has_alpha_channel: unsafe extern "C" fn(*const c_void) -> c_int,
    is_premultiplied_alpha: Option<unsafe extern "C" fn(*const c_void) -> c_int>,
    luma_bits_per_pixel: unsafe extern "C" fn(*const c_void) -> c_int,
    color_profile_type: unsafe extern "C" fn(*const c_void) -> u32,
    raw_color_profile_size: unsafe extern "C" fn(*const c_void) -> usize,
    raw_color_profile: unsafe extern "C" fn(*const c_void, *mut c_void) -> HeifError,
    decode_image: unsafe extern "C" fn(
        *const c_void,
        *mut *mut c_void,
        c_int,
        c_int,
        *const c_void,
    ) -> HeifError,
    image_width: unsafe extern "C" fn(*const c_void, c_int) -> c_int,
    image_height: unsafe extern "C" fn(*const c_void, c_int) -> c_int,
    bits_per_pixel_range: unsafe extern "C" fn(*const c_void, c_int) -> c_int,
    plane_readonly: unsafe extern "C" fn(*const c_void, c_int, *mut c_int) -> *const u8,
    image_release: unsafe extern "C" fn(*const c_void),
    have_decoder_for_format: unsafe extern "C" fn(c_int) -> c_int,
}

/// libheif once loaded, kept until picos exits. A failed load is not kept:
/// the user may install libheif while picos runs.
static LIBHEIF: OnceLock<Libheif> = OnceLock::new();
/// Serializes `dlopen`/`heif_init` so concurrent threads cannot race library init.
static LOAD_LOCK: Mutex<()> = Mutex::new(());

impl Libheif {
    fn get() -> Result<&'static Self, Error> {
        if let Some(heif) = LIBHEIF.get() {
            return Ok(heif);
        }
        let _guard = LOAD_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(heif) = LIBHEIF.get() {
            return Ok(heif);
        }
        let heif = Self::load()?;
        Ok(LIBHEIF.get_or_init(|| heif))
    }

    fn load() -> Result<Self, Error> {
        let missing = |_| Error::CodecMissing {
            hint: Hint::Libheif,
        };
        // SAFETY: libheif's initializers only set up its own state.
        let library = unsafe { Library::new("libheif.so.1") }.map_err(missing)?;
        // SAFETY: each symbol is a libheif function with the signature its
        // field declares (libheif's `heif.h`); the library they point into
        // is kept in the same value, which is never dropped (`get`).
        unsafe {
            if let Ok(init) =
                library.get::<unsafe extern "C" fn(*const c_void) -> HeifError>("heif_init")
            {
                // Loads the decoder plugins; balanced by no `heif_deinit`,
                // as libheif stays loaded until picos exits.
                let _ = init(std::ptr::null());
            }
            Ok(Self {
                context_alloc: *library.get("heif_context_alloc").map_err(missing)?,
                context_free: *library.get("heif_context_free").map_err(missing)?,
                read_from_file: *library
                    .get("heif_context_read_from_file")
                    .map_err(missing)?,
                primary_image_handle: *library
                    .get("heif_context_get_primary_image_handle")
                    .map_err(missing)?,
                handle_release: *library.get("heif_image_handle_release").map_err(missing)?,
                has_alpha_channel: *library
                    .get("heif_image_handle_has_alpha_channel")
                    .map_err(missing)?,
                is_premultiplied_alpha: library
                    .get::<unsafe extern "C" fn(*const c_void) -> c_int>(
                        "heif_image_handle_is_premultiplied_alpha",
                    )
                    .ok()
                    .map(|sym| *sym),
                luma_bits_per_pixel: *library
                    .get("heif_image_handle_get_luma_bits_per_pixel")
                    .map_err(missing)?,
                color_profile_type: *library
                    .get("heif_image_handle_get_color_profile_type")
                    .map_err(missing)?,
                raw_color_profile_size: *library
                    .get("heif_image_handle_get_raw_color_profile_size")
                    .map_err(missing)?,
                raw_color_profile: *library
                    .get("heif_image_handle_get_raw_color_profile")
                    .map_err(missing)?,
                decode_image: *library.get("heif_decode_image").map_err(missing)?,
                image_width: *library.get("heif_image_get_width").map_err(missing)?,
                image_height: *library.get("heif_image_get_height").map_err(missing)?,
                bits_per_pixel_range: *library
                    .get("heif_image_get_bits_per_pixel_range")
                    .map_err(missing)?,
                plane_readonly: *library
                    .get("heif_image_get_plane_readonly")
                    .map_err(missing)?,
                image_release: *library.get("heif_image_release").map_err(missing)?,
                have_decoder_for_format: *library
                    .get("heif_have_decoder_for_format")
                    .map_err(missing)?,
                _library: library,
            })
        }
    }

    /// Sorts what a libheif call returned.
    fn check(&self, error: HeifError) -> Result<(), Error> {
        let message = || {
            if error.message.is_null() {
                format!("libheif error {}.{}", error.code, error.subcode)
            } else {
                // SAFETY: libheif's messages are NUL-terminated strings
                // that live as long as the library or the context.
                unsafe { CStr::from_ptr(error.message) }
                    .to_string_lossy()
                    .into_owned()
            }
        };
        match error.code {
            ERROR_OK => Ok(()),
            ERROR_INPUT_DOES_NOT_EXIST => Err(Error::Io(io::Error::new(
                io::ErrorKind::NotFound,
                message(),
            ))),
            ERROR_MEMORY_ALLOCATION => Err(too_large()),
            ERROR_UNSUPPORTED_FILETYPE | ERROR_UNSUPPORTED_FEATURE => {
                Err(Error::Unsupported(message()))
            }
            _ => Err(Error::Damaged(message())),
        }
    }
}

/// A `heif_context`, freed on drop.
struct Context(&'static Libheif, *mut c_void);

impl Context {
    fn new(heif: &'static Libheif) -> Result<Self, Error> {
        // SAFETY: takes no arguments; a null result is refused below.
        let context = unsafe { (heif.context_alloc)() };
        if context.is_null() {
            return Err(too_large());
        }
        Ok(Self(heif, context))
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: frees the context `new` allocated, once; the handle and
        // image taken from it are released before (they are declared
        // after it).
        unsafe { (self.0.context_free)(self.1) };
    }
}

/// A `heif_image_handle`, released on drop.
struct Handle(&'static Libheif, *mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.1.is_null() {
            // SAFETY: releases the handle libheif gave out, once.
            unsafe { (self.0.handle_release)(self.1) };
        }
    }
}

/// A decoded `heif_image`, released on drop.
struct Decoded(&'static Libheif, *mut c_void);

impl Drop for Decoded {
    fn drop(&mut self) {
        if !self.1.is_null() {
            // SAFETY: releases the image libheif decoded, once.
            unsafe { (self.0.image_release)(self.1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{unpremultiply_8, unpremultiply_16};

    #[test]
    fn unpremultiplies_eight_bit_alpha_and_clears_transparent_color() {
        let mut rgba = [32, 64, 96, 128, 90, 40, 20, 0, 8, 9, 10, 255];
        unpremultiply_8(&mut rgba);
        assert_eq!(rgba, [64, 128, 191, 128, 0, 0, 0, 0, 8, 9, 10, 255]);
    }

    #[test]
    fn unpremultiplies_sixteen_bit_alpha_and_clears_transparent_color() {
        let mut rgba = [8192, 16384, 24576, 32768, 900, 400, 200, 0];
        unpremultiply_16(&mut rgba);
        assert_eq!(rgba, [16384, 32768, 49151, 32768, 0, 0, 0, 0]);
    }
}
