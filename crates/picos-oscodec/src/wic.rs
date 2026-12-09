//! HEIF through Windows Imaging Component (WIC). Its HEIF decoder comes
//! with Microsoft's HEIF Image Extensions; it decodes HEVC pictures with
//! the HEVC Video Extensions, both from the Microsoft Store. It applies the
//! container's crop, rotation, and mirroring itself, and leaves the pixels
//! in the file's own color space: it neither applies the file's ICC
//! profile nor reports it (`GetColorContexts` lists none), so picos applies
//! the profile it reads from the container.
//!
//! The decoder turns YCbCr into RGB itself and does not hand out the YCbCr
//! planes (`IWICPlanarBitmapSourceTransform`). For AV1 pictures it does so
//! with the BT.709 matrix whatever the file signals, so a file coded with
//! BT.601, as AVIF encoders write by default, comes out with wrong colors:
//! picos decodes AV1 itself (DESIGN.md §6.1).

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{
    E_OUTOFMEMORY, GENERIC_READ, REGDB_E_CLASSNOTREG, RPC_E_CHANGED_MODE,
    WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_UNKNOWNIMAGEFORMAT,
    WINCODEC_ERR_UNSUPPORTEDOPERATION, WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICHeifDecoder, CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB,
    GUID_WICPixelFormat32bppRGBA, GUID_WICPixelFormat48bppRGB, GUID_WICPixelFormat64bppRGBA,
    IWICBitmapDecoder, IWICImagingFactory, IWICPixelFormatInfo2, IWICStream,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    WICPixelFormatNumericRepresentationUnsignedInteger,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{GUID, HRESULT, HSTRING, Interface};

use crate::{Codec, Error, Hint, Image, Pixels, sample_count, too_large};

/// Media Foundation found no decoder for the picture's codec.
const MF_E_TOPO_CODEC_NOT_FOUND: HRESULT = HRESULT(0xC00D_5212_u32 as i32);

/// A 64 × 48 HEIC picture, decoded to learn whether the HEVC Video
/// Extensions are installed: only decoding a picture tells (WIC opens an
/// HEIC file, reads its size, and fails only for its pixels).
static HEVC_SAMPLE: &[u8] = include_bytes!("../assets/hevc.heic");

/// Set once a decode of [`HEVC_SAMPLE`] succeeded. A failure is not kept:
/// the user may install the extensions while picos runs.
static HEVC_DECODES: AtomicBool = AtomicBool::new(false);

pub(crate) fn check(codec: Codec) -> Result<(), Error> {
    let _com = Com::new()?;
    let factory = factory()?;
    let decoder = heif_decoder()?;
    if codec == Codec::Hevc && !HEVC_DECODES.load(Ordering::Relaxed) {
        // SAFETY: a COM call through `windows`' wrapper; the stream reads
        // `HEVC_SAMPLE`, which lives as long as the program.
        let stream = unsafe {
            let stream = factory
                .CreateStream()
                .map_err(|error| failed(&error, codec))?;
            stream
                .InitializeFromMemory(HEVC_SAMPLE)
                .map_err(|error| failed(&error, codec))?;
            stream
        };
        decode_stream(&factory, &decoder, &stream, codec)?;
        HEVC_DECODES.store(true, Ordering::Relaxed);
    }
    Ok(())
}

pub(crate) fn decode(path: &Path, codec: Codec) -> Result<Image, Error> {
    let _com = Com::new()?;
    let factory = factory()?;
    // Created first, so a missing extension is named whatever the file.
    let decoder = heif_decoder()?;
    // SAFETY: COM calls through `windows`' wrappers with a path that
    // outlives them.
    let stream = unsafe {
        let stream = factory
            .CreateStream()
            .map_err(|error| failed(&error, codec))?;
        stream
            .InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_READ.0)
            .map_err(|error| failed(&error, codec))?;
        stream
    };
    decode_stream(&factory, &decoder, &stream, codec)
}

/// COM on the calling thread for as long as it lives. A thread that runs
/// COM in another apartment already keeps it, and keeps it afterwards.
struct Com {
    initialized: bool,
}

impl Com {
    fn new() -> Result<Self, Error> {
        // SAFETY: no reserved pointer is passed; a successful call is
        // balanced by `CoUninitialize` in `drop` on the same thread, as
        // `Com` is neither `Send` nor `Sync` and only ever a local that
        // outlives the COM objects of the call.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self { initialized: false });
        }
        result.ok().map_err(|error| failed(&error, Codec::Other))?;
        Ok(Self { initialized: true })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: balances the successful `CoInitializeEx` in `new` on
            // this thread, after the call's COM objects were released.
            unsafe { CoUninitialize() };
        }
    }
}

fn factory() -> Result<IWICImagingFactory, Error> {
    // SAFETY: a valid CLSID and no outer object; the returned value owns
    // the interface pointer and releases it.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| failed(&error, Codec::Other))
}

