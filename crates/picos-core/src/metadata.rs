//! What the info panel shows about an image beyond its pixels: pixel
//! layout, color profile, frame count, and a summary of its EXIF data.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use exif::{DateTime, Exif, In, Tag, Value};
use image::codecs::jpeg::JpegDecoder;
use image::{ExtendedColorType, ImageDecoder};
use serde::Serialize;

use crate::format::RawFormat;
use crate::{Error, ImageFormat, Result, animation, avif, heif, icc, jxl, raw};

/// Everything picos reports about an image file besides its pixels.
/// Serializes to `ImageMetadata` in `app/src/lib/ipc/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    /// File modification time, milliseconds since the Unix epoch.
    pub modified_ms: Option<i64>,
    /// Channels as stored in the file.
    pub color_type: ColorType,
    /// Bits per channel as stored in the file.
    pub bit_depth: u8,
    /// Description of the embedded ICC profile, e.g. "Display P3".
    pub color_profile: Option<String>,
    /// Frames of an animated GIF or WebP; 1 for still images.
    pub frames: u32,
    /// `None` when the file has no EXIF data, or none of the fields the
    /// summary holds.
    pub exif: Option<ExifSummary>,
}

/// The channels of an image as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorType {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
    Cmyk,
}

/// The EXIF fields the info panel shows. Each is `None` when the file does
/// not record it (or records a value that cannot be right).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExifSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub make: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
    /// `DateTimeOriginal` as `YYYY-MM-DDTHH:MM:SS`, followed by `±HH:MM`
    /// when `OffsetTimeOriginal` records the offset from UTC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_taken: Option<String>,
    /// Seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure_time: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub f_number: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iso: Option<u32>,
    /// Millimeters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focal_length: Option<f64>,
    /// Millimeters, 35 mm equivalent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focal_length35: Option<u32>,
    /// Exposure value steps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure_bias: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_fired: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gps: Option<GpsPosition>,
}

/// Where the image was taken, in decimal degrees (south and west negative).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpsPosition {
    pub latitude: f64,
    pub longitude: f64,
    /// Meters above sea level (negative below).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub altitude: Option<f64>,
}

/// Reads the metadata of the image file at `path`. Pixels are not decoded;
/// GIF and WebP files are walked once to count their frames. A RAW file's
/// layout and profile are its preview's; its EXIF is its own.
pub fn read_metadata(path: &Path) -> Result<Metadata> {
    let file = File::open(path)?;
    let modified_ms = file.metadata()?.modified().ok().map(unix_ms);
    let mut reader = BufReader::new(file);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    if let ImageFormat::Video(video_fmt) = format {
        let probed = crate::video::probe_video(path, video_fmt)?;
        return Ok(Metadata {
            modified_ms,
            color_type: ColorType::Rgb,
            bit_depth: 8,
            color_profile: None,
            frames: probed.info.frame_count.max(1),
            exif: None,
        });
    }

    let frames = match format {
        ImageFormat::Gif => animation::gif_frame_count(&mut reader, u32::MAX)?.max(1),
        ImageFormat::Webp => animation::webp_frame_count(&mut reader)?,
        _ => 1,
    };
    reader.rewind()?;
    let exif = exif_of(format, &mut reader)?.as_ref().and_then(summarize);
    reader.rewind()?;
    let (color_type, bit_depth, color_profile) = match format {
        ImageFormat::Avif => avif_layout(&avif::read_all(reader)?)?,
        ImageFormat::Jxl => jxl_layout(jxl::read_header(reader)?),
        ImageFormat::Heif => heif_layout(&heif::read_head(&mut reader)?)?,
        ImageFormat::Raw(raw) => preview_layout(reader, raw)?,
        _ => decoder_layout(format, reader)?,
    };

    Ok(Metadata {
        modified_ms,
        color_type,
        bit_depth,
        color_profile,
        frames,
        exif,
    })
}

