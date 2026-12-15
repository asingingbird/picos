//! Image→PDF (DESIGN.md §6.10): images, in order, one per page, each
//! scaled to fit inside the page's margins and centered on it.
//!
//! [`plan`] lays a page out from the image's upright size and resolution
//! alone, so the UI can preview the pages without decoding anything;
//! [`make`] builds the file from the same plan, one image at a time.
//!
//! An 8-bit gray or color JPEG goes in as its own bytes (`DCTDecode`),
//! turned upright by its page's transform, so nothing is encoded again.
//! Every other image is decoded upright, as the viewer decodes it, and goes
//! in as lossless Flate-compressed 8-bit pixels, its transparency as a soft
//! mask. An RGB ICC profile goes in with the pixels it describes
//! (`ICCBased`); without one the pixels are taken as sRGB.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use image::codecs::jpeg::JpegDecoder;
use image::metadata::Orientation as ImageOrientation;
use image::{DynamicImage, ImageDecoder};
use lopdf::{Dictionary as PdfDict, Object, ObjectId, Stream as PdfStream, dictionary};
use printpdf::{DateTime, PdfDocument, PdfSaveOptions};
use serde::{Deserialize, Serialize};

use crate::probe::{probe_file, swaps_axes};
use crate::render::{self, Decoded};
use crate::{Error, ImageFormat, Result, icc};

/// Points (the PDF unit, 1/72 inch) per millimetre.
const POINTS_PER_MM: f64 = 72.0 / 25.4;

/// The longest page side PDF readers take: 200 inches (ISO 32000-1,
/// Annex C).
pub const MAX_PAGE_SIDE: f64 = 14_400.0;

/// The shortest page side, for the same reason as [`MAX_PAGE_SIDE`].
pub const MIN_PAGE_SIDE: f64 = 3.0;

/// The resolution of an image whose file records none, in pixels per inch:
/// a pixel to a point.
pub const DEFAULT_DPI: f64 = 72.0;

/// The paper a page is, or the image's own size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageSize {
    /// 210 × 297 mm.
    A4,
    /// 8.5 × 11 in.
    Letter,
    /// 8.5 × 14 in.
    Legal,
    /// 297 × 420 mm.
    A3,
    /// 148 × 210 mm.
    A5,
    /// The image at its own size: its pixels at the resolution its file
    /// records, or [`DEFAULT_DPI`], with the margins around it.
    Image,
}

impl PageSize {
    /// Width and height in points, upright; `None` for [`PageSize::Image`].
    pub fn portrait(self) -> Option<(f64, f64)> {
        let millimeters =
            |width: f64, height: f64| Some((width * POINTS_PER_MM, height * POINTS_PER_MM));
        match self {
            Self::A4 => millimeters(210.0, 297.0),
            Self::Letter => Some((612.0, 792.0)),
            Self::Legal => Some((612.0, 1008.0)),
            Self::A3 => millimeters(297.0, 420.0),
            Self::A5 => millimeters(148.0, 210.0),
            Self::Image => None,
        }
    }
}

/// Which way a paper page stands. A page of the image's own size takes the
/// image's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    Portrait,
    Landscape,
    /// Each page follows its image: landscape when the image is wider than
    /// tall, portrait otherwise.
    Auto,
}

/// The empty band inside every edge of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Margin {
    None,
    Small,
    Medium,
    Large,
}

impl Margin {
    /// The width of the band in millimetres: 0, 5, 10, or 20. Small stays
    /// clear of what most printers cannot print; Large is near the inch of
    /// a typed page.
    pub fn millimeters(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Small => 5.0,
            Self::Medium => 10.0,
            Self::Large => 20.0,
        }
    }
}

/// How [`plan`] and [`make`] lay out pages (DESIGN.md §6.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfOptions {
    pub page_size: PageSize,
    pub orientation: Orientation,
    pub margin: Margin,
}

/// An image as [`plan`] sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Width in pixels, upright (after the EXIF orientation).
    pub width: u32,
    /// Height in pixels, upright.
    pub height: u32,
    /// The resolution the file records, in pixels per inch, when it
    /// records a plausible one.
    pub dpi: Option<f64>,
}

/// A rectangle on a page, in points from the page's top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One page: its size, its margin, and where its image goes, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
    pub image: Area,
}

/// Lays out the page of an image `source` describes. On paper, the image
/// is scaled, keeping its proportions, to the largest size that fits inside
/// the margins, so a small image is enlarged to fill them too, and centered.
/// A page of the image's own size is the image at its resolution with the
/// margins around it, kept within [`MIN_PAGE_SIDE`] and [`MAX_PAGE_SIDE`]
/// (a larger image is scaled down to fit).
pub fn plan(source: Source, options: &PdfOptions) -> Page {
    let margin = options.margin.millimeters() * POINTS_PER_MM;
    let (width, height) = (
        f64::from(source.width.max(1)),
        f64::from(source.height.max(1)),
    );
    let (page_width, page_height, scale) = match options.page_size.portrait() {
        Some((short, long)) => {
            let landscape = match options.orientation {
                Orientation::Portrait => false,
                Orientation::Landscape => true,
                Orientation::Auto => width > height,
            };
            let (page_width, page_height) = if landscape {
                (long, short)
            } else {
                (short, long)
            };
            let scale =
                ((page_width - 2.0 * margin) / width).min((page_height - 2.0 * margin) / height);
            (page_width, page_height, scale)
        }
        None => {
            let room = MAX_PAGE_SIDE - 2.0 * margin;
            let dpi = source.dpi.filter(|dpi| *dpi > 0.0).unwrap_or(DEFAULT_DPI);
            let scale = (72.0 / dpi).min(room / width).min(room / height);
            let side = |length: f64| (length * scale + 2.0 * margin).max(MIN_PAGE_SIDE);
            (side(width), side(height), scale)
        }
    };
    let (image_width, image_height) = (width * scale, height * scale);
    Page {
        width: page_width,
        height: page_height,
        margin,
        image: Area {
            x: (page_width - image_width) / 2.0,
            y: (page_height - image_height) / 2.0,
            width: image_width,
            height: image_height,
        },
    }
}

/// What [`plan`] needs of the image file at `path`, read without decoding
/// its pixels.
pub fn source(path: &Path) -> Result<Source> {
    let info = probe_file(path)?;
    let dpi = resolution(&mut BufReader::new(File::open(path)?), info.format)?;
    Ok(Source {
        width: info.width,
        height: info.height,
        dpi,
    })
}

