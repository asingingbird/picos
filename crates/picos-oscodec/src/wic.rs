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
//! picos decodes AV1 itself (DESIGN.md §6.1). For 8-bit HEVC pictures it
//! does the same for most color descriptions, though not for Apple's
//! Display P3 profile, which iPhones embed, nor for P3 or BT.2020 `nclx`;
//! [`uses_bt709_for_bt601`] asks it about a file's, so that picos can undo
//! it.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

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
/// HEIC file, reads its size, and fails only for its pixels). It is coded
/// 64 × 64 with the BT.601 matrix and cropped: red at the top left, lime
/// at the bottom right, blue elsewhere (`hevc_needs_the_video_extensions…`).
static HEVC_SAMPLE: &[u8] = include_bytes!("../assets/hevc.heic");

/// Set once a decode of [`HEVC_SAMPLE`] succeeded. A failure is not kept:
/// the user may install the extensions while picos runs.
static HEVC_DECODES: AtomicBool = AtomicBool::new(false);

/// What [`uses_bt709_for_bt601`] answered for each set of `colr` payloads
/// it was asked about, latest last. Files bring few distinct sets: an sRGB
/// or Display P3 profile, or libheif's `nclx`.
static BT709_ANSWERS: Mutex<Vec<(Vec<Vec<u8>>, bool)>> = Mutex::new(Vec::new());

/// How many answers [`BT709_ANSWERS`] keeps.
const ANSWERS_KEPT: usize = 16;

pub(crate) fn check(codec: Codec) -> Result<(), Error> {
    if codec == Codec::Hevc && !HEVC_DECODES.load(Ordering::Relaxed) {
        decode_memory(HEVC_SAMPLE, codec)?;
        HEVC_DECODES.store(true, Ordering::Relaxed);
        return Ok(());
    }
    let _com = Com::new()?;
    factory()?;
    heif_decoder()?;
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

/// Decodes the HEIF file `data` holds.
fn decode_memory(data: &[u8], codec: Codec) -> Result<Image, Error> {
    let _com = Com::new()?;
    let factory = factory()?;
    let decoder = heif_decoder()?;
    // SAFETY: COM calls through `windows`' wrappers; the stream reads
    // `data`, which outlives it and the decoder holding it: both are
    // released when this function returns.
    let stream = unsafe {
        let stream = factory
            .CreateStream()
            .map_err(|error| failed(&error, codec))?;
        stream
            .InitializeFromMemory(data)
            .map_err(|error| failed(&error, codec))?;
        stream
    };
    decode_stream(&factory, &decoder, &stream, codec)
}

pub(crate) fn uses_bt709_for_bt601(colr: &[&[u8]]) -> bool {
    let same = |key: &[Vec<u8>]| key.iter().map(Vec::as_slice).eq(colr.iter().copied());
    if let Some(&(_, answer)) = answers().iter().find(|(key, _)| same(key)) {
        return answer;
    }
    // Decoded without holding the lock, so another thread asking about
    // the same set meanwhile decodes it too.
    let Some(answer) = probe_file(colr)
        .and_then(|file| decode_memory(&file, Codec::Hevc).ok())
        .map(|image| converted_with_bt709(&image))
    else {
        return false;
    };
    let mut answers = answers();
    if answers.len() >= ANSWERS_KEPT {
        answers.remove(0);
    }
    answers.push((
        colr.iter().map(|payload| payload.to_vec()).collect(),
        answer,
    ));
    answer
}

fn answers() -> MutexGuard<'static, Vec<(Vec<Vec<u8>>, bool)>> {
    BT709_ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`HEVC_SAMPLE`]'s picture as an HEIF file of its own whose `colr`