/// Color type, bits per channel, and profile description of the image
/// file `reader` starts with, from the image crate's decoder.
fn decoder_layout(
    format: ImageFormat,
    mut reader: BufReader<File>,
) -> Result<(ColorType, u8, Option<String>)> {
    // The image crate reports CMYK JPEGs as the RGB it converts them to,
    // so JPEGs are described by their frame header.
    let jpeg_layout = if format == ImageFormat::Jpeg {
        let layout = jpeg_layout(&mut reader)?;
        reader.rewind()?;
        layout
    } else {
        None
    };
    let (decoder, profile) = crate::render::open_decoder(reader, format)?;
    let (color_type, bit_depth) = jpeg_layout.unwrap_or_else(|| {
        let stored = match decoder.original_color_type() {
            ExtendedColorType::Unknown(_) => decoder.color_type().into(),
            stored => stored,
        };
        layout(stored)
    });
    // A damaged profile costs only its name, not the rest of the metadata.
    let color_profile = profile.and_then(|profile| icc::profile_description(&profile));
    Ok((color_type, bit_depth, color_profile))
}

/// Color type, bits per channel, and profile description of the AVIF
/// file `data`.
fn avif_layout(data: &[u8]) -> Result<(ColorType, u8, Option<String>)> {
    let header = avif::read_header(data)?;
    let color_type = match (header.monochrome, header.alpha) {
        (true, false) => ColorType::Gray,
        (true, true) => ColorType::GrayAlpha,
        (false, false) => ColorType::Rgb,
        (false, true) => ColorType::Rgba,
    };
    let color_profile = avif::icc_profile(data).and_then(icc::profile_description);
    Ok((color_type, header.bit_depth, color_profile))
}

/// Color type, bits per channel, and profile description of the HEIF file
/// whose container `head` holds ([`heif::read_head`]).
fn heif_layout(head: &[u8]) -> Result<(ColorType, u8, Option<String>)> {
    let header = heif::read_header(head)?;
    let color_type = match (header.monochrome, header.alpha) {
        (true, false) => ColorType::Gray,
        (true, true) => ColorType::GrayAlpha,
        (false, false) => ColorType::Rgb,
        (false, true) => ColorType::Rgba,
    };
    let color_profile = heif::icc_profile(head).and_then(icc::profile_description);
    Ok((color_type, header.bit_depth, color_profile))
}

/// Color type, bits per channel, and color space description of the JPEG
/// XL file `header` describes.
fn jxl_layout(header: jxl::Header) -> (ColorType, u8, Option<String>) {
    let color_type = match (header.cmyk, header.gray, header.alpha) {
        (true, ..) => ColorType::Cmyk,
        (false, true, false) => ColorType::Gray,
        (false, true, true) => ColorType::GrayAlpha,
        (false, false, false) => ColorType::Rgb,
        (false, false, true) => ColorType::Rgba,
    };
    (color_type, header.bit_depth, header.color_profile)
}

/// Color type, bits per channel, and profile description of the preview
/// picos shows for the RAW file `reader` holds.
fn preview_layout(
    mut reader: BufReader<File>,
    format: RawFormat,
) -> Result<(ColorType, u8, Option<String>)> {
    let preview = raw::find_preview(&mut reader, format)?;
    let jpeg = raw::read_preview(&mut reader, &preview)?;
    let (color_type, bit_depth) =
        jpeg_layout(&mut Cursor::new(&jpeg))?.unwrap_or((ColorType::Rgb, 8));
    let color_profile = JpegDecoder::new(Cursor::new(&jpeg))?
        .icc_profile()
        .ok()
        .flatten()
        .and_then(|profile| icc::profile_description(&profile));
    Ok((color_type, bit_depth, color_profile))
}

fn unix_ms(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |ms| -ms),
    }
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