/// WIC's HEIF decoder, which only the HEIF Image Extensions register.
fn heif_decoder() -> Result<IWICBitmapDecoder, Error> {
    // SAFETY: as in `factory`.
    unsafe { CoCreateInstance(&CLSID_WICHeifDecoder, None, CLSCTX_INPROC_SERVER) }.map_err(
        |error| {
            if error.code() == REGDB_E_CLASSNOTREG {
                Error::CodecMissing {
                    hint: Hint::HeifImageExtensions,
                }
            } else {
                failed(&error, Codec::Other)
            }
        },
    )
}

/// Decodes the first frame of the HEIF file `stream` holds with `decoder`,
/// into RGB or RGBA at 8 or 16 bits per channel as it is stored.
fn decode_stream(
    factory: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    stream: &IWICStream,
    codec: Codec,
) -> Result<Image, Error> {
    let failed = |error: windows::core::Error| failed(&error, codec);
    // SAFETY: COM calls through `windows`' wrappers on interfaces this
    // function holds, with GUIDs that are constants and out pointers that
    // are locals.
    let (frame, width, height, layout) = unsafe {
        decoder
            .Initialize(stream, WICDecodeMetadataCacheOnDemand)
            .map_err(failed)?;
        let frame = decoder.GetFrame(0).map_err(failed)?;
        let (mut width, mut height) = (0, 0);
        frame
            .GetSize(&raw mut width, &raw mut height)
            .map_err(failed)?;
        let native = frame.GetPixelFormat().map_err(failed)?;
        let layout = Layout::of(factory, native).map_err(failed)?;
        (frame, width, height, layout)
    };

    let row = sample_count(width, 1, layout.channels())
        .and_then(|samples| samples.checked_mul(layout.bytes_per_sample()))
        .ok_or_else(too_large)?;
    let bytes = row
        .checked_mul(usize::try_from(height).map_err(|_| too_large())?)
        .ok_or_else(too_large)?;
    let stride = u32::try_from(row).map_err(|_| too_large())?;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).map_err(|_| too_large())?;
    buffer.resize(bytes, 0u8);
    // SAFETY: as above; `CopyPixels` writes `height` rows of `stride`
    // bytes, which is the length of `buffer`, and a null rectangle means
    // the whole frame.
    unsafe {
        let converter = factory.CreateFormatConverter().map_err(failed)?;
        converter
            .Initialize(
                &frame,
                &raw const layout.format,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(failed)?;
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buffer)
            .map_err(failed)?;
    }

    let pixels = match (layout.deep, layout.alpha) {
        (false, false) => Pixels::Rgb8(buffer),
        (false, true) => Pixels::Rgba8(buffer),
        (true, alpha) => {
            let samples = buffer
                .as_chunks::<2>()
                .0
                .iter()
                .map(|sample| u16::from_le_bytes(*sample))
                .collect();
            if alpha {
                Pixels::Rgba16(samples)
            } else {
                Pixels::Rgb16(samples)
            }
        }
    };
    Image::new(width, height, pixels, None, 1)
}

/// The pixel format picos asks WIC for: RGB or RGBA, 8 or 16 bits per
/// channel, as the frame stores them.
struct Layout {
    format: GUID,
    alpha: bool,
    deep: bool,
}

impl Layout {
    fn of(factory: &IWICImagingFactory, native: GUID) -> windows::core::Result<Self> {
        // SAFETY: COM calls through `windows`' wrappers with a GUID that
        // is a local; `GetChannelMask` writes at most the length of the
        // buffer it is given.
        let (alpha, deep) = unsafe {
            let info: IWICPixelFormatInfo2 =
                factory.CreateComponentInfo(&raw const native)?.cast()?;
            // The first channel's mask, as bits per pixel over channels
            // counts padding: 32bpp BGR has three 8-bit channels. (An
            // empty buffer is refused rather than measured.)
            let mut mask = vec![0u8; info.GetBitsPerPixel()?.div_ceil(8) as usize];
            let mut length = 0;
            info.GetChannelMask(0, &mut mask, &raw mut length)?;
            let bits: u32 = mask.iter().map(|byte| byte.count_ones()).sum();
            // Only integer samples are kept at 16 bits: WIC converts
            // fixed-point and floating-point ones, which hold linear
            // light, to 8-bit sRGB itself.
            let integer = info.GetNumericRepresentation()?
                == WICPixelFormatNumericRepresentationUnsignedInteger;
            (info.SupportsTransparency()?.as_bool(), integer && bits > 8)
        };
        let format = match (deep, alpha) {
            (false, false) => GUID_WICPixelFormat24bppRGB,
            (false, true) => GUID_WICPixelFormat32bppRGBA,
            (true, false) => GUID_WICPixelFormat48bppRGB,
            (true, true) => GUID_WICPixelFormat64bppRGBA,
        };
        Ok(Self {
            format,
            alpha,
            deep,
        })
    }