/// Lowest and highest resolutions taken from a file, in pixels per inch;
/// a value outside them is a placeholder or a mistake.
const PLAUSIBLE_DPI: std::ops::RangeInclusive<f64> = 1.0..=20_000.0;

/// The resolution the image file `reader` holds records, in pixels per
/// inch: a JPEG's JFIF density, a PNG's `pHYs` chunk, and else the EXIF
/// `XResolution` of formats that carry EXIF. Only the horizontal one is
/// read: pixels are taken as square. `None` when there is none, or only a
/// ratio, or an implausible value. Only I/O errors are errors.
fn resolution<R: BufRead + Seek>(reader: &mut R, format: ImageFormat) -> Result<Option<f64>> {
    let own = match format {
        ImageFormat::Jpeg => jfif_dpi(reader.fill_buf()?),
        ImageFormat::Png => png_dpi(reader)?,
        _ => None,
    };
    let dpi = match own {
        Some(dpi) => Some(dpi),
        None if carries_exif(format) => {
            reader.rewind()?;
            exif_dpi(reader)?
        }
        None => None,
    };
    Ok(dpi.filter(|dpi| PLAUSIBLE_DPI.contains(dpi)))
}

/// Formats whose containers can hold EXIF data that `kamadak-exif` reads.
fn carries_exif(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::Tiff
            | ImageFormat::Webp
            | ImageFormat::Avif
            | ImageFormat::Heif
    )
}

/// The density of a JFIF APP0 segment right after the start of the JPEG
/// that `head` starts with: units (1 per inch, 2 per centimetre), then the
/// horizontal density.
fn jfif_dpi(head: &[u8]) -> Option<f64> {
    if head.get(..4)? != [0xFF, 0xD8, 0xFF, 0xE0] || head.get(6..11)? != b"JFIF\0" {
        return None;
    }
    let density = f64::from(u16::from_be_bytes([*head.get(14)?, *head.get(15)?]));
    match head.get(13)? {
        1 => Some(density),
        2 => Some(density * 2.54),
        _ => None,
    }
}

/// The density of the `pHYs` chunk of the PNG `reader` holds, when its unit
/// is the metre; the chunk comes before the image data, so the walk stops
/// there.
fn png_dpi<R: Read + Seek>(reader: &mut R) -> Result<Option<f64>> {
    reader.seek(SeekFrom::Start(8))?;
    let mut header = [0; 8];
    loop {
        if reader.read_exact(&mut header).is_err() {
            return Ok(None);
        }
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
        match &header[4..] {
            b"pHYs" if length == 9 => {
                let mut chunk = [0; 9];
                if reader.read_exact(&mut chunk).is_err() {
                    return Ok(None);
                }
                let per_metre = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                return Ok((chunk[8] == 1).then(|| f64::from(per_metre) * 0.0254));
            }
            b"IDAT" | b"IEND" => return Ok(None),
            // The chunk's data, then its CRC.
            _ => reader.seek(SeekFrom::Current(i64::from(length) + 4))?,
        };
    }
}