/// The EXIF data of the file of `format` that `reader` starts with: from
/// the container through `kamadak-exif`, from a JPEG XL file's `Exif` box,
/// or as [`raw::exif`] gathers it from a RAW file. Only I/O errors are
/// errors.
fn exif_of(format: ImageFormat, reader: &mut BufReader<File>) -> Result<Option<Exif>> {
    let tiff = match format {
        ImageFormat::Jxl => match jxl::read_embedded(&mut *reader) {
            Ok(embedded) => embedded.exif,
            Err(error @ Error::Io(_)) => return Err(error),
            Err(_) => None,
        },
        ImageFormat::Raw(raw) => raw::exif(reader, raw)?,
        ImageFormat::Tiff => raw::extract_tiff_exif(reader)?,
        ImageFormat::Webp => {
            if let Some(exif) = read_exif(reader)? {
                return Ok(Some(exif));
            }
            // Some encoders prefix WebP EXIF chunks with JPEG's `Exif\0\0`,
            // which `kamadak-exif`'s container reader rejects; retry raw TIFF.
            reader.seek(SeekFrom::Start(0))?;
            read_webp_exif_chunk(reader)?
        }
        format if carries_exif(format) => return read_exif(reader),
        _ => None,
    };
    Ok(tiff.and_then(
        |tiff| match exif::Reader::new().continue_on_error(true).read_raw(tiff) {
            Ok(exif) => Some(exif),
            Err(exif::Error::PartialResult(partial)) => Some(partial.into_inner().0),
            Err(_) => None,
        },
    ))
}

/// Streaming RIFF scan for a WebP `EXIF` chunk, stripping an optional
/// `Exif\0\0` prefix if present. Bounds reads to 16 MiB.
fn read_webp_exif_chunk<R: Read + Seek>(reader: &mut R) -> Result<Option<Vec<u8>>> {
    const MAX_EXIF_BYTES: u64 = 16 * 1024 * 1024;
    let file_len = reader.seek(SeekFrom::End(0))?;
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0u8; 12];
    if reader.read_exact(&mut header).is_err()
        || &header[0..4] != b"RIFF"
        || &header[8..12] != b"WEBP"
    {
        return Ok(None);
    }
    let mut pos = 12u64;
    while pos + 8 <= file_len {
        let mut chunk_head = [0u8; 8];
        if reader.read_exact(&mut chunk_head).is_err() {
            break;
        }
        let size = u64::from(u32::from_le_bytes([
            chunk_head[4],
            chunk_head[5],
            chunk_head[6],
            chunk_head[7],
        ]));
        let padded = size.saturating_add(size & 1);
        let data_start = pos + 8;
        let Some(next) = data_start.checked_add(padded) else {
            break;
        };
        if &chunk_head[0..4] == b"EXIF" {
            if size == 0 || size > MAX_EXIF_BYTES || data_start.checked_add(size) > Some(file_len) {
                return Ok(None);
            }
            let mut raw = vec![0u8; size as usize];
            reader.read_exact(&mut raw)?;
            if let Some(stripped) = raw.strip_prefix(b"Exif\0\0") {
                return Ok(Some(stripped.to_vec()));
            }
            return Ok(Some(raw));
        }
        if next > file_len {
            break;
        }
        reader.seek(SeekFrom::Start(next))?;
        pos = next;
    }
    Ok(None)
}

/// The EXIF data of the file `reader` starts with. Fields that parse
/// before damaged ones are kept; a file without EXIF, or with EXIF too
/// damaged to read, has none. Only I/O errors are errors.
pub(crate) fn read_exif<R: BufRead + Seek>(reader: &mut R) -> Result<Option<Exif>> {
    match exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(reader)
    {
        Ok(exif) => Ok(Some(exif)),
        Err(exif::Error::PartialResult(partial)) => Ok(Some(partial.into_inner().0)),
        Err(exif::Error::Io(error)) => Err(error.into()),
        Err(_) => Ok(None),
    }
}

