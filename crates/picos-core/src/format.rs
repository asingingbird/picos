use std::path::Path;

use serde::Serialize;

use crate::raw;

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
    /// JPEG XL.
    Jxl,
    /// HEIF, HEIC among them: read by picos, decoded by the operating
    /// system (DESIGN.md §6.1).
    Heif,
    /// A camera RAW file, shown through the JPEG preview it embeds.
    /// Serializes as the RAW format alone, e.g. `"cr3"`.
    #[serde(untagged)]
    Raw(RawFormat),
    /// A video container played natively by the webview.
    /// Serializes as the video format alone, e.g. `"mp4"`.
    #[serde(untagged)]
    Video(VideoFormat),
}

/// Video container formats picos can open and play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoFormat {
    Mp4,
    Mov,
    Webm,
}

impl VideoFormat {
    pub const ALL: [Self; 3] = [Self::Mp4, Self::Mov, Self::Webm];

    /// The primary lowercase file extension of this format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Webm => "webm",
        }
    }

    /// Lowercase file extensions for this format.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Mp4 => &["mp4", "m4v"],
            Self::Mov => &["mov"],
            Self::Webm => &["webm"],
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::Mov => "video/quicktime",
            Self::Webm => "video/webm",
        }
    }
}

/// Camera RAW formats, which picos shows through their embedded preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RawFormat {
    /// Adobe's Digital Negative, written by many makes.
    Dng,
    /// Canon, until 2018.
    Cr2,
    /// Canon, since 2018: ISO base media, not TIFF.
    Cr3,
    /// Nikon.
    Nef,
    /// Sony.
    Arw,
    /// Olympus and OM System.
    Orf,
    /// Panasonic.
    Rw2,
    /// Pentax.
    Pef,
    /// Samsung.
    Srw,
    /// Fujifilm: its own header, then a JPEG and the sensor data.
    Raf,
}

impl RawFormat {
    pub const ALL: [Self; 10] = [
        Self::Dng,
        Self::Cr2,
        Self::Cr3,
        Self::Nef,
        Self::Arw,
        Self::Orf,
        Self::Rw2,
        Self::Pef,
        Self::Srw,
        Self::Raf,
    ];

    /// The lowercase file extension of this format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Dng => "dng",
            Self::Cr2 => "cr2",
            Self::Cr3 => "cr3",
            Self::Nef => "nef",
            Self::Arw => "arw",
            Self::Orf => "orf",
            Self::Rw2 => "rw2",
            Self::Pef => "pef",
            Self::Srw => "srw",
            Self::Raf => "raf",
        }
    }

    /// The type freedesktop.org's shared MIME database gives the format.
    fn mime_type(self) -> &'static str {
        match self {
            Self::Dng => "image/x-adobe-dng",
            Self::Cr2 => "image/x-canon-cr2",
            Self::Cr3 => "image/x-canon-cr3",
            Self::Nef => "image/x-nikon-nef",
            Self::Arw => "image/x-sony-arw",
            Self::Orf => "image/x-olympus-orf",
            Self::Rw2 => "image/x-panasonic-rw2",
            Self::Pef => "image/x-pentax-pef",
            Self::Srw => "image/x-samsung-srw",
            Self::Raf => "image/x-fuji-raf",
        }
    }

    /// Whether files of this format start like any TIFF file, so that only
    /// their extension (or, for DNG and CR2, a tag or a marker) tells them
    /// apart from one. ORF and RW2 change TIFF's magic number; RAF and CR3
    /// are not TIFF.
    fn tiff_magic(self) -> bool {
        matches!(
            self,
            Self::Dng | Self::Cr2 | Self::Nef | Self::Arw | Self::Pef | Self::Srw
        )
    }
}