/// The EXIF `XResolution` of the file `reader` holds, in its
/// `ResolutionUnit` (inches unless it says centimetres).
fn exif_dpi<R: BufRead + Seek>(reader: &mut R) -> Result<Option<f64>> {
    let exif = match exif::Reader::new().read_from_container(reader) {
        Ok(exif) => exif,
        Err(exif::Error::Io(error)) => return Err(error.into()),
        Err(_) => return Ok(None),
    };
    let Some(exif::Value::Rational(values)) = exif
        .get_field(exif::Tag::XResolution, exif::In::PRIMARY)
        .map(|field| &field.value)
    else {
        return Ok(None);
    };
    let Some(density) = values.first().map(exif::Rational::to_f64) else {
        return Ok(None);
    };
    let unit = exif
        .get_field(exif::Tag::ResolutionUnit, exif::In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .unwrap_or(2);
    Ok(match unit {
        2 => Some(density),
        3 => Some(density * 2.54),
        _ => None,
    })
}

/// Builds a PDF of the images at `paths`, one page each in that order,
/// laid out as [`plan`] lays them out, and returns its bytes. `title`
/// names the document in its properties.
pub fn make(paths: &[PathBuf], options: &PdfOptions, title: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    write_to(paths, options, title, &mut bytes)?;
    Ok(bytes)
}

/// Builds a PDF of the images at `paths`, one page each in that order,
/// laid out as [`plan`] lays them out, and streams it directly to `writer`.
///
/// Images are read one at a time and moved directly into the PDF object
/// table (with identical ICC profiles deduplicated into a single shared
/// stream object), avoiding duplicate in-memory copies of image streams.
pub fn write_to<W: Write>(
    paths: &[PathBuf],
    options: &PdfOptions,
    title: &str,
    writer: &mut W,
) -> Result<()> {
    if paths.is_empty() {
        return Err(Error::InvalidEdit("a PDF needs at least one image"));
    }
    let mut document = PdfDocument::new(title);
    let info = &mut document.metadata.info;
    info.creator = "picos".into();
    info.producer = "picos (printpdf)".into();
    let now = DateTime::now();
    info.creation_date = now;
    info.modification_date = now;
    info.metadata_date = now;

    let save = PdfSaveOptions {
        optimize: false,
        subset_fonts: false,
        secure: true,
        image_optimization: None,
    };
    let mut pdf = document.to_lopdf_document(&save, &mut Vec::new());
    drop(document);
    // printpdf heads every file 1.3; soft masks arrived in 1.4.
    pdf.version = "1.4".into();
    tidy_info(&mut pdf);

    let pages_id = pages_root_id(&mut pdf)?;
    let mut icc_objects: HashMap<Vec<u8>, ObjectId> = HashMap::new();
    let mut kids = Vec::with_capacity(paths.len());

    for (index, path) in paths.iter().enumerate() {
        let embedded = embed(path)?;
        let image_id = add_embedded(&mut pdf, &mut icc_objects, embedded.stream);
        let page = plan(embedded.source, options);
        let page_id = add_page(
            &mut pdf,
            pages_id,
            &page,
            index + 1,
            image_id,
            embedded.orientation,
        )?;
        kids.push(Object::Reference(page_id));
    }

    let pages_dict = pdf
        .get_dictionary_mut(pages_id)
        .map_err(|error| Error::Encode(error.to_string()))?;
    pages_dict.set("Count", kids.len() as i64);
    pages_dict.set("Kids", Object::Array(kids));

    pdf.save_to(writer)
        .map_err(|error| Error::Encode(error.to_string()))?;
    Ok(())
}

/// Returns the `/Pages` root dictionary's object ID, creating one and
/// linking it from the catalog if the empty skeleton does not yet have one.
fn pages_root_id(pdf: &mut lopdf::Document) -> Result<ObjectId> {
    if let Ok(catalog) = pdf.catalog()
        && let Ok(id) = catalog.get(b"Pages").and_then(Object::as_reference)
    {
        return Ok(id);
    }
    let pages_id = pdf.add_object(dictionary! {
        "Type" => "Pages",
        "Kids" => Object::Array(Vec::new()),
        "Count" => 0i64,
    });
    let catalog = pdf
        .catalog_mut()
        .map_err(|error| Error::Encode(error.to_string()))?;
    catalog.set("Pages", pages_id);
    Ok(pages_id)
}

/// Inserts an image stream (and its optional soft mask and deduplicated ICC
/// profile) directly into `pdf`, returning the image XObject's ID.
fn add_embedded(
    pdf: &mut lopdf::Document,
    icc_objects: &mut HashMap<Vec<u8>, ObjectId>,
    image: ImageStream,
) -> ObjectId {
    let color_space = match image.icc_profile {
        Some(profile) => {
            let icc_id = match icc_objects.get(&profile) {
                Some(&id) => id,
                None => {
                    let mut stream = PdfStream::new(
                        dictionary! {
                            "N" => 3i64,
                            "Alternate" => Object::Name(b"DeviceRGB".to_vec()),
                        },
                        profile.clone(),
                    );
                    let _ = stream.compress();
                    let id = pdf.add_object(Object::Stream(stream));
                    icc_objects.insert(profile, id);
                    id
                }
            };
            Object::Array(vec![
                Object::Name(b"ICCBased".to_vec()),
                Object::Reference(icc_id),
            ])
        }
        None if image.gray => Object::Name(b"DeviceGray".to_vec()),
        None => Object::Name(b"DeviceRGB".to_vec()),
    };

    let mut dict = image_dict(image.width, image.height, color_space, image.filter);
    if let Some(parms) = image.decode_parms {
        dict.set("DecodeParms", parms);
    }
    if let Some(mask) = image.smask {
        let mut mask_dict = image_dict(
            image.width,
            image.height,
            Object::Name(b"DeviceGray".to_vec()),
            "FlateDecode",
        );
        mask_dict.set("DecodeParms", mask.decode_parms);
        let mask_id = pdf.add_object(Object::Stream(PdfStream::new(mask_dict, mask.content)));
        dict.set("SMask", mask_id);
    }
    pdf.add_object(Object::Stream(PdfStream::new(dict, image.content)))
}

/// Adds one page drawing `image_id` at `page`, turned by `orientation`.
fn add_page(
    pdf: &mut lopdf::Document,
    pages_id: ObjectId,
    page: &Page,
    number: usize,
    image_id: ObjectId,
    orientation: ImageOrientation,
) -> Result<ObjectId> {
    // PDF measures up from the bottom edge.
    let area = Area {
        y: page.height - page.image.y - page.image.height,
        ..page.image
    };
    let matrix = placement(area, orientation);
    let xobject_name = format!("Im{number}");
    let content = lopdf::content::Content {
        operations: vec![
            lopdf::content::Operation::new("q", Vec::new()),
            lopdf::content::Operation::new("cm", matrix.into_iter().map(Object::Real).collect()),
            lopdf::content::Operation::new(
                "Do",
                vec![Object::Name(xobject_name.as_bytes().to_vec())],
            ),
            lopdf::content::Operation::new("Q", Vec::new()),
        ],
    };
    let encoded = content
        .encode()
        .map_err(|error| Error::Encode(error.to_string()))?;
    let mut content_stream = PdfStream::new(PdfDict::new(), encoded);
    let _ = content_stream.compress();
    let content_id = pdf.add_object(Object::Stream(content_stream));
    let rect = Object::Array(vec![
        Object::Real(0.0),
        Object::Real(0.0),
        Object::Real(page.width as f32),
        Object::Real(page.height as f32),
    ]);
    let mut xobjects = PdfDict::new();
    xobjects.set(xobject_name, image_id);
    let page_id = pdf.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => rect.clone(),
        "TrimBox" => rect.clone(),
        "CropBox" => rect,
        "Resources" => dictionary! {
            "XObject" => xobjects,
        },
        "Contents" => content_id,
    });
    Ok(page_id)
}

/// The matrix `[a b c d e f]` that maps the unit square an image is drawn
/// in onto `area` (measured up from the bottom of the page), turned as
/// `orientation` turns the stored pixels upright. The square holds the
/// stored pixels with their first row at its top (ISO 32000-1, 8.9.4).
fn placement(area: Area, orientation: ImageOrientation) -> [f32; 6] {
    let Area {
        x,
        y,
        width: w,
        height: h,
    } = area;
    let matrix = match orientation {
        ImageOrientation::NoTransforms => [w, 0.0, 0.0, h, x, y],
        ImageOrientation::FlipHorizontal => [-w, 0.0, 0.0, h, x + w, y],
        ImageOrientation::Rotate180 => [-w, 0.0, 0.0, -h, x + w, y + h],
        ImageOrientation::FlipVertical => [w, 0.0, 0.0, -h, x, y + h],
        // EXIF 5, the transpose: stored rows become columns, left to right.
        ImageOrientation::Rotate90FlipH => [0.0, -h, -w, 0.0, x + w, y + h],
        // EXIF 6: the stored top row becomes the right column.
        ImageOrientation::Rotate90 => [0.0, -h, w, 0.0, x, y + h],
        // EXIF 7, the transverse.
        ImageOrientation::Rotate270FlipH => [0.0, h, w, 0.0, x, y],
        // EXIF 8: the stored top row becomes the left column.
        ImageOrientation::Rotate270 => [0.0, h, -w, 0.0, x + w, y],
    };
    matrix.map(|value| value as f32)
}