/// The color type and bits per channel of `stored`.
fn layout(stored: ExtendedColorType) -> (ColorType, u8) {
    use ExtendedColorType as E;
    let color_type = match stored {
        E::L1 | E::L2 | E::L4 | E::L8 | E::L16 => ColorType::Gray,
        E::A8 | E::La1 | E::La2 | E::La4 | E::La8 | E::La16 => ColorType::GrayAlpha,
        E::Rgba1 | E::Rgba2 | E::Rgba4 | E::Rgba8 | E::Rgba16 | E::Rgba32F | E::Bgra8 => {
            ColorType::Rgba
        }
        E::Cmyk8 | E::Cmyk16 => ColorType::Cmyk,
        _ => ColorType::Rgb,
    };
    let bits = stored.bits_per_pixel() / u16::from(stored.channel_count().max(1));
    (color_type, u8::try_from(bits).unwrap_or(u8::MAX))
}

/// The color type and sample precision from the frame header of the JPEG
/// that `reader` starts with. `None` when the header is missing before the
/// image data or has an unusual component count.
fn jpeg_layout<R: BufRead + Seek>(reader: &mut R) -> io::Result<Option<(ColorType, u8)>> {
    let mut start = [0; 2];
    reader.read_exact(&mut start)?;
    if start != [0xFF, 0xD8] {
        return Ok(None);
    }
    loop {
        if read_byte(reader)? != 0xFF {
            return Ok(None);
        }
        // Markers may be padded with any number of 0xFF bytes.
        let mut marker = 0xFF;
        while marker == 0xFF {
            marker = read_byte(reader)?;
        }
        match marker {
            // Restart markers and TEM stand alone.
            0x01 | 0xD0..=0xD7 => continue,
            // Image data or the end of the image before any frame header.
            0xD9 | 0xDA => return Ok(None),
            _ => {}
        }
        let mut length = [0; 2];
        reader.read_exact(&mut length)?;
        let length = u16::from_be_bytes(length);
        // SOF0–SOF15, except DHT (C4), JPG (C8), and DAC (CC).
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            // Precision, height, width, component count.
            let mut frame = [0; 6];
            reader.read_exact(&mut frame)?;
            let color_type = match frame[5] {
                1 => ColorType::Gray,
                3 => ColorType::Rgb,
                4 => ColorType::Cmyk,
                _ => return Ok(None),
            };
            return Ok(Some((color_type, frame[0])));
        }
        reader.seek_relative(i64::from(length) - 2)?;
    }
}

fn read_byte<R: BufRead>(reader: &mut R) -> io::Result<u8> {
    let mut byte = [0];
    reader.read_exact(&mut byte)?;
    Ok(byte[0])
}

/// The fields of `exif` the info panel shows; `None` when it has none.
pub(crate) fn summarize(exif: &Exif) -> Option<ExifSummary> {
    let value_of = |tag| exif.get_field(tag, In::PRIMARY).map(|field| &field.value);
    let text_of = |tag| value_of(tag).and_then(text);
    let positive_of = |tag| value_of(tag).and_then(number).filter(|&value| value > 0.0);
    let count_of = |tag| {
        value_of(tag)
            .and_then(|value| value.get_uint(0))
            .filter(|&value| value > 0)
    };
    let summary = ExifSummary {
        make: text_of(Tag::Make),
        model: text_of(Tag::Model),
        lens: text_of(Tag::LensModel),
        date_taken: date_taken(exif),
        exposure_time: positive_of(Tag::ExposureTime),
        f_number: positive_of(Tag::FNumber),
        iso: count_of(Tag::PhotographicSensitivity),
        focal_length: positive_of(Tag::FocalLength),
        focal_length35: count_of(Tag::FocalLengthIn35mmFilm),
        exposure_bias: value_of(Tag::ExposureBiasValue).and_then(number),
        // Bit 0 of the Flash field: whether the flash fired.
        flash_fired: value_of(Tag::Flash)
            .and_then(|value| value.get_uint(0))
            .map(|flash| flash & 1 != 0),
        software: text_of(Tag::Software),
        artist: text_of(Tag::Artist),
        copyright: text_of(Tag::Copyright),
        gps: gps(exif),
    };
    (summary != ExifSummary::default()).then_some(summary)
}