impl ImageFormat {
    pub const ALL: [Self; 23] = [
        Self::Jpeg,
        Self::Png,
        Self::Gif,
        Self::Webp,
        Self::Bmp,
        Self::Ico,
        Self::Tiff,
        Self::Avif,
        Self::Jxl,
        Self::Heif,
        Self::Raw(RawFormat::Dng),
        Self::Raw(RawFormat::Cr2),
        Self::Raw(RawFormat::Cr3),
        Self::Raw(RawFormat::Nef),
        Self::Raw(RawFormat::Arw),
        Self::Raw(RawFormat::Orf),
        Self::Raw(RawFormat::Rw2),
        Self::Raw(RawFormat::Pef),
        Self::Raw(RawFormat::Srw),
        Self::Raw(RawFormat::Raf),
        Self::Video(VideoFormat::Mp4),
        Self::Video(VideoFormat::Mov),
        Self::Video(VideoFormat::Webm),
    ];

    /// Whether this format is a video container rather than a still image.
    pub fn is_video(self) -> bool {
        matches!(self, Self::Video(_))
    }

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
            Self::Jxl => &["jxl"],
            Self::Heif => &["heic", "heif"],
            Self::Raw(RawFormat::Dng) => &["dng"],
            Self::Raw(RawFormat::Cr2) => &["cr2"],
            Self::Raw(RawFormat::Cr3) => &["cr3"],
            Self::Raw(RawFormat::Nef) => &["nef"],
            Self::Raw(RawFormat::Arw) => &["arw"],
            Self::Raw(RawFormat::Orf) => &["orf"],
            Self::Raw(RawFormat::Rw2) => &["rw2"],
            Self::Raw(RawFormat::Pef) => &["pef"],
            Self::Raw(RawFormat::Srw) => &["srw"],
            Self::Raw(RawFormat::Raf) => &["raf"],
            Self::Video(video) => video.extensions(),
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
    /// deliberately not consulted: a mislabeled file is decoded as what it
    /// is. A RAW file that starts like any TIFF (NEF, ARW, PEF, SRW, and
    /// DNGs whose first directory lies past `header`) is detected as TIFF;
    /// [`ImageFormat::detect_named`] tells those apart by their name.
    pub fn detect(header: &[u8]) -> Option<Self> {
        if let Some(format) = detect_own(header) {
            return Some(format);
        }
        image::guess_format(header)
            .ok()
            .and_then(Self::from_image_format)
    }