/// Drops what printpdf writes into every file's document information
/// dictionary but picos has nothing for: an empty author, subject,
/// keywords, and identifier, and an empty PDF/X version, which would claim
/// a standard the file does not follow.
fn tidy_info(pdf: &mut lopdf::Document) {
    let Ok(id) = pdf
        .trailer
        .get(b"Info")
        .and_then(lopdf::Object::as_reference)
    else {
        return;
    };
    if let Ok(info) = pdf.get_dictionary_mut(id) {
        for key in [
            b"Author".as_slice(),
            b"Subject",
            b"Keywords",
            b"Identifier",
            b"GTS_PDFXVersion",
        ] {
            info.remove(key);
        }
    }
}

/// An image's stream, and what places it on its page.
struct Embedded {
    stream: ImageStream,
    /// The image upright, as [`plan`] takes it.
    source: Source,
    /// How the page's transform turns the stored pixels upright.
    orientation: ImageOrientation,
}

/// Encoded PDF stream payload for one image, before insertion into `lopdf`.
struct ImageStream {
    width: u32,
    height: u32,
    gray: bool,
    icc_profile: Option<Vec<u8>>,
    filter: &'static str,
    decode_parms: Option<Object>,
    content: Vec<u8>,
    smask: Option<SoftMask>,
}

struct SoftMask {
    decode_parms: Object,
    content: Vec<u8>,
}

/// The image at `path`, ready for its page: a JPEG that
/// [`dct_components`] takes as its own bytes, anything else decoded.
fn embed(path: &Path) -> Result<Embedded> {
    let mut reader = BufReader::new(File::open(path)?);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    if format == ImageFormat::Jpeg {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        if let Some(components) = dct_components(&bytes) {
            return jpeg(bytes, components);
        }
    }
    reader.rewind()?;
    let dpi = resolution(&mut reader, format)?;
    drop(reader);
    pixels(render::decode_file(path)?, dpi)
}

/// The component count of the JPEG `bytes` when a PDF reader's `DCTDecode`
/// shows it as picos does: 8-bit, Huffman-coded baseline, extended, or
/// progressive, gray or YCbCr. `None` for anything else, which is decoded
/// instead: CMYK and YCCK, 12-bit, lossless, hierarchical, and arithmetic
/// coding, and RGB stored without the Adobe marker that tells a reader so
/// (component IDs `R`, `G`, `B`, which a reader would take as YCbCr).
fn dct_components(bytes: &[u8]) -> Option<u8> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        // A marker may be preceded by any number of fill bytes.
        while *bytes.get(at)? == 0xFF {
            at += 1;
        }
        let marker = bytes[at];
        at += 1;
        match marker {
            // Markers without a segment.
            0x01 | 0xD0..=0xD7 => continue,
            // The image data or its end, before any frame.
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
        let segment = bytes.get(at + 2..at + length)?;
        match marker {
            0xC0..=0xC2 => {
                // Precision, height, width, component count, then an ID,
                // sampling, and table for each component.
                let (precision, count) = (*segment.first()?, *segment.get(5)?);
                let ids = segment.get(6..6 + 3 * usize::from(count))?;
                let rgb = ids.iter().step_by(3).eq(b"RGB");
                return (precision == 8 && (count == 1 || (count == 3 && !rgb))).then_some(count);
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
            _ => at += length,
        }
    }
}

/// A JPEG of `components` (1 or 3) as its own bytes, which the PDF reader
/// decodes (`DCTDecode`). Its stored pixels stay as they are: the page's
/// transform applies its orientation. Its RGB profile goes in beside it,
/// since readers ignore a profile inside the JPEG.
fn jpeg(bytes: Vec<u8>, components: u8) -> Result<Embedded> {
    let dpi = resolution(&mut Cursor::new(&bytes), ImageFormat::Jpeg)?;
    let mut decoder = JpegDecoder::new(Cursor::new(&bytes))?;
    let orientation = decoder.orientation()?;
    let profile = decoder
        .icc_profile()?
        .filter(|profile| components == 3 && icc::describes_rgb(profile));
    let (width, height) = decoder.dimensions();
    drop(decoder);
    let (upright_width, upright_height) = if swaps_axes(orientation) {
        (height, width)
    } else {
        (width, height)
    };
    Ok(Embedded {
        stream: ImageStream {
            width,
            height,
            gray: components == 1,
            icc_profile: profile,
            filter: "DCTDecode",
            decode_parms: None,
            content: bytes,
            smask: None,
        },
        source: Source {
            width: upright_width,
            height: upright_height,
            dpi,
        },
        orientation,
    })
}

/// Decoded pixels as lossless 8-bit samples: gray when the image has no
/// color and no profile, RGB otherwise, each row filtered with the PNG Paeth
/// predictor and Flate-compressed. Transparency, when a pixel has any, goes
/// in as a soft mask.
fn pixels(decoded: Decoded, dpi: Option<f64>) -> Result<Embedded> {
    let Decoded { image, icc_profile } = decoded;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err(Error::InvalidEdit("an image for the PDF has no pixels"));
    }
    let gray = icc_profile.is_none() && !image.color().has_color();
    let alpha = image.color().has_alpha();
    let image = match (gray, alpha) {
        (true, false) => DynamicImage::ImageLuma8(image.into_luma8()),
        (true, true) => DynamicImage::ImageLumaA8(image.into_luma_alpha8()),
        (false, false) => DynamicImage::ImageRgb8(image.into_rgb8()),
        (false, true) => DynamicImage::ImageRgba8(image.into_rgba8()),
    };
    let colors = if gray { 1 } else { 3 };
    let mut color = Predicted::new(width, colors);
    let mut mask = alpha.then(|| Predicted::new(width, 1));
    let mut opaque = true;
    let row = width as usize * (colors + usize::from(alpha));
    let mut color_row = vec![0; width as usize * colors];
    let mut alpha_row = vec![0; width as usize];
    for samples in image.as_bytes().chunks_exact(row) {
        let Some(mask) = &mut mask else {
            color.push(samples)?;
            continue;
        };
        for ((pixel, without_alpha), alpha) in samples
            .chunks_exact(colors + 1)
            .zip(color_row.chunks_exact_mut(colors))
            .zip(&mut alpha_row)
        {
            without_alpha.copy_from_slice(&pixel[..colors]);
            *alpha = pixel[colors];
        }
        opaque &= alpha_row.iter().all(|&alpha| alpha == u8::MAX);
        color.push(&color_row)?;
        mask.push(&alpha_row)?;
    }
    drop(image);

    let smask = match mask.filter(|_| !opaque) {
        Some(mask) => Some(SoftMask {
            decode_parms: mask.decode_parms(),
            content: mask.finish()?,
        }),
        None => None,
    };
    let decode_parms = color.decode_parms();
    let content = color.finish()?;
    Ok(Embedded {
        stream: ImageStream {
            width,
            height,
            gray,
            icc_profile,
            filter: "FlateDecode",
            decode_parms: Some(decode_parms),
            content,
            smask,
        },
        source: Source { width, height, dpi },
        orientation: ImageOrientation::NoTransforms,
    })
}