/// The first string of an ASCII field without padding; `None` when blank.
fn text(value: &Value) -> Option<String> {
    let text = String::from_utf8_lossy(ascii(value)?);
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!text.is_empty()).then(|| text.to_owned())
}

fn ascii(value: &Value) -> Option<&[u8]> {
    match value {
        Value::Ascii(strings) => strings.first().map(Vec::as_slice),
        _ => None,
    }
}

/// The first number of a field, whatever integer or rational type the file
/// stored it as; `None` when it is not finite (a zero denominator).
fn number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::Rational(values) => values.first()?.to_f64(),
        Value::SRational(values) => values.first()?.to_f64(),
        _ => f64::from(value.get_uint(0)?),
    };
    number.is_finite().then_some(number)
}

/// `DateTimeOriginal`, with the offset from `OffsetTimeOriginal` when the
/// file records one.
fn date_taken(exif: &Exif) -> Option<String> {
    let field = |tag| {
        exif.get_field(tag, In::PRIMARY)
            .and_then(|field| ascii(&field.value))
    };
    let mut date = DateTime::from_ascii(field(Tag::DateTimeOriginal)?).ok()?;
    if let Some(offset) = field(Tag::OffsetTimeOriginal) {
        // A malformed offset leaves the time without one.
        let _ = date.parse_offset(offset);
    }
    format_date(&date)
}

/// The day the image file at `path` was taken, `YYYY-MM-DD` from its EXIF
/// `DateTimeOriginal`; `None` when it records none (batch names, §6.10).
/// Only I/O errors are errors.
pub(crate) fn day_taken(path: &Path) -> Result<Option<String>> {
    let mut reader = BufReader::new(File::open(path)?);
    let format =
        ImageFormat::detect_named(reader.fill_buf()?, path).ok_or(Error::UnsupportedFormat)?;
    let taken = exif_of(format, &mut reader)?.as_ref().and_then(date_taken);
    Ok(taken.and_then(|taken| taken.split_once('T').map(|(day, _)| day.to_owned())))
}

/// `date` as `YYYY-MM-DDTHH:MM:SS[±HH:MM]`; `None` for placeholder values
/// such as `0000:00:00 00:00:00`.
fn format_date(date: &DateTime) -> Option<String> {
    let valid = date.year > 0
        && (1..=12).contains(&date.month)
        && (1..=31).contains(&date.day)
        && date.hour < 24
        && date.minute < 60
        && date.second <= 60;
    if !valid {
        return None;
    }
    let mut text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        date.year, date.month, date.day, date.hour, date.minute, date.second
    );
    if let Some(offset) = date.offset {
        let sign = if offset < 0 { '-' } else { '+' };
        let minutes = offset.unsigned_abs();
        write!(text, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
            .expect("writing to a String cannot fail");
    }
    Some(text)
}

fn gps(exif: &Exif) -> Option<GpsPosition> {
    let value_of = |tag| exif.get_field(tag, In::PRIMARY).map(|field| &field.value);
    let latitude = coordinate(
        value_of(Tag::GPSLatitude)?,
        value_of(Tag::GPSLatitudeRef),
        b'S',
    )?;
    let longitude = coordinate(
        value_of(Tag::GPSLongitude)?,
        value_of(Tag::GPSLongitudeRef),
        b'W',
    )?;
    if latitude.abs() > 90.0 || longitude.abs() > 180.0 {
        return None;
    }
    let altitude = value_of(Tag::GPSAltitude).and_then(number).map(|meters| {
        // Reference 1 means below sea level.
        let below = value_of(Tag::GPSAltitudeRef).and_then(|value| value.get_uint(0)) == Some(1);
        if below { -meters } else { meters }
    });
    Some(GpsPosition {
        latitude,
        longitude,
        altitude,
    })
}