    /// Detects the format of the file named `path` from its first bytes,
    /// as [`ImageFormat::detect`] does, except that a TIFF named as a RAW
    /// format that starts like any TIFF is taken as that RAW format.
    pub fn detect_named(header: &[u8], path: &Path) -> Option<Self> {
        match Self::detect(header)? {
            Self::Tiff => match Self::from_path(path) {
                Some(Self::Raw(raw)) if raw.tiff_magic() => Some(Self::Raw(raw)),
                _ => Some(Self::Tiff),
            },
            format => Some(format),
        }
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
            Self::Jxl => "image/jxl",
            Self::Heif => "image/heif",
            Self::Raw(raw) => raw.mime_type(),
            Self::Video(video) => video.mime_type(),
        }
    }

    /// Whether every desktop webview picos runs in (WebView2, WKWebView,
    /// WebKitGTK) decodes this format in an `<img>` element. Other formats
    /// are decoded in Rust before display (or played in `<video>` for video).
    pub fn webview_native(self) -> bool {
        matches!(
            self,
            Self::Jpeg | Self::Png | Self::Gif | Self::Webp | Self::Bmp | Self::Ico
        )
    }

    /// The `image` crate's name for this format; `None` for the formats
    /// it does not decode (JPEG XL, HEIF, RAW, and video).
    pub(crate) fn to_image_format(self) -> Option<image::ImageFormat> {
        match self {
            Self::Jpeg => Some(image::ImageFormat::Jpeg),
            Self::Png => Some(image::ImageFormat::Png),
            Self::Gif => Some(image::ImageFormat::Gif),
            Self::Webp => Some(image::ImageFormat::WebP),
            Self::Bmp => Some(image::ImageFormat::Bmp),
            Self::Ico => Some(image::ImageFormat::Ico),
            Self::Tiff => Some(image::ImageFormat::Tiff),
            Self::Avif => Some(image::ImageFormat::Avif),
            Self::Jxl | Self::Heif | Self::Raw(_) | Self::Video(_) => None,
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

/// The formats `image::guess_format` does not know, and the RAW formats
/// that would otherwise pass for TIFF but say what they are: CR2 by its
/// marker after the TIFF header, DNG by its version tag.
fn detect_own(header: &[u8]) -> Option<ImageFormat> {
    // A bare codestream, or the container's signature box.
    if header.starts_with(&[0xFF, 0x0A]) || header.starts_with(b"\0\0\0\x0CJXL \x0D\x0A\x87\x0A") {
        return Some(ImageFormat::Jxl);
    }
    if header.get(4..8) == Some(b"ftyp".as_slice()) && header.get(8..12) == Some(b"crx ".as_slice())
    {
        return Some(ImageFormat::Raw(RawFormat::Cr3));
    }
    if is_heif(header) {
        return Some(ImageFormat::Heif);
    }
    if let Some(video) = detect_video(header) {
        return Some(ImageFormat::Video(video));
    }
    if header.starts_with(b"FUJIFILMCCD-RAW ") {
        return Some(ImageFormat::Raw(RawFormat::Raf));
    }
    // TIFF with Olympus's or Panasonic's own magic numbers.
    for magic in [b"IIRO", b"IIRS", b"MMOR"] {
        if header.starts_with(magic) {
            return Some(ImageFormat::Raw(RawFormat::Orf));
        }
    }
    if header.starts_with(b"IIU\0") {
        return Some(ImageFormat::Raw(RawFormat::Rw2));
    }
    if header.starts_with(b"II*\0") && header.get(8..11) == Some(b"CR\x02".as_slice()) {
        return Some(ImageFormat::Raw(RawFormat::Cr2));
    }
    raw::is_dng(header).then_some(ImageFormat::Raw(RawFormat::Dng))
}

/// HEVC's brands (ISO/IEC 23008-12 Annex B): still pictures (`heic`,
/// `heix`, and their multi-layer `heim`, `heis`) and sequences (`hevc`,
/// `hevx`, `hevm`, `hevs`).
const HEVC_BRANDS: [&[u8; 4]; 8] = [
    b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"hevm", b"hevs",
];

/// Whether `header` starts with the `ftyp` box of a file picos opens as
/// HEIF: its major brand is one of HEVC's, or HEIF's generic `mif1` or
/// `msf1` with one of HEVC's or AVIF's `avif` among its compatible brands.
/// A file whose major brand is AVIF's own is AVIF; other ISO base media
/// files (MP4, QuickTime, a generic HEIF of another codec) are not.
fn is_heif(header: &[u8]) -> bool {
    if header.get(4..8) != Some(b"ftyp".as_slice()) {
        return false;
    }
    let Some(major) = header.get(8..12) else {
        return false;
    };
    if HEVC_BRANDS.iter().any(|brand| brand.as_slice() == major) {
        return true;
    }
    if major != b"mif1" && major != b"msf1" {
        return false;
    }
    // The box's size bounds its brands; they follow the minor version.
    let size = header
        .first_chunk::<4>()
        .map_or(0, |size| u32::from_be_bytes(*size) as usize);
    let brands = header.get(16..size.min(header.len())).unwrap_or_default();
    brands
        .as_chunks::<4>()
        .0
        .iter()
        .any(|brand| HEVC_BRANDS.contains(&brand) || brand == b"avif")
}

/// MP4 container major brands (excluding AVIF, HEIF, and CR3 which are checked first).
const MP4_BRANDS: [&[u8; 4]; 20] = [
    b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"mp41", b"mp42", b"avc1", b"M4V ",
    b"M4VH", b"M4VP", b"mp71", b"dash", b"msdh", b"msix", b"3gp4", b"3gp5", b"3gp6", b"3g2a",
];

fn detect_video(header: &[u8]) -> Option<VideoFormat> {
    if header.get(4..8) == Some(b"ftyp".as_slice())
        && let Some(major) = header.get(8..12)
    {
        if major == b"qt  " {
            return Some(VideoFormat::Mov);
        }
        if MP4_BRANDS.iter().any(|brand| brand.as_slice() == major) {
            return Some(VideoFormat::Mp4);
        }
    }
    if is_webm(header) {
        return Some(VideoFormat::Webm);
    }
    None
}

/// Whether `header` is an EBML header whose DocType element (`0x4282`) is `"webm"`.
fn is_webm(header: &[u8]) -> bool {
    if !header.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return false;
    }
    let Some((ebml_size, after_size)) = read_ebml_vint_size(header, 4) else {
        return false;
    };
    let end = ebml_size
        .and_then(|s| after_size.checked_add(usize::try_from(s).ok()?))
        .map_or(header.len(), |e| e.min(header.len()));
    let mut pos = after_size;
    while pos < end {
        let Some((id, after_id)) = read_ebml_id(header, pos) else {
            return false;
        };
        let Some((elem_size, body_start)) = read_ebml_vint_size(header, after_id) else {
            return false;
        };
        let Some(size) = elem_size.and_then(|s| usize::try_from(s).ok()) else {
            return false;
        };
        let Some(body_end) = body_start.checked_add(size) else {
            return false;
        };
        if body_end > end {
            return false;
        }
        if id == 0x4282 {
            return &header[body_start..body_end] == b"webm";
        }
        pos = body_end;
    }
    false
}

fn read_ebml_id(data: &[u8], pos: usize) -> Option<(u32, usize)> {
    let first = *data.get(pos)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 || pos.checked_add(id_len)? > data.len() {
        return None;
    }
    let mut id = 0u32;
    for &b in &data[pos..pos + id_len] {
        id = (id << 8) | u32::from(b);
    }
    Some((id, pos + id_len))
}

fn read_ebml_vint_size(data: &[u8], pos: usize) -> Option<(Option<u64>, usize)> {
    let first = *data.get(pos)?;
    let size_len = first.leading_zeros() as usize + 1;
    if size_len > 8 || pos.checked_add(size_len)? > data.len() {
        return None;
    }
    let mask = if size_len == 8 { 0 } else { 0xFFu8 >> size_len };
    let mut raw = u64::from(first & mask);
    let mut all_ones = (first & mask) == mask;
    for &b in &data[pos + 1..pos + size_len] {
        raw = (raw << 8) | u64::from(b);
        if b != 0xFF {
            all_ones = false;
        }
    }
    Some((if all_ones { None } else { Some(raw) }, pos + size_len))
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
        assert_eq!(
            ImageFormat::from_path(Path::new("IMG_0001.CR3")),
            Some(ImageFormat::Raw(RawFormat::Cr3))
        );
        assert_eq!(ImageFormat::from_extension("jxl"), Some(ImageFormat::Jxl));
    }

    #[test]
    fn every_extension_names_one_format() {
        let extensions: Vec<_> = supported_extensions().collect();
        let mut unique = extensions.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), extensions.len());
        for raw in RawFormat::ALL {
            assert!(extensions.contains(&raw.extension()), "{raw:?}");
            assert_eq!(
                ImageFormat::from_extension(raw.extension()),
                Some(ImageFormat::Raw(raw))
            );
        }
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
    fn new_formats_are_detected_by_their_signatures() {
        let detect = ImageFormat::detect;
        assert_eq!(detect(b"\xff\x0a\xfa\x7f"), Some(ImageFormat::Jxl));
        assert_eq!(
            detect(b"\0\0\0\x0cJXL \x0d\x0a\x87\x0a\0\0\0\x14ftypjxl "),
            Some(ImageFormat::Jxl)
        );
        // QuickTime movies and MP4 containers are detected as video.
        assert_eq!(
            detect(b"\0\0\0\x14ftypqt  \0\0\0\0qt  "),
            Some(ImageFormat::Video(VideoFormat::Mov))
        );
        assert_eq!(
            detect(b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom"),
            Some(ImageFormat::Raw(RawFormat::Cr3))
        );
        assert_eq!(
            detect(b"FUJIFILMCCD-RAW 0201FF389201"),
            Some(ImageFormat::Raw(RawFormat::Raf))
        );
        assert_eq!(
            detect(b"IIRO\x08\0\0\0"),
            Some(ImageFormat::Raw(RawFormat::Orf))
        );
        assert_eq!(
            detect(b"MMOR\0\0\0\x08"),
            Some(ImageFormat::Raw(RawFormat::Orf))
        );
        assert_eq!(
            detect(b"IIU\0\x18\0\0\0"),
            Some(ImageFormat::Raw(RawFormat::Rw2))
        );
        assert_eq!(
            detect(b"II*\0\x10\0\0\0CR\x02\0"),
            Some(ImageFormat::Raw(RawFormat::Cr2))
        );
        assert_eq!(detect(b"II*\0\x08\0\0\0\0\0"), Some(ImageFormat::Tiff));
    }

    #[test]
    fn heif_is_told_from_avif_and_other_iso_media_by_its_brands() {
        let detect = ImageFormat::detect;
        let heif = Some(ImageFormat::Heif);
        // An iPhone's HEIC, and HEVC brands as the major one.
        assert_eq!(detect(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic"), heif);
        assert_eq!(detect(b"\0\0\0\x18ftypheix\0\0\0\0mif1heix"), heif);
        assert_eq!(detect(b"\0\0\0\x18ftyphevc\0\0\0\0msf1hevc"), heif);
        // HEIF's generic brands with HEVC or AV1 pictures.
        assert_eq!(detect(b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic"), heif);
        assert_eq!(detect(b"\0\0\0\x20ftypmif1\0\0\0\0avifmif1miafMA1B"), heif);
        // AVIF's own major brand stays AVIF.
        assert_eq!(
            detect(b"\0\0\0\x20ftypavif\0\0\0\0avifmif1miafMA1B"),
            Some(ImageFormat::Avif)
        );
        // A generic HEIF of another codec, brands past the `ftyp` box, an
        // MP4 video, and a truncated box.
        assert_eq!(detect(b"\0\0\0\x18ftypmif1\0\0\0\0mif1miaf"), None);
        assert_eq!(detect(b"\0\0\0\x14ftypmif1\0\0\0\0mif1heic"), None);
        assert_eq!(
            detect(b"\0\0\0\x18ftypisom\0\0\0\0isomheic"),
            Some(ImageFormat::Video(VideoFormat::Mp4))
        );
        assert_eq!(detect(b"\0\0\0\x18ftypmif1"), None);
        assert_eq!(ImageFormat::from_extension("HEIC"), heif);
        assert_eq!(ImageFormat::from_extension("heif"), heif);
    }

    #[test]
    fn tiff_raw_formats_are_told_apart_by_name() {
        let tiff = b"II*\0\x08\0\0\0\0\0\0\0\0\0";
        let named = |name: &str| ImageFormat::detect_named(tiff, Path::new(name));
        assert_eq!(
            named("DSC_0001.NEF"),
            Some(ImageFormat::Raw(RawFormat::Nef))
        );
        assert_eq!(named("a.arw"), Some(ImageFormat::Raw(RawFormat::Arw)));
        assert_eq!(named("a.pef"), Some(ImageFormat::Raw(RawFormat::Pef)));
        assert_eq!(named("a.srw"), Some(ImageFormat::Raw(RawFormat::Srw)));
        assert_eq!(named("a.dng"), Some(ImageFormat::Raw(RawFormat::Dng)));
        assert_eq!(named("scan.tif"), Some(ImageFormat::Tiff));
        // A RAW name does not make other content RAW.
        let jpeg = b"\xff\xd8\xff\xe0\0\x10JFIF";
        assert_eq!(
            ImageFormat::detect_named(jpeg, Path::new("a.nef")),
            Some(ImageFormat::Jpeg)
        );
        // ORF's own magic number says what it is, whatever the name.
        assert_eq!(
            ImageFormat::detect_named(b"IIRO\x08\0\0\0", Path::new("a.tif")),
            Some(ImageFormat::Raw(RawFormat::Orf))
        );
    }

    #[test]
    fn formats_serialize_as_their_names() {
        let names: Vec<_> = [
            ImageFormat::Jxl,
            ImageFormat::Heif,
            ImageFormat::Raw(RawFormat::Cr3),
            ImageFormat::Video(VideoFormat::Mp4),
            ImageFormat::Video(VideoFormat::Mov),
            ImageFormat::Video(VideoFormat::Webm),
        ]
        .iter()
        .map(|format| serde_json::to_string(format).unwrap())
        .collect();
        assert_eq!(
            names,
            [
                r#""jxl""#,
                r#""heif""#,
                r#""cr3""#,
                r#""mp4""#,
                r#""mov""#,
                r#""webm""#
            ]
        );
    }

    #[test]
    fn video_formats_are_detected_by_extension_and_magic() {
        assert_eq!(
            ImageFormat::from_extension("MP4"),
            Some(ImageFormat::Video(VideoFormat::Mp4))
        );
        assert_eq!(
            ImageFormat::from_extension("m4v"),
            Some(ImageFormat::Video(VideoFormat::Mp4))
        );
        assert_eq!(
            ImageFormat::from_extension("MOV"),
            Some(ImageFormat::Video(VideoFormat::Mov))
        );
        assert_eq!(
            ImageFormat::from_extension("webm"),
            Some(ImageFormat::Video(VideoFormat::Webm))
        );
        assert!(ImageFormat::Video(VideoFormat::Mp4).is_video());
        assert!(!ImageFormat::Video(VideoFormat::Mp4).webview_native());
        assert!(!ImageFormat::Jpeg.is_video());

        assert_eq!(
            ImageFormat::detect(b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom"),
            Some(ImageFormat::Video(VideoFormat::Mp4))
        );
        assert_eq!(
            ImageFormat::detect(b"\0\0\0\x18ftypqt  \0\0\0\0qt  "),
            Some(ImageFormat::Video(VideoFormat::Mov))
        );
        // AVIF must not be classified as MP4.
        assert_eq!(
            ImageFormat::detect(b"\0\0\0\x1cftypavif\0\0\0\0mif1avifmiaf"),
            Some(ImageFormat::Avif)
        );
        // EBML WebM vs Matroska.
        let webm = [
            0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01, 0x42, 0x82, 0x84, b'w', b'e',
            b'b', b'm',
        ];
        assert_eq!(
            ImageFormat::detect(&webm),
            Some(ImageFormat::Video(VideoFormat::Webm))
        );
        let mkv = [
            0x1A, 0x45, 0xDF, 0xA3, 0xA3, 0x42, 0x86, 0x81, 0x01, 0x42, 0x82, 0x88, b'm', b'a',
            b't', b'r', b'o', b's', b'k', b'a',
        ];
        assert_eq!(ImageFormat::detect(&mkv), None);

        // WebM with Void padding before DocType and multi-byte VINT size.
        let webm_padded = [
            0x1A, 0x45, 0xDF, 0xA3, 0x40, 0x11, // EBML header size 17 (2-byte VINT)
            0xEC, 0x83, 0x00, 0x00, 0x00, // Void element (5 bytes)
            0x42, 0x86, 0x81, 0x01, // EBMLVersion (4 bytes)
            0x42, 0x82, 0x40, 0x04, b'w', b'e', b'b',
            b'm', // DocType (8 bytes, 2-byte VINT size)
        ];
        assert_eq!(
            ImageFormat::detect(&webm_padded),
            Some(ImageFormat::Video(VideoFormat::Webm))
        );
    }

    #[test]
    fn every_format_round_trips_through_image_crate() {
        for format in ImageFormat::ALL {
            if let Some(image_format) = format.to_image_format() {
                assert_eq!(ImageFormat::from_image_format(image_format), Some(format));
            }
        }
    }
}