/// properties are `colr`, in place of the sample's: its `hvcC` and `ispe`
/// only, so it shows uncropped, 64 × 64. An `nclx` keeps its color spaces
/// but says full range, as the picture is coded.
fn probe_file(colr: &[&[u8]]) -> Option<Vec<u8>> {
    let meta = child(HEVC_SAMPLE, b"meta")?.get(4..)?;
    let ipco = child(child(meta, b"iprp")?, b"ipco")?;
    let picture = child(HEVC_SAMPLE, b"mdat")?;

    let mut properties = vec![
        atom(b"hvcC", child(ipco, b"hvcC")?),
        atom(b"ispe", child(ipco, b"ispe")?),
    ];
    for payload in colr {
        let mut payload = payload.to_vec();
        if payload.starts_with(b"nclx") {
            *payload.get_mut(10)? |= 0x80;
        }
        properties.push(atom(b"colr", &payload));
    }
    // Seven bits index a property.
    let count = u8::try_from(properties.len())
        .ok()
        .filter(|&count| count < 0x80)?;
    // Version 0: one entry, item 1's properties in order, `hvcC` essential.
    let mut ipma = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 1, count];
    ipma.extend((1..=count).map(|index| if index == 1 { 0x80 | index } else { index }));
    let item_properties = [atom(b"ipco", &properties.concat()), atom(b"ipma", &ipma)].concat();

    let ftyp = atom(b"ftyp", b"heic\0\0\0\0mif1heic");
    // Version and flags, `pre_defined`, the handler, three reserved
    // words, and an empty name.
    let hdlr = atom(b"hdlr", &[&[0; 8][..], b"pict", &[0; 13]].concat());
    let pitm = atom(b"pitm", &[0, 0, 0, 0, 0, 1]);
    // Version 2: item 1, unprotected, HEVC, an empty name.
    let infe = atom(
        b"infe",
        &[&[2, 0, 0, 0, 0, 1, 0, 0][..], b"hvc1", &[0]].concat(),
    );
    let iinf = atom(b"iinf", &[&[0, 0, 0, 0, 0, 1][..], &infe].concat());
    let length = u32::try_from(picture.len()).ok()?;
    let meta = |offset: u32| {
        // Version 0, 4-byte offsets and lengths, no base offset: item 1
        // in this file, one extent.
        let mut iloc = vec![0, 0, 0, 0, 0x44, 0, 0, 1, 0, 1, 0, 0, 0, 1];
        iloc.extend(offset.to_be_bytes());
        iloc.extend(length.to_be_bytes());
        let iloc = atom(b"iloc", &iloc);
        let iprp = atom(b"iprp", &item_properties);
        atom(
            b"meta",
            &[&[0; 4][..], &hdlr, &pitm, &iinf, &iloc, &iprp].concat(),
        )
    };
    // The picture follows `mdat`'s header; the offset's value does not
    // change the size of `meta`.
    let offset = u32::try_from(ftyp.len() + meta(0).len() + 8).ok()?;
    Some([ftyp, meta(offset), atom(b"mdat", picture)].concat())
}

/// Whether WIC turned the YCbCr of the picture [`probe_file`] made into
/// RGB with the BT.709 matrix: its red quadrant then comes out about
/// (255, 25, 0) and its lime one (0, 216, 0); with BT.601, the matrix it
/// is coded with, (255, 0, 0) and (0, 255, 0).
fn converted_with_bt709(image: &Image) -> bool {
    let (samples, channels) = match &image.pixels {
        Pixels::Rgb8(samples) => (samples, 3),
        Pixels::Rgba8(samples) => (samples, 4),
        Pixels::Rgb16(_) | Pixels::Rgba16(_) => return false,
    };
    let width = image.width as usize;
    // The mean green of the 8 × 8 pixels from (`left`, `top`), inside a
    // quadrant.
    let green = |left: usize, top: usize| -> Option<i32> {
        let mut sum = 0;
        for y in top..top + 8 {
            for x in left..left + 8 {
                sum += i32::from(*samples.get((y * width + x) * channels + 1)?);
            }
        }
        Some(sum / 64)
    };
    let (Some(red), Some(lime)) = (green(12, 8), green(44, 32)) else {
        return false;
    };
    (red - 25).abs() + (lime - 216).abs() < red.abs() + (lime - 255).abs()
}

/// The payload of the first box of type `kind` among those `data` holds,
/// each with a 32-bit size, as in [`HEVC_SAMPLE`].
fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let mut rest = data;
    while let Some(header) = rest.get(..8) {
        let size = usize::try_from(u32::from_be_bytes(header[..4].try_into().ok()?)).ok()?;
        let payload = rest.get(8..size)?;
        if header[4..] == kind[..] {
            return Some(payload);
        }
        rest = &rest[size..];
    }
    None
}

/// A box of type `kind` holding `payload`.
fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(payload.len() + 8).unwrap_or(u32::MAX);
    [&size.to_be_bytes()[..], kind, payload].concat()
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

    /// [`HEVC_SAMPLE`]'s `nclx` with the primaries `primaries` and the full
    /// range flag `full_range`. As written, libheif's default: BT.709
    /// primaries, the sRGB transfer, the BT.601 matrix, full range.
    fn sample_nclx(primaries: u16, full_range: bool) -> Vec<u8> {
        let meta = child(HEVC_SAMPLE, b"meta").unwrap().get(4..).unwrap();
        let ipco = child(child(meta, b"iprp").unwrap(), b"ipco").unwrap();
        let mut nclx = child(ipco, b"colr").unwrap().to_vec();
        assert_eq!(nclx, b"nclx\0\x01\0\x0d\0\x06\x80");
        nclx[4..6].copy_from_slice(&primaries.to_be_bytes());
        nclx[10] = if full_range { 0x80 } else { 0 };
        nclx
    }

    #[test]
    fn bt601_converts_with_bt709_unless_the_gamut_is_wide() {
        if !heif_extensions() || check(Codec::Hevc).is_err() {
            return;
        }
        // BT.709 primaries, in either range, and no color information.
        assert!(uses_bt709_for_bt601(&[&sample_nclx(1, true)]));
        assert!(uses_bt709_for_bt601(&[&sample_nclx(1, false)]));
        assert!(uses_bt709_for_bt601(&[]));
        // Display P3 and BT.2020 primaries.
        assert!(!uses_bt709_for_bt601(&[&sample_nclx(12, true)]));
        assert!(!uses_bt709_for_bt601(&[&sample_nclx(9, true)]));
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