/// Rows of 8-bit samples, each filtered with the PNG Paeth predictor and
/// Flate-compressed, as `/Predictor 15` tells a reader (ISO 32000-1,
/// 7.4.4.4). Predicting each sample from its neighbors leaves small
/// numbers that compress far better than a photograph's own samples.
struct Predicted {
    encoder: ZlibEncoder<Vec<u8>>,
    /// The row before, unfiltered; zeros before the first.
    previous: Vec<u8>,
    filtered: Vec<u8>,
    /// Samples per pixel.
    colors: usize,
    columns: u32,
}

/// The PNG filter type of the Paeth predictor, which starts each row.
const PAETH: u8 = 4;

impl Predicted {
    fn new(columns: u32, colors: usize) -> Self {
        let row = columns as usize * colors;
        Self {
            encoder: ZlibEncoder::new(Vec::new(), Compression::default()),
            previous: vec![0; row],
            filtered: Vec::with_capacity(row + 1),
            colors,
            columns,
        }
    }

    /// Filters and compresses `row`, which holds `columns` pixels.
    fn push(&mut self, row: &[u8]) -> Result<()> {
        let colors = self.colors;
        self.filtered.clear();
        self.filtered.push(PAETH);
        for (index, (&sample, &up)) in row.iter().zip(&self.previous).enumerate() {
            let (left, up_left) = match index.checked_sub(colors) {
                Some(before) => (row[before], self.previous[before]),
                None => (0, 0),
            };
            self.filtered
                .push(sample.wrapping_sub(paeth(left, up, up_left)));
        }
        self.encoder.write_all(&self.filtered)?;
        self.previous.copy_from_slice(row);
        Ok(())
    }

    /// What a reader needs to undo the predictor.
    fn decode_parms(&self) -> Object {
        Object::Dictionary(dictionary! {
            "Predictor" => 15i64,
            "Colors" => self.colors as i64,
            "BitsPerComponent" => 8i64,
            "Columns" => i64::from(self.columns),
        })
    }

    fn finish(self) -> Result<Vec<u8>> {
        Ok(self.encoder.finish()?)
    }
}

/// The PNG Paeth predictor: of the samples to the left, above, and above
/// left, the one nearest `left + up - up_left`.
fn paeth(left: u8, up: u8, up_left: u8) -> u8 {
    let estimate = i16::from(left) + i16::from(up) - i16::from(up_left);
    let distance = |sample: u8| (estimate - i16::from(sample)).abs();
    let (to_left, to_up, to_up_left) = (distance(left), distance(up), distance(up_left));
    if to_left <= to_up && to_left <= to_up_left {
        left
    } else if to_up <= to_up_left {
        up
    } else {
        up_left
    }
}