/// Degrees, minutes, and seconds as signed decimal degrees: negative when
/// the reference is `negative` (`S` or `W`).
fn coordinate(value: &Value, reference: Option<&Value>, negative: u8) -> Option<f64> {
    let Value::Rational(parts) = value else {
        return None;
    };
    let [degrees, minutes, seconds] = parts.as_slice() else {
        return None;
    };
    let degrees = degrees.to_f64() + minutes.to_f64() / 60.0 + seconds.to_f64() / 3600.0;
    if !degrees.is_finite() {
        return None;
    }
    let negative = reference
        .and_then(ascii)
        .is_some_and(|text| text.first() == Some(&negative));
    Some(if negative { -degrees } else { degrees })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use exif::experimental::Writer;
    use exif::{Field, Rational, SRational};
    use image::codecs::png::PngEncoder;
    use image::{ImageEncoder, Luma, Rgba, RgbaImage};

    use super::*;
    use crate::animation::tests::{animated_webp_bytes, gif_bytes, still_webp_bytes};
    use crate::icc::tests::{profile, text_description};
    use crate::probe::tests::{jpeg_bytes, with_exif};

    fn ascii(tag: Tag, text: &str) -> Field {
        field(tag, Value::Ascii(vec![text.as_bytes().to_vec()]))
    }

    fn rational(tag: Tag, parts: &[(u32, u32)]) -> Field {
        field(
            tag,
            Value::Rational(parts.iter().map(|&part| Rational::from(part)).collect()),
        )
    }

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    /// TIFF-structured EXIF data holding `fields`.
    fn tiff(fields: &[Field]) -> Vec<u8> {
        let mut writer = Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut out = Cursor::new(Vec::new());
        writer.write(&mut out, false).unwrap();
        out.into_inner()
    }

    fn metadata_of(name: &str, bytes: &[u8]) -> Result<Metadata> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        read_metadata(&path)
    }

    fn camera_fields() -> Vec<Field> {
        vec![
            ascii(Tag::Make, "Canon"),
            ascii(Tag::Model, "Canon EOS R5  "),
            ascii(Tag::LensModel, "RF24-70mm F2.8 L IS USM"),
            ascii(Tag::DateTimeOriginal, "2024:05:01 14:03:22"),
            ascii(Tag::OffsetTimeOriginal, "-03:30"),
            rational(Tag::ExposureTime, &[(1, 250)]),
            rational(Tag::FNumber, &[(28, 10)]),
            field(Tag::PhotographicSensitivity, Value::Short(vec![400])),
            rational(Tag::FocalLength, &[(50, 1)]),
            field(Tag::FocalLengthIn35mmFilm, Value::Short(vec![50])),
            field(
                Tag::ExposureBiasValue,
                Value::SRational(vec![SRational::from((-2, 3))]),
            ),
            field(Tag::Flash, Value::Short(vec![0x19])),
            ascii(Tag::Software, "picos tests"),
            ascii(Tag::Copyright, "   "),
            ascii(Tag::GPSLatitudeRef, "S"),
            rational(Tag::GPSLatitude, &[(33, 1), (51, 1), (5400, 100)]),
            ascii(Tag::GPSLongitudeRef, "E"),
            rational(Tag::GPSLongitude, &[(151, 1), (12, 1), (36, 1)]),
            field(Tag::GPSAltitudeRef, Value::Byte(vec![1])),
            rational(Tag::GPSAltitude, &[(125, 10)]),
        ]
    }

    #[test]
    fn summarizes_camera_exif_in_the_ipc_shape() {
        let jpeg = with_exif(&jpeg_bytes(32, 16), &tiff(&camera_fields()));
        let metadata = metadata_of("photo.jpg", &jpeg).unwrap();

        assert!(
            metadata
                .modified_ms
                .is_some_and(|ms| ms > 1_600_000_000_000)
        );
        let mut json = serde_json::to_value(&metadata).unwrap();
        json["modifiedMs"] = serde_json::Value::Null;
        let gps = &json["exif"]["gps"];
        assert!((gps["latitude"].as_f64().unwrap() + 33.865).abs() < 1e-9);
        assert!((gps["longitude"].as_f64().unwrap() - 151.21).abs() < 1e-9);
        json["exif"]["gps"]["latitude"] = serde_json::Value::Null;
        json["exif"]["gps"]["longitude"] = serde_json::Value::Null;
        assert_eq!(
            json,
            serde_json::json!({
                "modifiedMs": null,
                "colorType": "rgb",
                "bitDepth": 8,
                "colorProfile": null,
                "frames": 1,
                "exif": {
                    "make": "Canon",
                    "model": "Canon EOS R5",
                    "lens": "RF24-70mm F2.8 L IS USM",
                    "dateTaken": "2024-05-01T14:03:22-03:30",
                    "exposureTime": 0.004,
                    "fNumber": 2.8,
                    "iso": 400,
                    "focalLength": 50.0,
                    "focalLength35": 50,
                    "exposureBias": -2.0 / 3.0,
                    "flashFired": true,
                    "software": "picos tests",
                    "gps": { "latitude": null, "longitude": null, "altitude": -12.5 },
                },
            })
        );
    }

    #[test]
    fn omits_placeholder_and_impossible_exif_values() {
        let fields = [
            ascii(Tag::DateTimeOriginal, "0000:00:00 00:00:00"),
            rational(Tag::FNumber, &[(0, 0)]),
            field(Tag::PhotographicSensitivity, Value::Short(vec![0])),
            rational(Tag::GPSLatitude, &[(91, 1), (0, 1), (0, 1)]),
            rational(Tag::GPSLongitude, &[(10, 1), (0, 1), (0, 1)]),
            ascii(Tag::Artist, "Ada"),
        ];
        let jpeg = with_exif(&jpeg_bytes(8, 8), &tiff(&fields));
        let exif = metadata_of("odd.jpg", &jpeg).unwrap().exif.unwrap();
        assert_eq!(
            exif,
            ExifSummary {
                artist: Some("Ada".into()),
                ..ExifSummary::default()
            }
        );

        // A date without a recorded offset has none.
        let fields = [ascii(Tag::DateTimeOriginal, "2001:02:03 04:05:06")];
        let jpeg = with_exif(&jpeg_bytes(8, 8), &tiff(&fields));
        let exif = metadata_of("date.jpg", &jpeg).unwrap().exif.unwrap();
        assert_eq!(exif.date_taken.as_deref(), Some("2001-02-03T04:05:06"));

        // EXIF holding only fields the summary skips counts as none.
        let fields = [field(Tag::Orientation, Value::Short(vec![6]))];
        let jpeg = with_exif(&jpeg_bytes(8, 8), &tiff(&fields));
        assert_eq!(metadata_of("turned.jpg", &jpeg).unwrap().exif, None);
        assert_eq!(
            metadata_of("plain.jpg", &jpeg_bytes(8, 8)).unwrap().exif,
            None
        );
    }

    #[test]
    fn reports_layout_and_profile_of_a_png() {
        let icc = profile(&[(b"desc", text_description("Display P3"))]);
        let image = image::ImageBuffer::<Luma<u16>, _>::from_pixel(4, 4, Luma([40_000]));
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        encoder.set_icc_profile(icc).unwrap();
        image::DynamicImage::ImageLuma16(image)
            .write_with_encoder(encoder)
            .unwrap();

        let metadata = metadata_of("gray16.png", &png).unwrap();
        assert_eq!(metadata.color_type, ColorType::Gray);
        assert_eq!(metadata.bit_depth, 16);
        assert_eq!(metadata.color_profile.as_deref(), Some("Display P3"));
        assert_eq!(metadata.exif, None);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rgba.png");
        RgbaImage::from_pixel(3, 3, Rgba([1, 2, 3, 4]))
            .save(&path)
            .unwrap();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Rgba, 8)
        );
        assert_eq!(metadata.color_profile, None);
    }

    #[test]
    fn counts_frames_of_animations() {
        assert_eq!(metadata_of("a.gif", &gif_bytes(3)).unwrap().frames, 3);
        assert_eq!(metadata_of("s.gif", &gif_bytes(1)).unwrap().frames, 1);
        assert_eq!(
            metadata_of("a.webp", &animated_webp_bytes(4))
                .unwrap()
                .frames,
            4
        );
        assert_eq!(
            metadata_of("s.webp", &still_webp_bytes()).unwrap().frames,
            1
        );
        assert_eq!(metadata_of("p.jpg", &jpeg_bytes(8, 8)).unwrap().frames, 1);
    }

    #[test]
    fn jpeg_layout_comes_from_the_frame_header() {
        let gray = image::DynamicImage::ImageLuma8(image::GrayImage::new(8, 8));
        let mut bytes = Cursor::new(Vec::new());
        gray.write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        let metadata = metadata_of("gray.jpg", bytes.get_ref()).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Gray, 8)
        );

        // SOI, a padded APP14 segment, then a four-component SOF2 header.
        let mut cmyk = vec![0xFF, 0xD8, 0xFF, 0xFF, 0xEE, 0x00, 0x04, b'A', b'd'];
        cmyk.extend_from_slice(&[0xFF, 0xC2, 0x00, 0x14, 8, 0x00, 0x10, 0x00, 0x10, 4]);
        assert_eq!(
            jpeg_layout(&mut Cursor::new(&cmyk)).unwrap(),
            Some((ColorType::Cmyk, 8))
        );

        // Image data before any frame header.
        let headless = [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
        assert_eq!(jpeg_layout(&mut Cursor::new(&headless)).unwrap(), None);
    }

    #[test]
    fn non_images_are_rejected() {
        let error = metadata_of("notes.jpg", b"just text").unwrap_err();
        assert!(matches!(error, Error::UnsupportedFormat), "{error:?}");
    }

    #[test]
    fn reports_the_layout_of_avif() {
        use crate::avif::tests::{ALPHA, QUADRANTS};

        let metadata = metadata_of("plain.avif", QUADRANTS).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Rgb, 12)
        );
        assert_eq!(metadata.frames, 1);
        assert_eq!(metadata.color_profile, None);
        assert_eq!(metadata.exif, None);

        let metadata = metadata_of("alpha.avif", ALPHA).unwrap();
        assert_eq!(metadata.color_type, ColorType::Rgba);
    }

    #[test]
    fn reports_jxl_layout_and_exif() {
        use crate::jxl::tests::{QUADRANTS_ROTATED, SWAPPED};

        let metadata = metadata_of("turned.jxl", QUADRANTS_ROTATED).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Rgb, 8)
        );
        assert_eq!(metadata.color_profile, None);
        assert_eq!(metadata.exif.unwrap().make.as_deref(), Some("picos"));
        let metadata = metadata_of("swapped.jxl", SWAPPED).unwrap();
        assert_eq!(
            metadata.color_profile.as_deref(),
            Some("picos red-blue swap")
        );
    }

    #[test]
    fn reports_the_raw_files_exif_and_its_previews_layout() {
        use crate::raw::tests::{cr3, orf};

        let metadata = metadata_of("P1010001.ORF", &orf()).unwrap();
        assert_eq!(
            (metadata.color_type, metadata.bit_depth),
            (ColorType::Rgb, 8)
        );
        let exif = metadata.exif.unwrap();
        assert_eq!(exif.make.as_deref(), Some("OLYMPUS IMAGING CORP."));
        assert_eq!(exif.exposure_time, Some(1.0 / 250.0));

        let exif = metadata_of("IMG_0001.CR3", &cr3()).unwrap().exif.unwrap();
        assert_eq!(exif.make.as_deref(), Some("Canon"));
        assert_eq!(exif.exposure_time, Some(1.0 / 125.0));
    }
}