    fn channels(&self) -> usize {
        if self.alpha { 4 } else { 3 }
    }

    fn bytes_per_sample(&self) -> usize {
        if self.deep { 2 } else { 1 }
    }
}

/// Sorts a WIC or COM failure for a picture compressed with `codec`.
fn failed(error: &windows::core::Error, codec: Codec) -> Error {
    let code = error.code();
    let message = || format!("{} ({:#010X})", error.message(), code.0);
    match code {
        MF_E_TOPO_CODEC_NOT_FOUND => Error::CodecMissing {
            hint: match codec {
                Codec::Hevc => Hint::HevcVideoExtensions,
                Codec::Other => Hint::NoDecoder,
            },
        },
        E_OUTOFMEMORY => too_large(),
        WINCODEC_ERR_UNKNOWNIMAGEFORMAT
        | WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT
        | WINCODEC_ERR_UNSUPPORTEDOPERATION
        | WINCODEC_ERR_COMPONENTNOTFOUND => Error::Unsupported(message()),
        // Win32 errors, such as a missing file or a denied one.
        code if (code.0 as u32) >> 16 == 0x8007 => {
            Error::Io(io::Error::from_raw_os_error(code.0 & 0xFFFF))
        }
        _ => Error::Damaged(message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(name)
    }

    /// Whether this PC has the HEIF Image Extensions, without which there
    /// is nothing to test but the hint.
    fn heif_extensions() -> bool {
        match check(Codec::Other) {
            Ok(()) => true,
            Err(Error::CodecMissing {
                hint: Hint::HeifImageExtensions,
            }) => false,
            Err(error) => panic!("{error}"),
        }
    }

    /// The dominant channel at each corner of an opaque 8-bit picture:
    /// top left, top right, bottom left, bottom right. Only the dominant
    /// channel, as WIC's AV1 colors are off (see the module's comment).
    fn corners(image: &Image) -> String {
        let Pixels::Rgb8(pixels) = &image.pixels else {
            panic!("an opaque 8-bit picture decodes to RGB8");
        };
        let (width, height) = (image.width as usize, image.height as usize);
        [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
        ]
        .into_iter()
        .map(|(x, y)| {
            let start = (y * width + x) * 3;
            match pixels[start..start + 3] {
                [r, g, b] if r > 200 && g < 100 && b < 100 => 'r',
                [r, g, b] if g > 200 && r < 100 && b < 100 => 'g',
                [r, g, b] if b > 200 && r < 100 && g < 100 => 'b',
                _ => '?',
            }
        })
        .collect()
    }

    #[test]
    fn hevc_needs_the_video_extensions_when_they_are_missing() {
        if !heif_extensions() {
            return;
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/hevc.heic");
        match (check(Codec::Hevc), decode(&path, Codec::Hevc)) {
            // This PC has the HEVC Video Extensions: the sample is 64 × 64
            // cropped to 64 × 48.
            (Ok(()), Ok(image)) => assert_eq!((image.width, image.height), (64, 48)),
            (
                Err(Error::CodecMissing { hint: checked }),
                Err(Error::CodecMissing { hint: decoded }),
            ) => {
                assert_eq!(checked, Hint::HevcVideoExtensions);
                assert_eq!(decoded, Hint::HevcVideoExtensions);
            }
            other => panic!("check and decode disagree: {other:?}"),
        }
    }

    /// WIC turns the picture itself (`irot` 1: a quarter turn
    /// anticlockwise), so the orientation left to apply is 1. Stored, the
    /// picture is red at the top left, blue at the top right and bottom
    /// left, and green at the bottom right.
    #[test]
    fn av1_pictures_come_turned_upright() {
        if !heif_extensions() {
            return;
        }
        let image = match decode(&fixture("av1-rotated.heif"), Codec::Other) {
            Ok(image) => image,
            // No AV1 Video Extension on this PC.
            Err(Error::CodecMissing { .. }) => return,
            Err(error) => panic!("{error}"),
        };
        assert_eq!((image.width, image.height, image.orientation), (48, 64, 1));
        assert_eq!(corners(&image), "bgrb");
    }

    /// WIC leaves the pixels in the file's color space and does not report
    /// its profile, so picos applies the container's: a profile that swaps
    /// red and blue changes nothing here.
    #[test]
    fn profiles_are_neither_applied_nor_reported() {
        if !heif_extensions() {
            return;
        }
        let image = match decode(&fixture("av1-swapped.heif"), Codec::Other) {
            Ok(image) => image,
            Err(Error::CodecMissing { .. }) => return,
            Err(error) => panic!("{error}"),
        };
        assert_eq!(image.icc_profile, None);
        assert_eq!(corners(&image), "rbbg");
    }

    #[test]
    fn missing_files_are_io_errors() {
        if !heif_extensions() {
            return;
        }
        match decode(&fixture("missing.heic"), Codec::Hevc) {
            Err(Error::Io(error)) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
            other => panic!("{other:?}"),
        }
    }
}