/// The dictionary of an 8-bit image stream of `width` × `height` samples
/// in `color_space`, encoded with `filter`.
fn image_dict(width: u32, height: u32, color_space: Object, filter: &str) -> PdfDict {
    dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => i64::from(width),
        "Height" => i64::from(height),
        "BitsPerComponent" => 8i64,
        "ColorSpace" => color_space,
        "Filter" => Object::Name(filter.as_bytes().to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use image::codecs::jpeg::{JpegEncoder, PixelDensity, PixelDensityUnit};
    use image::codecs::png::PngEncoder;
    use image::{GrayImage, ImageEncoder, Luma, Rgb, RgbImage, Rgba, RgbaImage};
    use lopdf::{Document, Object, Stream};

    use super::*;
    use crate::icc::tests::rgb_profile;
    use crate::probe::tests::{jpeg_bytes, with_exif, with_exif_orientation};
    use crate::render::tests::write_tagged_png;

    const PAPER: [PageSize; 5] = [
        PageSize::A4,
        PageSize::Letter,
        PageSize::Legal,
        PageSize::A3,
        PageSize::A5,
    ];
    const ORIENTATIONS: [Orientation; 3] = [
        Orientation::Portrait,
        Orientation::Landscape,
        Orientation::Auto,
    ];
    const MARGINS: [Margin; 4] = [Margin::None, Margin::Small, Margin::Medium, Margin::Large];

    fn options(page_size: PageSize, orientation: Orientation, margin: Margin) -> PdfOptions {
        PdfOptions {
            page_size,
            orientation,
            margin,
        }
    }

    fn sized(width: u32, height: u32) -> Source {
        Source {
            width,
            height,
            dpi: None,
        }
    }

    #[track_caller]
    fn assert_near(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 0.01,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn paper_is_its_standard_size_in_points() {
        let expected = [
            (595.28, 841.89),
            (612.0, 792.0),
            (612.0, 1008.0),
            (841.89, 1190.55),
            (419.53, 595.28),
        ];
        for (size, (width, height)) in PAPER.into_iter().zip(expected) {
            let page = plan(
                sized(10, 20),
                &options(size, Orientation::Portrait, Margin::None),
            );
            assert_near(page.width, width);
            assert_near(page.height, height);
        }
    }

    #[test]
    fn orientation_turns_the_paper_and_auto_follows_each_image() {
        let (wide, tall, square) = (sized(300, 200), sized(200, 300), sized(100, 100));
        for (source, orientation, landscape) in [
            (wide, Orientation::Portrait, false),
            (tall, Orientation::Landscape, true),
            (wide, Orientation::Auto, true),
            (tall, Orientation::Auto, false),
            (square, Orientation::Auto, false),
        ] {
            for size in PAPER {
                let page = plan(source, &options(size, orientation, Margin::Small));
                let (short, long) = size.portrait().unwrap();
                let expected = if landscape {
                    (long, short)
                } else {
                    (short, long)
                };
                assert_eq!(
                    (page.width, page.height),
                    expected,
                    "{source:?} {orientation:?}"
                );
            }
        }
    }

    #[test]
    fn images_fill_the_room_inside_the_margins_centered() {
        for source in [
            sized(4000, 3000),
            sized(1170, 2532),
            sized(16, 9),
            sized(1, 1),
        ] {
            for size in PAPER {
                for orientation in ORIENTATIONS {
                    for margin in MARGINS {
                        let page = plan(source, &options(size, orientation, margin));
                        let inset = margin.millimeters() * 72.0 / 25.4;
                        let image = page.image;
                        let context = format!("{source:?} {size:?} {orientation:?} {margin:?}");
                        assert_near(page.margin, inset);
                        assert!(
                            image.x >= inset - 1e-9 && image.y >= inset - 1e-9,
                            "{context}"
                        );
                        // Centered: as much room on one side as on the other.
                        assert_near(image.x, page.width - image.x - image.width);
                        assert_near(image.y, page.height - image.y - image.height);
                        // As large as fits, small images too.
                        assert!(
                            (image.width - (page.width - 2.0 * inset)).abs() < 1e-6
                                || (image.height - (page.height - 2.0 * inset)).abs() < 1e-6,
                            "{context}"
                        );
                        let ratio = f64::from(source.width) / f64::from(source.height);
                        assert!((image.width / image.height / ratio - 1.0).abs() < 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn a_page_of_the_image_size_takes_its_resolution_or_72_dpi() {
        let margin = 10.0 * 72.0 / 25.4;
        for orientation in ORIENTATIONS {
            let at = |dpi| {
                plan(
                    Source {
                        width: 600,
                        height: 300,
                        dpi,
                    },
                    &options(PageSize::Image, orientation, Margin::Medium),
                )
            };
            let page = at(None);
            assert_near(page.width, 600.0 + 2.0 * margin);
            assert_near(page.height, 300.0 + 2.0 * margin);
            assert_near(page.image.x, margin);
            assert_near(page.image.y, margin);
            let page = at(Some(300.0));
            assert_near(page.image.width, 144.0);
            assert_near(page.image.height, 72.0);
            assert_near(page.width, 144.0 + 2.0 * margin);
        }
    }

    #[test]
    fn a_page_of_the_image_size_stays_within_what_readers_take() {
        let fit = options(PageSize::Image, Orientation::Auto, Margin::None);
        let page = plan(sized(40_000, 10_000), &fit);
        assert_near(page.width, MAX_PAGE_SIDE);
        assert_near(page.height, 3600.0);
        let page = plan(sized(1, 1), &fit);
        assert_near(page.width, MIN_PAGE_SIDE);
        assert_near(page.image.width, 1.0);
        assert_near(page.image.x, 1.0);
    }

    /// EXIF holding an `XResolution` of `density` per `unit` (2 inch, 3
    /// centimetre).
    fn resolution_exif(density: u32, unit: u16) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
        tiff.extend_from_slice(&2u16.to_be_bytes());
        // XResolution, a RATIONAL stored after the IFD, at offset 38.
        tiff.extend_from_slice(&[0x01, 0x1A, 0, 5, 0, 0, 0, 1, 0, 0, 0, 38]);
        // ResolutionUnit, a SHORT.
        tiff.extend_from_slice(&[0x01, 0x28, 0, 3, 0, 0, 0, 1]);
        tiff.extend_from_slice(&unit.to_be_bytes());
        tiff.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        tiff.extend_from_slice(&density.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff
    }

    fn jfif(unit: PixelDensityUnit, density: u16) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new(&mut bytes);
        encoder.set_pixel_density(PixelDensity {
            density: (density, density),
            unit,
        });
        encoder
            .encode_image(&DynamicImage::ImageRgb8(RgbImage::new(8, 8)))
            .unwrap();
        bytes
    }

    fn png(image: DynamicImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        image
            .write_with_encoder(PngEncoder::new(&mut bytes))
            .unwrap();
        bytes
    }

    /// `png` with a `pHYs` chunk of `per_metre` pixels per metre after its
    /// header chunk.
    fn with_phys(png: &[u8], per_metre: u32) -> Vec<u8> {
        let mut data = per_metre.to_be_bytes().repeat(2);
        data.push(1);
        let mut crc = flate2::Crc::new();
        crc.update(b"pHYs");
        crc.update(&data);
        let mut out = png[..33].to_vec();
        out.extend_from_slice(&9u32.to_be_bytes());
        out.extend_from_slice(b"pHYs");
        out.extend_from_slice(&data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
        out.extend_from_slice(&png[33..]);
        out
    }

    fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn resolution_comes_from_jfif_png_or_exif() {
        let dir = tempfile::tempdir().unwrap();
        let gray = DynamicImage::ImageLuma8(GrayImage::new(8, 8));
        for (name, bytes, dpi) in [
            (
                "inches.jpg",
                jfif(PixelDensityUnit::Inches, 300),
                Some(300.0),
            ),
            (
                "cm.jpg",
                jfif(PixelDensityUnit::Centimeters, 100),
                Some(254.0),
            ),
            (
                "ratio.jpg",
                jfif(PixelDensityUnit::PixelAspectRatio, 1),
                None,
            ),
            (
                "exif.jpg",
                with_exif(&jpeg_bytes(8, 8), &resolution_exif(118, 3)),
                Some(299.72),
            ),
            (
                "retina.png",
                with_phys(&png(gray.clone()), 5669),
                Some(143.99),
            ),
            ("plain.png", png(gray), None),
            // A placeholder density means nothing.
            ("zero.jpg", jfif(PixelDensityUnit::Inches, 0), None),
        ] {
            let found = source(&file(dir.path(), name, &bytes)).unwrap().dpi;
            match (found, dpi) {
                (Some(found), Some(dpi)) => assert_near(found, dpi),
                _ => assert_eq!(found, dpi, "{name}"),
            }
        }
    }

    /// One page of a parsed PDF: its size, the matrix its image is drawn
    /// with, and the image.
    struct Drawn<'a> {
        size: (f32, f32),
        matrix: Vec<f32>,
        image: &'a Stream,
    }

    fn drawn(doc: &Document) -> Vec<Drawn<'_>> {
        doc.get_pages()
            .into_values()
            .map(|id| {
                let page = doc.get_dictionary(id).unwrap();
                let media: Vec<f32> = page
                    .get(b"MediaBox")
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_float().unwrap())
                    .collect();
                let content = lopdf::content::Content::decode(&doc.get_page_content(id)).unwrap();
                let operation = |operator: &str| {
                    content
                        .operations
                        .iter()
                        .find(|operation| operation.operator == operator)
                        .unwrap()
                };
                let matrix = operation("cm")
                    .operands
                    .iter()
                    .map(|value| value.as_float().unwrap())
                    .collect();
                let name = operation("Do").operands[0].as_name().unwrap();
                let resources = page
                    .get_deref(b"Resources", doc)
                    .unwrap()
                    .as_dict()
                    .unwrap();
                let xobjects = resources
                    .get_deref(b"XObject", doc)
                    .unwrap()
                    .as_dict()
                    .unwrap();
                let image = xobjects.get_deref(name, doc).unwrap().as_stream().unwrap();
                Drawn {
                    size: (media[2], media[3]),
                    matrix,
                    image,
                }
            })
            .collect()
    }

    fn entry<'a>(stream: &'a Stream, key: &[u8]) -> &'a Object {
        stream.dict.get(key).unwrap()
    }

    #[test]
    fn every_image_gets_its_own_page_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [
            file(dir.path(), "wide.jpg", &jpeg_bytes(64, 48)),
            file(
                dir.path(),
                "tall.png",
                &png(DynamicImage::ImageRgb8(RgbImage::new(30, 50))),
            ),
            file(
                dir.path(),
                "gray.png",
                &png(DynamicImage::ImageLuma8(GrayImage::new(20, 20))),
            ),
        ];
        let options = options(PageSize::A5, Orientation::Auto, Margin::Medium);
        let pdf = make(&paths, &options, "Pages").unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let doc = Document::load_mem(&pdf).unwrap();
        let pages = drawn(&doc);
        let (short, long) = (419.53, 595.28);
        let expected = [
            ((long, short), 64),
            ((short, long), 30),
            ((short, long), 20),
        ];
        assert_eq!(pages.len(), 3);
        for (page, ((width, height), image_width)) in pages.iter().zip(expected) {
            assert_near(f64::from(page.size.0), width);
            assert_near(f64::from(page.size.1), height);
            assert_eq!(entry(page.image, b"Width").as_i64().unwrap(), image_width);
        }
    }

    #[test]
    fn no_images_make_no_pdf() {
        let options = options(PageSize::A4, Orientation::Auto, Margin::None);
        assert!(matches!(
            make(&[], &options, "Empty"),
            Err(Error::InvalidEdit(_))
        ));
    }

    #[test]
    fn a_jpeg_goes_in_as_its_own_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = jpeg_bytes(64, 48);
        let path = file(dir.path(), "photo.jpg", &bytes);
        let options = options(PageSize::A4, Orientation::Auto, Margin::Small);
        let pdf = make(&[path], &options, "Photo").unwrap();
        // One run of the file's bytes, unchanged.
        assert!(pdf.windows(bytes.len()).any(|window| window == bytes));
        let doc = Document::load_mem(&pdf).unwrap();
        let [page] = &drawn(&doc)[..] else {
            panic!("one page");
        };
        assert_eq!(page.image.content, bytes);
        assert_eq!(
            entry(page.image, b"Filter").as_name().unwrap(),
            b"DCTDecode"
        );
        assert_eq!(
            entry(page.image, b"ColorSpace").as_name().unwrap(),
            b"DeviceRGB"
        );
        assert_eq!(entry(page.image, b"Height").as_i64().unwrap(), 48);
        // Drawn unturned, at its planned place.
        let planned = plan(sized(64, 48), &options);
        let bottom = planned.height - planned.image.y - planned.image.height;
        let expected = [
            planned.image.width,
            0.0,
            0.0,
            planned.image.height,
            planned.image.x,
            bottom,
        ];
        for (actual, expected) in page.matrix.iter().zip(expected) {
            assert_near(f64::from(*actual), expected);
        }
    }

    #[test]
    fn a_sideways_jpeg_is_turned_by_its_page() {
        let dir = tempfile::tempdir().unwrap();
        // Stored 40 × 60, shown 60 × 40: orientation 6 turns it clockwise.
        let bytes = with_exif_orientation(&jpeg_bytes(40, 60), 6);
        let path = file(dir.path(), "sideways.jpg", &bytes);
        let options = options(PageSize::A4, Orientation::Auto, Margin::None);
        let pdf = make(&[path], &options, "Sideways").unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        let [page] = &drawn(&doc)[..] else {
            panic!("one page");
        };
        assert!(page.size.0 > page.size.1, "a landscape page");
        assert_eq!(page.image.content, bytes);
        assert_eq!(entry(page.image, b"Width").as_i64().unwrap(), 40);
        let planned = plan(sized(60, 40), &options);
        let (left, right) = (planned.image.x, planned.image.x + planned.image.width);
        let top = planned.height - planned.image.y;
        let bottom = top - planned.image.height;
        let m = &page.matrix;
        let at = |u: f32, v: f32| (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5]);
        // The stored image's top left (0, 1 in image space) shows at the
        // top right, its top right at the bottom right, and its bottom left
        // at the top left.
        for ((u, v), (x, y)) in [
            ((0.0, 1.0), (right, top)),
            ((1.0, 1.0), (right, bottom)),
            ((0.0, 0.0), (left, top)),
        ] {
            let (actual_x, actual_y) = at(u, v);
            assert_near(f64::from(actual_x), x);
            assert_near(f64::from(actual_y), y);
        }
    }

    #[test]
    fn every_orientation_shows_each_corner_where_decoding_puts_it() {
        // A 3 × 2 image whose corners differ, and where each corner of the
        // unit square holds it in image space.
        let corners = [
            ((0, 0), (0.0, 1.0)),
            ((2, 0), (1.0, 1.0)),
            ((0, 1), (0.0, 0.0)),
            ((2, 1), (1.0, 0.0)),
        ];
        let mut stored = RgbImage::new(3, 2);
        for (index, ((x, y), _)) in corners.iter().enumerate() {
            stored.put_pixel(*x, *y, Rgb([index as u8 + 1, 0, 0]));
        }
        let area = Area {
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 200.0,
        };
        for exif in 1..=8 {
            let orientation = ImageOrientation::from_exif(exif).unwrap();
            let mut upright = DynamicImage::ImageRgb8(stored.clone());
            upright.apply_orientation(orientation);
            let upright = upright.into_rgb8();
            let (last_x, last_y) = (upright.width() - 1, upright.height() - 1);
            let m = placement(area, orientation);
            for (index, (_, (u, v))) in corners.iter().enumerate() {
                let (x, y) = upright
                    .enumerate_pixels()
                    .find(|(_, _, pixel)| pixel.0[0] == index as u8 + 1)
                    .map(|(x, y, _)| (x, y))
                    .unwrap();
                let expected_x = if x == last_x {
                    area.x + area.width
                } else {
                    area.x
                };
                // Upright row 0 is the top of the area, the higher y in PDF.
                let expected_y = if y == last_y {
                    area.y
                } else {
                    area.y + area.height
                };
                let actual = (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5]);
                assert_eq!(
                    (f64::from(actual.0), f64::from(actual.1)),
                    (expected_x, expected_y),
                    "orientation {exif}, corner {index}"
                );
            }
        }
    }

    #[test]
    fn other_images_go_in_losslessly_with_transparency_as_a_soft_mask() {
        let dir = tempfile::tempdir().unwrap();
        let clear = RgbaImage::from_fn(7, 5, |x, y| {
            Rgba([
                x as u8 * 30,
                y as u8 * 50,
                200 - x as u8,
                if x == 0 { 0 } else { 255 - y as u8 },
            ])
        });
        let opaque = RgbaImage::from_fn(4, 3, |x, y| Rgba([x as u8, y as u8, 9, 255]));
        let gray = GrayImage::from_fn(6, 2, |x, y| Luma([(x * 40 + y) as u8]));
        let paths = [
            file(
                dir.path(),
                "clear.png",
                &png(DynamicImage::ImageRgba8(clear.clone())),
            ),
            file(
                dir.path(),
                "opaque.png",
                &png(DynamicImage::ImageRgba8(opaque.clone())),
            ),
            file(
                dir.path(),
                "gray.png",
                &png(DynamicImage::ImageLuma8(gray.clone())),
            ),
        ];
        let options = options(PageSize::Letter, Orientation::Auto, Margin::Large);
        let pdf = make(&paths, &options, "Lossless").unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        let pages = drawn(&doc);

        let image = pages[0].image;
        assert_eq!(entry(image, b"Filter").as_name().unwrap(), b"FlateDecode");
        assert_eq!(entry(image, b"ColorSpace").as_name().unwrap(), b"DeviceRGB");
        let rgb: Vec<u8> = clear
            .pixels()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        assert_eq!(image.decompressed_content().unwrap(), rgb);
        let mask = image
            .dict
            .get_deref(b"SMask", &doc)
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(entry(mask, b"ColorSpace").as_name().unwrap(), b"DeviceGray");
        let alpha: Vec<u8> = clear.pixels().map(|pixel| pixel[3]).collect();
        assert_eq!(mask.decompressed_content().unwrap(), alpha);

        let image = pages[1].image;
        assert!(
            image.dict.get(b"SMask").is_err(),
            "an opaque image has no mask"
        );
        let rgb: Vec<u8> = opaque
            .pixels()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        assert_eq!(image.decompressed_content().unwrap(), rgb);

        let image = pages[2].image;
        assert_eq!(
            entry(image, b"ColorSpace").as_name().unwrap(),
            b"DeviceGray"
        );
        assert_eq!(image.decompressed_content().unwrap(), gray.into_raw());
    }

    #[test]
    fn an_rgb_profile_goes_in_with_the_pixels_it_describes() {
        let dir = tempfile::tempdir().unwrap();
        let profile = rgb_profile("Wide Gamut");
        let png_path = dir.path().join("tagged.png");
        let pixels = RgbImage::from_pixel(4, 4, Rgb([10, 200, 30]));
        write_tagged_png(
            &png_path,
            DynamicImage::ImageRgb8(pixels.clone()),
            profile.clone(),
        );
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_icc_profile(profile.clone()).unwrap();
        encoder
            .write_image(pixels.as_raw(), 4, 4, image::ExtendedColorType::Rgb8)
            .unwrap();
        let jpeg_path = file(dir.path(), "tagged.jpg", &jpeg);

        let options = options(PageSize::A4, Orientation::Portrait, Margin::None);
        let pdf = make(&[png_path, jpeg_path], &options, "Profiles").unwrap();
        let doc = Document::load_mem(&pdf).unwrap();
        let pages = drawn(&doc);
        let mut icc_refs = Vec::new();
        for page in pages {
            let space = entry(page.image, b"ColorSpace").as_array().unwrap();
            assert_eq!(space[0].as_name().unwrap(), b"ICCBased");
            icc_refs.push(space[1].as_reference().unwrap());
            let (_, stream) = doc.dereference(&space[1]).unwrap();
            let stream = stream.as_stream().unwrap();
            assert_eq!(entry(stream, b"N").as_i64().unwrap(), 3);
            assert_eq!(stream.decompressed_content().unwrap(), profile);
        }
        // Identical ICC profiles share a single deduplicated PDF stream object.
        assert_eq!(icc_refs[0], icc_refs[1]);
    }

    #[test]
    fn only_jpegs_a_reader_decodes_alike_go_in_as_they_are() {
        let color = jpeg_bytes(16, 8);
        assert_eq!(dct_components(&color), Some(3));
        let mut gray = Vec::new();
        DynamicImage::ImageLuma8(GrayImage::new(8, 8))
            .write_with_encoder(JpegEncoder::new(&mut gray))
            .unwrap();
        assert_eq!(dct_components(&gray), Some(1));
        assert_eq!(dct_components(&with_exif_orientation(&color, 6)), Some(3));

        let frame = color
            .windows(2)
            .position(|pair| pair == [0xFF, 0xC0])
            .unwrap();
        let changed = |at: usize, values: &[u8]| {
            let mut bytes = color.clone();
            bytes[frame + at..frame + at + values.len()].copy_from_slice(values);
            bytes
        };
        // Progressive coding is fine.
        assert_eq!(dct_components(&changed(1, &[0xC2])), Some(3));
        // RGB without an Adobe marker would read as YCbCr.
        let mut rgb = changed(10, b"R");
        rgb[frame + 13] = b'G';
        rgb[frame + 16] = b'B';
        assert_eq!(dct_components(&rgb), None);
        // 12-bit samples, arithmetic coding, and damaged files are decoded.
        assert_eq!(dct_components(&changed(4, &[12])), None);
        assert_eq!(dct_components(&changed(1, &[0xC9])), None);
        assert_eq!(dct_components(&color[..frame]), None);
        assert_eq!(dct_components(b"not a jpeg"), None);
    }
}
