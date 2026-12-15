//! Camera RAW files, shown through the largest JPEG preview the camera
//! embeds; picos never decodes sensor data (DESIGN.md §6.1).
//!
//! TIFF-based formats (DNG, CR2, NEF, ARW, ORF, RW2, PEF, SRW) are walked
//! from IFD0 through the IFD chain, `SubIFDs`, and the EXIF IFD for
//! `JPEGInterchangeFormat`, JPEG strips (compression 6 or 7), and
//! Panasonic's `JpgFromRaw`; maker notes are not read, except Olympus's
//! camera settings, the only place an ORF keeps its preview. RAF keeps its
//! JPEG where its header says; CR3 keeps JPEGs in its `THMB` and `PRVW`
//! boxes and in the track that holds the full-size picture.
//!
//! These are untrusted files: every offset and length is checked against
//! the file's size, a directory is read at most once (so loops end), the
//! number of directories and entries read is capped, and a structure that
//! does not parse counts as absent.

use std::collections::{HashSet, VecDeque};
use std::io::{Cursor, Read, Seek, SeekFrom};

use image::ImageError;
use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;

use crate::format::RawFormat;
use crate::{Error, Result};

/// The JPEG preview picos shows for a RAW file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Preview {
    /// Where the JPEG starts in the file.
    pub offset: u64,
    /// Its length in bytes.
    pub length: u64,
    /// Its stored width, from its frame header.
    pub width: u32,
    /// Its stored height, from its frame header.
    pub height: u32,
    /// The RAW file's own orientation; the preview's when the RAW records
    /// none, as RAF does outside its JPEG.
    pub orientation: Orientation,
    /// The preview embeds an ICC profile.
    pub icc_profile: bool,
}

/// Directories read from one file at most: real files have fewer than 20.
const MAX_DIRECTORIES: usize = 64;

/// Entries read from one directory at most: real ones have fewer than 200.
const MAX_ENTRIES: u16 = 1024;

/// `SubIFDs` followed from one directory at most.
const MAX_SUBDIRECTORIES: usize = 16;

/// A JPEG's frame header is looked for in this much of it first, then in
/// [`LONG_JPEG_HEAD`]: the segments before it (EXIF, ICC profiles) are at
/// most 64 KiB each.
const JPEG_HEAD: usize = 128 * 1024;
const LONG_JPEG_HEAD: usize = 2 * 1024 * 1024;

/// A CR3's `moov` box, read whole, is a few tens of kilobytes.
const MAX_MOVIE_BOX: u64 = 16 * 1024 * 1024;

/// Top-level boxes of a CR3 looked at, at most.
const MAX_BOXES: usize = 64;

/// TIFF tags picos reads.
mod tag {
    pub const JPG_FROM_RAW: u16 = 0x002E;
    pub const COMPRESSION: u16 = 0x0103;
    pub const STRIP_OFFSETS: u16 = 0x0111;
    pub const ORIENTATION: u16 = 0x0112;
    pub const STRIP_BYTE_COUNTS: u16 = 0x0117;
    pub const SUB_IFDS: u16 = 0x014A;
    pub const JPEG_INTERCHANGE_FORMAT: u16 = 0x0201;
    pub const JPEG_INTERCHANGE_FORMAT_LENGTH: u16 = 0x0202;
    pub const EXIF_IFD: u16 = 0x8769;
    pub const GPS_IFD: u16 = 0x8825;
    pub const MAKER_NOTE: u16 = 0x927C;
    pub const DNG_VERSION: u16 = 0xC612;
    /// Olympus maker note: the camera settings directory.
    pub const OLYMPUS_CAMERA_SETTINGS: u16 = 0x2020;
    /// Olympus camera settings: the preview's offset and length.
    pub const OLYMPUS_PREVIEW_START: u16 = 0x0101;
    pub const OLYMPUS_PREVIEW_LENGTH: u16 = 0x0102;
}

/// Finds the largest JPEG preview in the RAW file `reader` holds, by the
/// pixel count its own frame header gives. Fails with [`Error::NoPreview`]
/// when the file has none picos can show: none at all, or only sensor
/// data stored as lossless JPEG.
pub(crate) fn find_preview<R: Read + Seek>(reader: &mut R, format: RawFormat) -> Result<Preview> {
    let mut source = Source::new(reader)?;
    let (spans, orientation) = match format {
        RawFormat::Raf => (raf_spans(&mut source)?, None),
        RawFormat::Cr3 => cr3_spans(&mut source)?,
        _ => {
            let walk = tiff_spans(&mut source)?;
            (walk.spans, walk.orientation)
        }
    };
    let mut best: Option<(Span, Frame)> = None;
    for span in spans {
        let Some(frame) = inspect(&mut source, span)? else {
            continue;
        };
        let pixels = |frame: &Frame| u64::from(frame.width) * u64::from(frame.height);
        if best
            .as_ref()
            .is_none_or(|(_, kept)| pixels(&frame) > pixels(kept))
        {
            best = Some((span, frame));
        }
    }
    let (span, frame) = best.ok_or(Error::NoPreview)?;
    Ok(Preview {
        offset: span.offset,
        length: span.length,
        width: frame.width,
        height: frame.height,
        orientation: orientation
            .or(frame.orientation)
            .unwrap_or(Orientation::NoTransforms),
        icc_profile: frame.icc_profile,
    })
}

/// Maximum embedded JPEG preview byte length read from a RAW file (128 MiB).
const MAX_PREVIEW_BYTES: u64 = 128 * 1024 * 1024;

/// The bytes of `preview`, which [`find_preview`] found in `reader`.
pub(crate) fn read_preview<R: Read + Seek>(reader: &mut R, preview: &Preview) -> Result<Vec<u8>> {
    if preview.length > MAX_PREVIEW_BYTES {
        return Err(damaged("preview too large"));
    }
    let length = usize::try_from(preview.length).map_err(|_| damaged("preview too large"))?;
    Source::new(reader)?
        .read(preview.offset, length)?
        .ok_or_else(|| damaged("the preview ends past the end of the file"))
}

/// Whether `header`, the first bytes of a file, is a TIFF whose first
/// directory carries `DNGVersion`.
pub(crate) fn is_dng(header: &[u8]) -> bool {
    let mut cursor = Cursor::new(header);
    let Ok(mut source) = Source::new(&mut cursor) else {
        return false;
    };
    let Some((tiff, first)) = Tiff::at(header, 0) else {
        return false;
    };
    matches!(
        read_directory(&mut source, tiff, first),
        Ok(Some(directory)) if directory.get(tag::DNG_VERSION).is_some()
    )
}

/// The EXIF data of the RAW file `reader` holds, written out again as a
/// TIFF structure of its own, which the info panel reads and copies carry:
/// IFD0's descriptive tags, the EXIF IFD without the maker note, and the
/// GPS IFD. TIFF-based files are read whole (the EXIF IFD may lie
/// anywhere); a RAF's EXIF is its preview's; a CR3's is spread over its
/// `CMT1` (IFD0), `CMT2` (EXIF), and `CMT4` (GPS) boxes. `None` when the
/// file has none, or none that parses. Only I/O errors are errors.
pub(crate) fn exif<R: Read + Seek>(reader: &mut R, format: RawFormat) -> Result<Option<Vec<u8>>> {
    let mut fields = Vec::new();
    match format {
        RawFormat::Raf => {
            let preview = match find_preview(reader, format) {
                Ok(preview) => preview,
                Err(Error::Io(error)) => return Err(Error::Io(error)),
                Err(_) => return Ok(None),
            };
            let head_len = preview.length.min(LONG_JPEG_HEAD as u64) as usize;
            if let Some(head) = Source::new(reader)?.read(preview.offset, head_len)?
                && let Some(tiff) = jpeg_exif(&head)
            {
                fields.extend(parse_exif(tiff.to_vec(), None));
            }
        }
        RawFormat::Cr3 => {
            let mut source = Source::new(reader)?;
            let mut movie = None;
            top_level_boxes(&mut source, |source, kind, start, end| {
                if &kind == b"moov" && movie.is_none() {
                    movie = read_movie(source, start, end)?;
                }
                Ok(())
            })?;
            for (kind, body) in movie.as_deref().map(canon_boxes).unwrap_or_default() {
                let context = match &kind {
                    b"CMT1" => None,
                    b"CMT2" => Some(exif::Context::Exif),
                    b"CMT4" => Some(exif::Context::Gps),
                    _ => continue,
                };
                fields.extend(parse_exif(body.to_vec(), context));
            }
        }
        _ => {
            if let Some(compact) = extract_tiff_exif(reader)? {
                fields.extend(parse_exif(compact, None));
            }
        }
    }

    let mut kept: Vec<exif::Field> = Vec::new();
    for field in fields {
        let duplicate = kept.iter().any(|other| other.tag == field.tag);
        if !duplicate && keeps(&field) {
            kept.push(field);
        }
    }
    if kept.is_empty() {
        return Ok(None);
    }
    let mut writer = exif::experimental::Writer::new();
    for field in &kept {
        writer.push_field(field);
    }
    let mut out = Cursor::new(Vec::new());
    Ok(writer
        .write(&mut out, false)
        .ok()
        .map(|()| out.into_inner()))
}

/// Seeks through a TIFF (or TIFF-based RAW) file to read only IFD0's
/// descriptive tags, the EXIF IFD (without maker notes), and the GPS IFD,
/// repacking them into a compact self-contained TIFF buffer (at most 1 MiB).
/// Avoids reading multi-hundred-MB image strips or RAW sensor payloads.
pub(crate) fn extract_tiff_exif<R: Read + Seek>(reader: &mut R) -> Result<Option<Vec<u8>>> {
    const MAX_TAG_BYTES: u64 = 64 * 1024;
    const MAX_TOTAL_BYTES: usize = 1024 * 1024;

    let mut source = Source::new(reader)?;
    let Some(header) = source.read(0, 8)? else {
        return Ok(None);
    };
    let Some((tiff, first)) = Tiff::at(&header, 0) else {
        return Ok(None);
    };
    let Some(ifd0) = read_directory(&mut source, tiff, first)? else {
        return Ok(None);
    };

    let mut budget = MAX_TOTAL_BYTES;
    let collect_ifd = |source: &mut Source<'_, R>,
                       budget: &mut usize,
                       dir: &Directory,
                       keep_tag: &dyn Fn(u16) -> bool|
     -> Result<Vec<(Entry, Option<Vec<u8>>)>> {
        let mut out = Vec::new();
        for &entry in &dir.entries {
            if !keep_tag(entry.tag) {
                continue;
            }
            let Some(unit_size) = entry.value_size() else {
                continue;
            };
            let Some(len) = u64::from(entry.count).checked_mul(unit_size) else {
                continue;
            };
            if len <= 4 {
                out.push((entry, None));
            } else if len <= MAX_TAG_BYTES && (len as usize) <= *budget {
                let Some(span) = entry.data(tiff) else {
                    continue;
                };
                if let Some(bytes) = source.read(span.offset, len as usize)? {
                    *budget = budget.saturating_sub(bytes.len());
                    out.push((entry, Some(bytes)));
                }
            }
        }
        out.sort_by_key(|(entry, _)| entry.tag);
        out.dedup_by_key(|(entry, _)| entry.tag);
        Ok(out)
    };

    let mut ifd0_entries = collect_ifd(&mut source, &mut budget, &ifd0, &is_descriptive_ifd0_tag)?;
    let exif_entries = match ifd0.number(tag::EXIF_IFD, tiff) {
        Some(offset) => match read_directory(&mut source, tiff, u64::from(offset))? {
            Some(dir) => collect_ifd(&mut source, &mut budget, &dir, &|t| t != tag::MAKER_NOTE)?,
            None => Vec::new(),
        },
        None => Vec::new(),
    };
    let gps_entries = match ifd0.number(tag::GPS_IFD, tiff) {
        Some(offset) => match read_directory(&mut source, tiff, u64::from(offset))? {
            Some(dir) => collect_ifd(&mut source, &mut budget, &dir, &|_| true)?,
            None => Vec::new(),
        },
        None => Vec::new(),
    };

    if ifd0_entries.is_empty() && exif_entries.is_empty() && gps_entries.is_empty() {
        return Ok(None);
    }

    let has_exif = !exif_entries.is_empty();
    let has_gps = !gps_entries.is_empty();
    if has_exif {
        ifd0_entries.push((
            Entry {
                tag: tag::EXIF_IFD,
                kind: 4,
                count: 1,
                value: [0; 4],
            },
            None,
        ));
    }
    if has_gps {
        ifd0_entries.push((
            Entry {
                tag: tag::GPS_IFD,
                kind: 4,
                count: 1,
                value: [0; 4],
            },
            None,
        ));
    }
    ifd0_entries.sort_by_key(|(entry, _)| entry.tag);
    ifd0_entries.dedup_by_key(|(entry, _)| entry.tag);

    let push_u16 = |buf: &mut Vec<u8>, value: u16| {
        buf.extend_from_slice(&if tiff.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        });
    };
    let push_u32 = |buf: &mut Vec<u8>, value: u32| {
        buf.extend_from_slice(&if tiff.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        });
    };
    let write_u32_at = |buf: &mut [u8], pos: usize, value: u32| {
        let bytes = if tiff.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        buf[pos..pos + 4].copy_from_slice(&bytes);
    };

    let mut buf = Vec::new();
    // Standard TIFF header (normalizes ORF/RW2 magic to 42).
    buf.extend_from_slice(if tiff.big_endian { b"MM" } else { b"II" });
    push_u16(&mut buf, 42);
    push_u32(&mut buf, 8);

    let write_ifd = |buf: &mut Vec<u8>,
                     entries: &[(Entry, Option<Vec<u8>>)]|
     -> (u32, Option<usize>, Option<usize>) {
        if !buf.len().is_multiple_of(2) {
            buf.push(0);
        }
        let ifd_offset = buf.len() as u32;
        push_u16(buf, entries.len() as u16);
        let mut exif_ptr_pos = None;
        let mut gps_ptr_pos = None;
        let mut patches = Vec::new();
        for (entry, data) in entries {
            push_u16(buf, entry.tag);
            push_u16(buf, entry.kind);
            push_u32(buf, entry.count);
            let value_pos = buf.len();
            if entry.tag == tag::EXIF_IFD && data.is_none() {
                exif_ptr_pos = Some(value_pos);
            } else if entry.tag == tag::GPS_IFD && data.is_none() {
                gps_ptr_pos = Some(value_pos);
            }
            buf.extend_from_slice(&entry.value);
            if let Some(bytes) = data {
                patches.push((value_pos, bytes.as_slice()));
            }
        }
        push_u32(buf, 0);
        for (value_pos, bytes) in patches {
            if !buf.len().is_multiple_of(2) {
                buf.push(0);
            }
            let data_offset = buf.len() as u32;
            write_u32_at(buf, value_pos, data_offset);
            buf.extend_from_slice(bytes);
        }
        (ifd_offset, exif_ptr_pos, gps_ptr_pos)
    };

    let (_, exif_ptr_pos, gps_ptr_pos) = write_ifd(&mut buf, &ifd0_entries);
    if has_exif {
        let (exif_offset, _, _) = write_ifd(&mut buf, &exif_entries);
        if let Some(pos) = exif_ptr_pos {
            write_u32_at(&mut buf, pos, exif_offset);
        }
    }
    if has_gps {
        let (gps_offset, _, _) = write_ifd(&mut buf, &gps_entries);
        if let Some(pos) = gps_ptr_pos {
            write_u32_at(&mut buf, pos, gps_offset);
        }
    }
    Ok(Some(buf))
}

fn is_descriptive_ifd0_tag(tag: u16) -> bool {
    matches!(
        tag,
        0x010E // ImageDescription
            | 0x010F // Make
            | 0x0110 // Model
            | 0x0112 // Orientation
            | 0x011A // XResolution
            | 0x011B // YResolution
            | 0x0128 // ResolutionUnit
            | 0x0131 // Software
            | 0x0132 // DateTime
            | 0x013B // Artist
            | 0x8298 // Copyright
    )
}

/// The fields of IFD0 and its EXIF and GPS IFDs in the TIFF structure
/// `data`. With `context`, IFD0's own fields are taken as that IFD's, as
/// a CR3 stores its EXIF and GPS IFDs each as a TIFF of its own.
fn parse_exif(data: Vec<u8>, context: Option<exif::Context>) -> Vec<exif::Field> {
    let parsed = match exif::Reader::new().continue_on_error(true).read_raw(data) {
        Ok(parsed) => parsed,
        Err(exif::Error::PartialResult(partial)) => partial.into_inner().0,
        Err(_) => return Vec::new(),
    };
    parsed
        .fields()
        .filter(|field| field.ifd_num == exif::In::PRIMARY)
        .map(|field| {
            let mut field = field.clone();
            if let Some(context) = context
                && field.tag.0 == exif::Context::Tiff
            {
                field.tag = exif::Tag(context, field.tag.1);
            }
            field
        })
        .collect()
}

/// Whether a copy keeps `field`: IFD0's tags that describe the picture
/// rather than where the RAW keeps its data, every EXIF tag but the maker
/// note (whose offsets would no longer point anywhere), and GPS.
fn keeps(field: &exif::Field) -> bool {
    use exif::{Context, Tag};

    const DESCRIPTIVE: [Tag; 11] = [
        Tag::ImageDescription,
        Tag::Make,
        Tag::Model,
        Tag::Orientation,
        Tag::XResolution,
        Tag::YResolution,
        Tag::ResolutionUnit,
        Tag::Software,
        Tag::DateTime,
        Tag::Artist,
        Tag::Copyright,
    ];
    if matches!(field.value, exif::Value::Unknown(..)) {
        return false;
    }
    match field.tag.0 {
        Context::Tiff => DESCRIPTIVE.contains(&field.tag),
        Context::Exif => field.tag != Tag::MakerNote,
        Context::Gps => true,
        _ => false,
    }
}

/// The TIFF structure in the EXIF segment of the JPEG `data`.
fn jpeg_exif(data: &[u8]) -> Option<&[u8]> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        while *data.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *data.get(at)?;
        at += 1;
        match marker {
            0x01 | 0xD0..=0xD7 => continue,
            0xD9 | 0xDA => return None,
            _ => {}
        }
        let length = usize::from(be_u16(data, at)?);
        let segment = data.get(at + 2..at + length.max(2))?;
        if marker == 0xE1
            && let Some(tiff) = segment.strip_prefix(b"Exif\0\0")
        {
            return Some(tiff);
        }
        at += length.max(2);
    }
}

/// A file read at offsets, never past its end.
struct Source<'r, R> {
    reader: &'r mut R,
    len: u64,
}

impl<'r, R: Read + Seek> Source<'r, R> {
    fn new(reader: &'r mut R) -> Result<Self> {
        let len = reader.seek(SeekFrom::End(0))?;
        Ok(Self { reader, len })
    }

    /// The `length` bytes at `offset`; `None` when they do not all lie
    /// inside the file.
    fn read(&mut self, offset: u64, length: usize) -> Result<Option<Vec<u8>>> {
        let fits = u64::try_from(length)
            .ok()
            .and_then(|length| offset.checked_add(length))
            .is_some_and(|end| end <= self.len);
        if !fits {
            return Ok(None);
        }
        self.reader.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; length];
        self.reader.read_exact(&mut bytes)?;
        Ok(Some(bytes))
    }

    /// Up to `length` bytes at `offset`, fewer where the file ends.
    fn read_up_to(&mut self, offset: u64, length: usize) -> Result<Option<Vec<u8>>> {
        let available = self.len.saturating_sub(offset);
        let length = usize::try_from(available).map_or(length, |available| length.min(available));
        if length == 0 {
            return Ok(None);
        }
        self.read(offset, length)
    }
}

/// A run of bytes in the file that may hold a JPEG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    offset: u64,
    length: u64,
}

impl Span {
    /// `length` bytes at `offset` past `base`; `None` on overflow or for
    /// an empty span.
    fn new(base: u64, offset: u64, length: u64) -> Option<Self> {
        (length > 0).then_some(())?;
        let offset = base.checked_add(offset)?;
        offset.checked_add(length)?;
        Some(Self { offset, length })
    }
}

/// How a TIFF structure's numbers are stored and where its offsets count
/// from.
#[derive(Debug, Clone, Copy)]
struct Tiff {
    big_endian: bool,
    /// The file offset of the TIFF header, which offsets are relative to.
    base: u64,
}

impl Tiff {
    /// The TIFF header at the start of `header`, which lies at `base` in
    /// the file, and the offset of its first directory. Accepts TIFF's
    /// magic number and those of ORF (`RO`, `RS`) and RW2 (`U`).
    fn at(header: &[u8], base: u64) -> Option<(Self, u64)> {
        let big_endian = match header.get(..2)? {
            b"II" => false,
            b"MM" => true,
            _ => return None,
        };
        let tiff = Self { big_endian, base };
        let magic = tiff.u16(header.get(2..4)?);
        if !matches!(magic, 42 | 0x4F52 | 0x5352 | 0x0055) {
            return None;
        }
        Some((tiff, u64::from(tiff.u32(header.get(4..8)?))))
    }

    fn u16(self, bytes: &[u8]) -> u16 {
        let bytes = [bytes[0], bytes[1]];
        if self.big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    }

    fn u32(self, bytes: &[u8]) -> u32 {
        let bytes = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if self.big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    }
}

/// One directory entry, its value not yet read.
#[derive(Debug, Clone, Copy)]
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    /// The value itself when it fits in four bytes, else its offset.
    value: [u8; 4],
}

impl Entry {
    /// Bytes per value of the entry's type; `None` for unknown types.
    fn value_size(self) -> Option<u64> {
        match self.kind {
            1 | 2 | 6 | 7 => Some(1),
            3 | 8 => Some(2),
            4 | 9 | 11 | 13 => Some(4),
            5 | 10 | 12 => Some(8),
            _ => None,
        }
    }

    /// The first value of a SHORT, LONG, or IFD entry.
    fn number(self, tiff: Tiff) -> Option<u32> {
        if self.count == 0 {
            return None;
        }
        match self.kind {
            3 => Some(u32::from(tiff.u16(&self.value))),
            4 | 13 => Some(tiff.u32(&self.value)),
            _ => None,
        }
    }

    /// Up to `max` values of a SHORT, LONG, or IFD entry, read from the
    /// file when they do not fit in the entry.
    fn numbers<R: Read + Seek>(
        self,
        source: &mut Source<'_, R>,
        tiff: Tiff,
        max: usize,
    ) -> Result<Vec<u32>> {
        let size = match self.kind {
            3 => 2,
            4 | 13 => 4,
            _ => return Ok(Vec::new()),
        };
        let count = usize::try_from(self.count).map_or(max, |count| count.min(max));
        let bytes = if size * count <= 4 {
            self.value[..size * count].to_vec()
        } else {
            let offset = u64::from(tiff.u32(&self.value));
            match tiff
                .base
                .checked_add(offset)
                .map(|offset| source.read(offset, size * count))
            {
                Some(read) => read?.unwrap_or_default(),
                None => Vec::new(),
            }
        };
        Ok(bytes
            .chunks_exact(size)
            .map(|value| {
                if size == 2 {
                    u32::from(tiff.u16(value))
                } else {
                    tiff.u32(value)
                }
            })
            .collect())
    }

    /// Where the entry's bytes lie, for BYTE and UNDEFINED data stored
    /// outside the entry.
    fn data(self, tiff: Tiff) -> Option<Span> {
        let length = u64::from(self.count).checked_mul(self.value_size()?)?;
        (length > 4).then_some(())?;
        Span::new(tiff.base, u64::from(tiff.u32(&self.value)), length)
    }
}

/// A directory's entries and the offset of the next directory (0: none).
#[derive(Debug, Default)]
struct Directory {
    entries: Vec<Entry>,
    next: u64,
}

impl Directory {
    fn get(&self, tag: u16) -> Option<Entry> {
        self.entries.iter().copied().find(|entry| entry.tag == tag)
    }

    fn number(&self, tag: u16, tiff: Tiff) -> Option<u32> {
        self.get(tag)?.number(tiff)
    }
}

/// The directory at `offset` in `tiff`; `None` when it does not fit in
/// the file or claims more entries than any real one has.
fn read_directory<R: Read + Seek>(
    source: &mut Source<'_, R>,
    tiff: Tiff,
    offset: u64,
) -> Result<Option<Directory>> {
    let Some(start) = tiff.base.checked_add(offset) else {
        return Ok(None);
    };
    let Some(count) = source.read(start, 2)? else {
        return Ok(None);
    };
    let count = tiff.u16(&count);
    if count == 0 || count > MAX_ENTRIES {
        return Ok(None);
    }
    let Some(table) = source.read(start + 2, 12 * usize::from(count))? else {
        return Ok(None);
    };
    let entries = table
        .as_chunks::<12>()
        .0
        .iter()
        .map(|entry| Entry {
            tag: tiff.u16(&entry[0..2]),
            kind: tiff.u16(&entry[2..4]),
            count: tiff.u32(&entry[4..8]),
            value: [entry[8], entry[9], entry[10], entry[11]],
        })
        .collect();
    // A file cut off right after the table has no next directory.
    let next = source
        .read(start + 2 + 12 * u64::from(count), 4)?
        .map_or(0, |next| u64::from(tiff.u32(&next)));
    Ok(Some(Directory { entries, next }))
}

/// What walking a TIFF-based RAW file finds.
#[derive(Debug, Default)]
struct Walk {
    /// Runs of bytes that may hold a JPEG, in the order found.
    spans: Vec<Span>,
    /// IFD0's orientation.
    orientation: Option<Orientation>,
}

/// Which list a directory was reached from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reached {
    /// IFD0 and the directories its `next` offsets chain to.
    Chain,
    /// A `SubIFDs` entry.
    Sub,
    /// The EXIF IFD, the only one with a maker note.
    Exif,
}

fn tiff_spans<R: Read + Seek>(source: &mut Source<'_, R>) -> Result<Walk> {
    let header = source
        .read(0, 8)?
        .ok_or_else(|| damaged("the file is too short"))?;
    let (tiff, first) = Tiff::at(&header, 0).ok_or_else(|| damaged("not a TIFF header"))?;
    let mut walk = Walk::default();
    let mut queue = VecDeque::from([(first, Reached::Chain)]);
    let mut seen = HashSet::new();
    while let Some((offset, reached)) = queue.pop_front() {
        if seen.len() >= MAX_DIRECTORIES || !seen.insert(offset) {
            continue;
        }
        let Some(directory) = read_directory(source, tiff, offset)? else {
            continue;
        };
        if seen.len() == 1 {
            walk.orientation = directory
                .number(tag::ORIENTATION, tiff)
                .and_then(|value| u8::try_from(value).ok())
                .and_then(Orientation::from_exif);
        }
        walk.spans.extend(directory_spans(&directory, tiff));
        if reached == Reached::Chain && directory.next != 0 {
            queue.push_back((directory.next, Reached::Chain));
        }
        if let Some(entry) = directory.get(tag::SUB_IFDS) {
            for sub in entry.numbers(source, tiff, MAX_SUBDIRECTORIES)? {
                queue.push_back((u64::from(sub), Reached::Sub));
            }
        }
        if let Some(exif) = directory.number(tag::EXIF_IFD, tiff) {
            queue.push_back((u64::from(exif), Reached::Exif));
        }
        if reached == Reached::Exif
            && let Some(note) = directory
                .get(tag::MAKER_NOTE)
                .and_then(|entry| entry.data(tiff))
        {
            walk.spans.extend(olympus_preview(source, tiff, note)?);
        }
    }
    Ok(walk)
}

/// The JPEGs one directory points at: `JPEGInterchangeFormat`, a single
/// strip compressed as JPEG (6, or 7 as DNG previews are), and
/// Panasonic's `JpgFromRaw`.
fn directory_spans(directory: &Directory, tiff: Tiff) -> Vec<Span> {
    let mut spans = Vec::new();
    let number = |tag| directory.number(tag, tiff).map(u64::from);
    if let (Some(offset), Some(length)) = (
        number(tag::JPEG_INTERCHANGE_FORMAT),
        number(tag::JPEG_INTERCHANGE_FORMAT_LENGTH),
    ) {
        spans.extend(Span::new(tiff.base, offset, length));
    }
    let single = |tag| directory.get(tag).filter(|entry| entry.count == 1);
    if matches!(number(tag::COMPRESSION), Some(6 | 7))
        && let (Some(offsets), Some(lengths)) =
            (single(tag::STRIP_OFFSETS), single(tag::STRIP_BYTE_COUNTS))
        && let (Some(offset), Some(length)) = (offsets.number(tiff), lengths.number(tiff))
    {
        spans.extend(Span::new(tiff.base, offset.into(), length.into()));
    }
    if let Some(span) = directory
        .get(tag::JPG_FROM_RAW)
        .filter(|entry| matches!(entry.kind, 1 | 7))
        .and_then(|entry| entry.data(tiff))
    {
        spans.push(span);
    }
    spans
}

/// The preview in an Olympus maker note at `note`, from its camera
/// settings directory. Newer notes (`OLYMPUS\0` and a byte order) count
/// offsets from their own start; older ones (`OLYMP\0`) from the file's
/// TIFF header.
fn olympus_preview<R: Read + Seek>(
    source: &mut Source<'_, R>,
    tiff: Tiff,
    note: Span,
) -> Result<Option<Span>> {
    let Some(header) = source.read(note.offset, 12)? else {
        return Ok(None);
    };
    let (note_tiff, first) = if header.starts_with(b"OLYMPUS\0") {
        let Some((note_tiff, _)) = Tiff::at(&[&header[8..12], &[0; 4]].concat(), note.offset)
            .or_else(|| {
                // `II` or `MM` followed by version 3, not TIFF's magic.
                let big_endian = &header[8..10] == b"MM";
                (big_endian || &header[8..10] == b"II").then_some((
                    Tiff {
                        big_endian,
                        base: note.offset,
                    },
                    0,
                ))
            })
        else {
            return Ok(None);
        };
        (note_tiff, 12)
    } else if header.starts_with(b"OLYMP\0") {
        (tiff, note.offset - tiff.base + 8)
    } else {
        return Ok(None);
    };
    let Some(note_directory) = read_directory(source, note_tiff, first)? else {
        return Ok(None);
    };
    let Some(settings) = note_directory.number(tag::OLYMPUS_CAMERA_SETTINGS, note_tiff) else {
        return Ok(None);
    };
    let Some(settings) = read_directory(source, note_tiff, settings.into())? else {
        return Ok(None);
    };
    let start = settings.number(tag::OLYMPUS_PREVIEW_START, note_tiff);
    let length = settings.number(tag::OLYMPUS_PREVIEW_LENGTH, note_tiff);
    Ok(start
        .zip(length)
        .and_then(|(start, length)| Span::new(note_tiff.base, start.into(), length.into())))
}

/// The JPEG a RAF's header points at.
fn raf_spans<R: Read + Seek>(source: &mut Source<'_, R>) -> Result<Vec<Span>> {
    let header = source
        .read(0, 0x5C)?
        .ok_or_else(|| damaged("the RAF header is cut off"))?;
    let offset = u64::from(be_u32(&header, 0x54).unwrap_or(0));
    let length = u64::from(be_u32(&header, 0x58).unwrap_or(0));
    Ok(Span::new(0, offset, length).into_iter().collect())
}

/// Canon's box of metadata and the thumbnail inside a CR3's `moov`.
const CANON_UUID: [u8; 16] = [
    0x85, 0xC0, 0xB6, 0x87, 0x82, 0x0F, 0x11, 0xE0, 0x81, 0x11, 0xF4, 0xCE, 0x46, 0x2B, 0x6A, 0x48,
];

/// The top-level box that holds a CR3's `PRVW` preview.
const PREVIEW_UUID: [u8; 16] = [
    0xEA, 0xF4, 0x2B, 0x5E, 0x1C, 0x98, 0x4B, 0x88, 0xB9, 0xFB, 0xB7, 0xDC, 0x40, 0x6E, 0x4D, 0x16,
];

/// The JPEGs of a CR3 (the `THMB` thumbnail, the `PRVW` preview, and the
/// first sample of each track, of which the first is the camera's
/// full-size JPEG), and the orientation in its `CMT1` TIFF.
fn cr3_spans<R: Read + Seek>(
    source: &mut Source<'_, R>,
) -> Result<(Vec<Span>, Option<Orientation>)> {
    let mut spans = Vec::new();
    let mut orientation = None;
    top_level_boxes(source, |source, kind, start, end| {
        match &kind {
            b"moov" => {
                if let Some(movie) = read_movie(source, start, end)? {
                    orientation = movie_spans(&movie, start, &mut spans);
                }
            }
            b"uuid" => {
                if let Some(head) = source.read_up_to(start, 16 + 8 + 32)?
                    && head.get(..16) == Some(PREVIEW_UUID.as_slice())
                {
                    // The UUID, eight bytes picos does not need, then `PRVW`.
                    let boxes_at = start + 16 + 8;
                    let rest = head.get(24..).unwrap_or_default();
                    if let Some((kind, body, body_end)) = box_header(rest, boxes_at, end)
                        && &kind == b"PRVW"
                    {
                        // Version and flags, 1, width, height, 1, then the
                        // JPEG's length and the JPEG.
                        let length = usize::try_from(body - boxes_at)
                            .ok()
                            .and_then(|header| rest.get(header..))
                            .and_then(|body| be_u32(body, 12));
                        if let Some(length) = length {
                            let jpeg = body + 16;
                            let length = u64::from(length).min(body_end.saturating_sub(jpeg));
                            spans.extend(Span::new(0, jpeg, length));
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok((spans, orientation))
}

/// Calls `visit` with the type of each top-level box of an ISO base media
/// file, where its body starts, and where it ends, up to the first box
/// that does not fit in the file.
fn top_level_boxes<R: Read + Seek>(
    source: &mut Source<'_, R>,
    mut visit: impl FnMut(&mut Source<'_, R>, [u8; 4], u64, u64) -> Result<()>,
) -> Result<()> {
    let mut at = 0;
    for _ in 0..MAX_BOXES {
        let Some(header) = source.read_up_to(at, 16)? else {
            break;
        };
        let Some((kind, start, end)) = box_header(&header, at, source.len) else {
            break;
        };
        visit(source, kind, start, end)?;
        at = end;
    }
    Ok(())
}

/// The body of a CR3's `moov` box, which lies from `start` to `end`.
fn read_movie<R: Read + Seek>(
    source: &mut Source<'_, R>,
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>> {
    if end - start > MAX_MOVIE_BOX {
        return Ok(None);
    }
    match usize::try_from(end - start) {
        Ok(length) => source.read(start, length),
        Err(_) => Ok(None),
    }
}

/// The boxes inside Canon's box in the `moov` box `movie`.
fn canon_boxes(movie: &[u8]) -> Vec<([u8; 4], &[u8])> {
    boxes(movie)
        .filter(|(kind, body)| kind == b"uuid" && body.get(..16) == Some(CANON_UUID.as_slice()))
        .flat_map(|(_, body)| boxes(&body[16..]))
        .collect()
}

/// Adds the JPEGs of the `moov` box `movie`, which starts at `start` in
/// the file, to `spans`, and returns the orientation of its `CMT1`.
fn movie_spans(movie: &[u8], start: u64, spans: &mut Vec<Span>) -> Option<Orientation> {
    let mut orientation = None;
    for (kind, body) in canon_boxes(movie) {
        match &kind {
            b"CMT1" => orientation = tiff_orientation(body),
            // Version and flags, width, height, the JPEG's length, two
            // more fields, then the JPEG.
            b"THMB" => {
                if let Some(length) = be_u32(body, 8) {
                    let length = u64::from(length).min((body.len() as u64).saturating_sub(16));
                    spans.extend(Span::new(start + offset_in(movie, body), 16, length));
                }
            }
            _ => {}
        }
    }
    for (kind, body) in boxes(movie) {
        if &kind == b"trak" {
            spans.extend(first_sample(body));
        }
    }
    orientation
}

/// The first sample of a track (`trak` box `track`): its offset from
/// `co64` or `stco` and its size from `stsz`.
fn first_sample(track: &[u8]) -> Option<Span> {
    let table = [b"mdia", b"minf", b"stbl"]
        .iter()
        .try_fold(track, |parent, kind| child(parent, kind))?;
    let sizes = child(table, b"stsz")?;
    // Version and flags, the size every sample has (0: listed), the
    // count, then the sizes.
    let size = match be_u32(sizes, 4)? {
        0 => be_u32(sizes, 12)?,
        size => size,
    };
    let offset = match child(table, b"co64") {
        Some(offsets) => be_u64(offsets, 8)?,
        None => u64::from(be_u32(child(table, b"stco")?, 8)?),
    };
    Span::new(0, offset, size.into())
}

/// The body of the first box of type `kind` in `data`.
fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(found, _)| found == kind)
        .map(|(_, body)| body)
}

/// Where `part`, a slice of `whole`, starts in it.
fn offset_in(whole: &[u8], part: &[u8]) -> u64 {
    (part.as_ptr() as usize - whole.as_ptr() as usize) as u64
}

/// The type of the box whose header starts `data`, which lies at `at` in
/// a file or box that ends at `limit`, with where its body starts and
/// where it ends.
fn box_header(data: &[u8], at: u64, limit: u64) -> Option<([u8; 4], u64, u64)> {
    let kind: [u8; 4] = data.get(4..8)?.try_into().ok()?;
    let (header, size) = match be_u32(data, 0)? {
        0 => (8, limit.checked_sub(at)?),
        1 => (16, be_u64(data, 8)?),
        size => (8, u64::from(size)),
    };
    let end = at.checked_add(size)?;
    (size >= header && end <= limit).then_some((kind, at + header, end))
}

/// The boxes that follow one another in `data`, up to the first that
/// does not fit.
fn boxes(data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let (kind, start, end) = box_header(rest, 0, rest.len() as u64)?;
        let body = rest.get(start as usize..end as usize)?;
        rest = &rest[end as usize..];
        Some((kind, body))
    })
}

/// The orientation in IFD0 of the TIFF structure `data`.
fn tiff_orientation(data: &[u8]) -> Option<Orientation> {
    let (tiff, first) = Tiff::at(data, 0)?;
    let mut cursor = Cursor::new(data);
    let mut source = Source::new(&mut cursor).ok()?;
    let directory = read_directory(&mut source, tiff, first).ok()??;
    let value = directory.number(tag::ORIENTATION, tiff)?;
    Orientation::from_exif(u8::try_from(value).ok()?)
}

/// What a JPEG's header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    width: u32,
    height: u32,
    /// From its EXIF segment, if it has one.
    orientation: Option<Orientation>,
    /// It has an ICC profile segment.
    icc_profile: bool,
}

/// What reading a JPEG's header found.
enum Head {
    Frame(Frame),
    /// Not a JPEG picos shows: not one at all, or one whose frame is not
    /// 8-bit baseline or progressive Huffman-coded gray or color. Lossless
    /// JPEG is how CR2, DNG, and others store sensor data.
    Refused,
    /// The header runs past the bytes read.
    Cut,
}

/// The frame header of the JPEG `span` holds, if it is one picos shows.
fn inspect<R: Read + Seek>(source: &mut Source<'_, R>, span: Span) -> Result<Option<Frame>> {
    if span
        .offset
        .checked_add(span.length)
        .is_none_or(|end| end > source.len)
    {
        return Ok(None);
    }
    let length = usize::try_from(span.length).unwrap_or(usize::MAX);
    for window in [JPEG_HEAD, LONG_JPEG_HEAD] {
        let Some(head) = source.read(span.offset, window.min(length))? else {
            return Ok(None);
        };
        match jpeg_head(&head) {
            Head::Frame(frame) => return Ok(Some(frame)),
            Head::Refused => return Ok(None),
            Head::Cut if window >= length => return Ok(None),
            Head::Cut => {}
        }
    }
    Ok(None)
}

/// Reads the markers of the JPEG `data` starts with, up to its frame
/// header.
fn jpeg_head(data: &[u8]) -> Head {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return Head::Refused;
    }
    let mut orientation = None;
    let mut icc_profile = false;
    let mut at = 2;
    loop {
        match data.get(at) {
            Some(0xFF) => {}
            Some(_) => return Head::Refused,
            None => return Head::Cut,
        }
        // A marker may be preceded by any number of fill bytes.
        while data.get(at) == Some(&0xFF) {
            at += 1;
        }
        let Some(&marker) = data.get(at) else {
            return Head::Cut;
        };
        at += 1;
        match marker {
            // Markers without a segment.
            0x01 | 0xD0..=0xD7 => continue,
            // The image data or its end, before any frame.
            0xD9 | 0xDA => return Head::Refused,
            _ => {}
        }
        let Some(length) = be_u16(data, at).map(usize::from) else {
            return Head::Cut;
        };
        if length < 2 {
            return Head::Refused;
        }
        let Some(segment) = data.get(at + 2..at + length) else {
            return Head::Cut;
        };
        match marker {
            0xE1 => {
                if let Some(tiff) = segment.strip_prefix(b"Exif\0\0") {
                    orientation = orientation.or_else(|| tiff_orientation(tiff));
                }
            }
            0xE2 => icc_profile |= segment.starts_with(b"ICC_PROFILE\0"),
            // Baseline, extended, and progressive Huffman-coded frames:
            // precision, height, width, component count.
            0xC0..=0xC2 => {
                let (Some(&precision), Some(height), Some(width), Some(&components)) = (
                    segment.first(),
                    be_u16(segment, 1),
                    be_u16(segment, 3),
                    segment.get(5),
                ) else {
                    return Head::Refused;
                };
                if precision != 8 || !matches!(components, 1 | 3) || width == 0 || height == 0 {
                    return Head::Refused;
                }
                return Head::Frame(Frame {
                    width: width.into(),
                    height: height.into(),
                    orientation,
                    icc_profile,
                });
            }
            // Lossless, hierarchical, and arithmetic-coded frames.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return Head::Refused,
            _ => {}
        }
        at += length;
    }
}

fn damaged(message: &str) -> Error {
    Error::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("RAW".to_owned()),
        message.to_owned(),
    )))
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use image::codecs::jpeg::JpegEncoder;
    use image::{GenericImageView, Rgb, RgbImage};

    use super::*;

    /// A JPEG of `width` × `height` quadrants: red top-left, lime
    /// bottom-right, blue elsewhere.
    pub(crate) fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_fn(width, height, |x, y| {
            match (x < width / 2, y < height / 2) {
                (true, true) => Rgb([255, 0, 0]),
                (false, false) => Rgb([0, 255, 0]),
                _ => Rgb([0, 0, 255]),
            }
        });
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 95)
            .encode_image(&image)
            .unwrap();
        out
    }

    /// The start of a lossless JPEG (SOF3), as CR2 and DNG store sensor
    /// data: a larger frame than any preview, which must never be picked.
    fn lossless(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xC3, 0, 11, 14];
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&[1, 1, 0x11, 0]);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out.resize(400, 0x55);
        out
    }

    /// One directory entry for [`Builder::directory`].
    struct Field {
        tag: u16,
        kind: u16,
        count: u32,
        data: Vec<u8>,
    }

    /// Lays out TIFF-structured files: a header, then data and directories
    /// appended one after another.
    struct Builder {
        bytes: Vec<u8>,
        big_endian: bool,
    }

    impl Builder {
        /// `magic` is the first four bytes: byte order and magic number.
        fn new(magic: &[u8; 4]) -> Self {
            let mut bytes = magic.to_vec();
            bytes.extend_from_slice(&[0; 4]);
            Self {
                big_endian: magic.starts_with(b"MM"),
                bytes,
            }
        }

        fn u16(&self, value: u16) -> [u8; 2] {
            if self.big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        }

        fn u32(&self, value: u32) -> [u8; 4] {
            if self.big_endian {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        }

        /// Appends `data` at an even offset and returns that offset.
        fn blob(&mut self, data: &[u8]) -> u32 {
            if self.bytes.len() % 2 == 1 {
                self.bytes.push(0);
            }
            let at = u32::try_from(self.bytes.len()).unwrap();
            self.bytes.extend_from_slice(data);
            at
        }

        fn short(&self, tag: u16, value: u16) -> Field {
            Field {
                tag,
                kind: 3,
                count: 1,
                data: self.u16(value).to_vec(),
            }
        }

        fn long(&self, tag: u16, value: u32) -> Field {
            self.longs(tag, &[value])
        }

        fn longs(&self, tag: u16, values: &[u32]) -> Field {
            Field {
                tag,
                kind: 4,
                count: u32::try_from(values.len()).unwrap(),
                data: values.iter().flat_map(|value| self.u32(*value)).collect(),
            }
        }

        fn rational(&self, tag: u16, numerator: u32, denominator: u32) -> Field {
            Field {
                tag,
                kind: 5,
                count: 1,
                data: [self.u32(numerator), self.u32(denominator)].concat(),
            }
        }

        fn ascii(&self, tag: u16, text: &str) -> Field {
            let mut data = text.as_bytes().to_vec();
            data.push(0);
            Self::bytes(tag, 2, data)
        }

        fn bytes(tag: u16, kind: u16, data: Vec<u8>) -> Field {
            Field {
                tag,
                kind,
                count: u32::try_from(data.len()).unwrap(),
                data,
            }
        }

        /// A JPEG appended and pointed at by `JPEGInterchangeFormat`.
        fn jpeg_fields(&mut self, jpeg: &[u8]) -> [Field; 2] {
            let at = self.blob(jpeg);
            [
                self.long(tag::JPEG_INTERCHANGE_FORMAT, at),
                self.long(tag::JPEG_INTERCHANGE_FORMAT_LENGTH, jpeg.len() as u32),
            ]
        }

        /// A single strip of `compression`, appended.
        fn strip_fields(&mut self, compression: u16, data: &[u8]) -> [Field; 3] {
            let at = self.blob(data);
            [
                self.short(tag::COMPRESSION, compression),
                self.long(tag::STRIP_OFFSETS, at),
                self.long(tag::STRIP_BYTE_COUNTS, data.len() as u32),
            ]
        }

        /// Appends a directory of `fields` followed by `next`, its values
        /// longer than four bytes stored before it, and returns its offset.
        fn directory(&mut self, fields: Vec<Field>, next: u32) -> u32 {
            let mut entries = Vec::new();
            for field in fields {
                let value = if field.data.len() <= 4 {
                    let mut value = field.data.clone();
                    value.resize(4, 0);
                    value
                } else {
                    let at = self.blob(&field.data);
                    self.u32(at).to_vec()
                };
                entries.push((field.tag, field.kind, field.count, value));
            }
            let mut table = self.u16(u16::try_from(entries.len()).unwrap()).to_vec();
            for (tag, kind, count, value) in entries {
                table.extend_from_slice(&self.u16(tag));
                table.extend_from_slice(&self.u16(kind));
                table.extend_from_slice(&self.u32(count));
                table.extend_from_slice(&value);
            }
            table.extend_from_slice(&self.u32(next));
            self.blob(&table)
        }

        /// Makes the directory at `offset` IFD0 and returns the file.
        fn finish(mut self, offset: u32) -> Vec<u8> {
            let offset = self.u32(offset);
            self.bytes[4..8].copy_from_slice(&offset);
            self.bytes
        }
    }

    /// A NEF as Nikon lays it out: a small JPEG in IFD0, the full-size
    /// preview and the sensor data in `SubIFDs`, turned a quarter
    /// clockwise.
    pub(crate) fn nef() -> Vec<u8> {
        let mut file = Builder::new(b"II*\0");
        let preview = file.jpeg_fields(&jpeg(64, 48));
        let preview = file.directory(preview.into(), 0);
        let sensor = file.strip_fields(34713, &[0x12; 300]);
        let sensor = file.directory(sensor.into(), 0);
        let mut fields: Vec<Field> = file.jpeg_fields(&jpeg(16, 12)).into();
        fields.push(file.short(tag::ORIENTATION, 6));
        fields.push(file.longs(tag::SUB_IFDS, &[preview, sensor]));
        let first = file.directory(fields, 0);
        file.finish(first)
    }

    /// A CR2: its marker after the header, a JPEG strip in IFD0, a
    /// thumbnail in IFD1, and lossless sensor data in IFD3.
    fn cr2() -> Vec<u8> {
        let mut file = Builder::new(b"II*\0");
        file.blob(b"CR\x02\0\0\0\0\0");
        let sensor = file.strip_fields(6, &lossless(400, 300));
        let fourth = file.directory(sensor.into(), 0);
        let third = file.directory(vec![file.short(tag::COMPRESSION, 1)], fourth);
        let thumbnail = file.jpeg_fields(&jpeg(8, 6));
        let second = file.directory(thumbnail.into(), third);
        let mut fields: Vec<Field> = file.strip_fields(6, &jpeg(32, 24)).into();
        fields.push(file.short(tag::ORIENTATION, 1));
        let first = file.directory(fields, second);
        file.finish(first)
    }

    /// A DNG: `DNGVersion`, an uncompressed thumbnail in IFD0, and a JPEG
    /// preview (compression 7) beside lossless sensor data in `SubIFDs`;
    /// without the preview when `preview` is false.
    pub(crate) fn dng(preview: bool) -> Vec<u8> {
        let mut file = Builder::new(b"II*\0");
        let mut subs = Vec::new();
        let sensor = file.strip_fields(7, &lossless(400, 300));
        subs.push(file.directory(sensor.into(), 0));
        if preview {
            let jpeg = file.strip_fields(7, &jpeg(40, 30));
            subs.push(file.directory(jpeg.into(), 0));
        }
        let mut fields: Vec<Field> = file.strip_fields(1, &[0x80; 4 * 3 * 4]).into();
        fields.push(Builder::bytes(tag::DNG_VERSION, 1, vec![1, 4, 0, 0]));
        fields.push(file.longs(tag::SUB_IFDS, &subs));
        let first = file.directory(fields, 0);
        file.finish(first)
    }

    /// A PEF: big-endian, sensor data in IFD0, a thumbnail in IFD1, and
    /// the preview in IFD2, upside down.
    fn pef() -> Vec<u8> {
        let mut file = Builder::new(b"MM\0*");
        let preview = file.jpeg_fields(&jpeg(60, 40));
        let third = file.directory(preview.into(), 0);
        let thumbnail = file.jpeg_fields(&jpeg(16, 12));
        let second = file.directory(thumbnail.into(), third);
        let mut fields: Vec<Field> = file.strip_fields(65535, &[0x34; 300]).into();
        fields.push(file.short(tag::ORIENTATION, 3));
        let first = file.directory(fields, second);
        file.finish(first)
    }

    /// An ARW: the preview in IFD0, a thumbnail in IFD1.
    fn arw() -> Vec<u8> {
        let mut file = Builder::new(b"II*\0");
        let thumbnail = file.jpeg_fields(&jpeg(16, 12));
        let second = file.directory(thumbnail.into(), 0);
        let mut fields: Vec<Field> = file.jpeg_fields(&jpeg(48, 32)).into();
        fields.push(file.short(tag::ORIENTATION, 8));
        let first = file.directory(fields, second);
        file.finish(first)
    }

    /// An SRW: the preview as a JPEG strip in a `SubIFDs` directory.
    fn srw() -> Vec<u8> {
        let mut file = Builder::new(b"II*\0");
        let preview = file.strip_fields(6, &jpeg(50, 30));
        let preview = file.directory(preview.into(), 0);
        let fields = vec![file.longs(tag::SUB_IFDS, &[preview])];
        let first = file.directory(fields, 0);
        file.finish(first)
    }

    /// An RW2: Panasonic's magic number and the preview in `JpgFromRaw`.
    fn rw2() -> Vec<u8> {
        let mut file = Builder::new(b"IIU\0");
        let fields = vec![
            Builder::bytes(tag::JPG_FROM_RAW, 7, jpeg(40, 30)),
            file.short(tag::ORIENTATION, 1),
        ];
        let first = file.directory(fields, 0);
        file.finish(first)
    }

    /// An ORF: Olympus's magic number, and the preview only in the camera
    /// settings of the maker note in the EXIF IFD.
    pub(crate) fn orf() -> Vec<u8> {
        let mut file = Builder::new(b"IIRO");
        // The maker note, its offsets counted from its own start: a header,
        // a directory at 12 pointing at the camera settings at 30, which
        // point at the JPEG at 60.
        let mut note = b"OLYMPUS\0II\x03\0".to_vec();
        note.extend_from_slice(&1u16.to_le_bytes());
        note.extend_from_slice(&tag::OLYMPUS_CAMERA_SETTINGS.to_le_bytes());
        note.extend_from_slice(&13u16.to_le_bytes());
        note.extend_from_slice(&1u32.to_le_bytes());
        note.extend_from_slice(&30u32.to_le_bytes());
        note.extend_from_slice(&0u32.to_le_bytes());
        let preview = jpeg(36, 24);
        note.extend_from_slice(&2u16.to_le_bytes());
        for (tag, value) in [
            (tag::OLYMPUS_PREVIEW_START, 60),
            (tag::OLYMPUS_PREVIEW_LENGTH, preview.len() as u32),
        ] {
            note.extend_from_slice(&tag.to_le_bytes());
            note.extend_from_slice(&4u16.to_le_bytes());
            note.extend_from_slice(&1u32.to_le_bytes());
            note.extend_from_slice(&value.to_le_bytes());
        }
        note.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(note.len(), 60);
        note.extend_from_slice(&preview);

        let exif = vec![
            file.rational(0x829A, 1, 250),
            Builder::bytes(tag::MAKER_NOTE, 7, note),
        ];
        let exif = file.directory(exif, 0);
        let mut fields: Vec<Field> = file.strip_fields(1, &[0x56; 300]).into();
        fields.push(file.ascii(0x010F, "OLYMPUS IMAGING CORP."));
        fields.push(file.long(tag::EXIF_IFD, exif));
        let first = file.directory(fields, 0);
        file.finish(first)
    }

    /// A RAF: Fujifilm's header pointing at a JPEG whose own EXIF says
    /// orientation 6, then stand-in sensor data.
    fn raf() -> Vec<u8> {
        let preview = crate::probe::tests::with_exif_orientation(&jpeg(40, 30), 6);
        let mut file = b"FUJIFILMCCD-RAW 0201FF389201".to_vec();
        file.resize(0x54, 0);
        file.extend_from_slice(&0x60u32.to_be_bytes());
        file.extend_from_slice(&(preview.len() as u32).to_be_bytes());
        file.resize(0x60, 0);
        file.extend_from_slice(&preview);
        file.extend_from_slice(&[0x78; 500]);
        file
    }

    /// An ISO base media box.
    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    /// A CR3: `CMT1` turning the picture upside down, `CMT2` with an
    /// exposure time, a `THMB` thumbnail, a track whose first sample is
    /// the full-size JPEG in `mdat`, and a `PRVW` preview.
    pub(crate) fn cr3() -> Vec<u8> {
        let ifd0 = {
            let mut file = Builder::new(b"II*\0");
            let fields = vec![file.ascii(0x010F, "Canon"), file.short(tag::ORIENTATION, 3)];
            let first = file.directory(fields, 0);
            file.finish(first)
        };
        let exif = {
            let mut file = Builder::new(b"II*\0");
            let fields = vec![file.rational(0x829A, 1, 125)];
            let first = file.directory(fields, 0);
            file.finish(first)
        };
        let thumbnail = jpeg(16, 12);
        let mut thmb = vec![0; 16];
        thmb[8..12].copy_from_slice(&(thumbnail.len() as u32).to_be_bytes());
        thmb.extend_from_slice(&thumbnail);
        let full = jpeg(64, 48);
        let prvw_jpeg = jpeg(32, 24);
        let mut prvw = vec![0; 16];
        prvw[12..16].copy_from_slice(&(prvw_jpeg.len() as u32).to_be_bytes());
        prvw.extend_from_slice(&prvw_jpeg);

        let ftyp = atom(b"ftyp", b"crx \0\0\0\x01crx isom");
        let movie = |sample_at: u64| {
            let canon = [
                CANON_UUID.to_vec(),
                atom(b"CMT1", &ifd0),
                atom(b"CMT2", &exif),
                atom(b"THMB", &thmb),
            ]
            .concat();
            let mut stsz = vec![0; 4];
            stsz.extend_from_slice(&(full.len() as u32).to_be_bytes());
            stsz.extend_from_slice(&1u32.to_be_bytes());
            let mut co64 = vec![0; 4];
            co64.extend_from_slice(&1u32.to_be_bytes());
            co64.extend_from_slice(&sample_at.to_be_bytes());
            let table = [atom(b"stsz", &stsz), atom(b"co64", &co64)].concat();
            let track = atom(
                b"trak",
                &atom(b"mdia", &atom(b"minf", &atom(b"stbl", &table))),
            );
            atom(b"moov", &[atom(b"uuid", &canon), track].concat())
        };
        let preview = atom(
            b"uuid",
            &[PREVIEW_UUID.to_vec(), vec![0; 8], atom(b"PRVW", &prvw)].concat(),
        );
        let sample_at = ftyp.len() + movie(0).len() + preview.len() + 8;
        [ftyp, movie(sample_at as u64), preview, atom(b"mdat", &full)].concat()
    }

    fn find(data: &[u8], format: RawFormat) -> Result<Preview> {
        find_preview(&mut Cursor::new(data), format)
    }

    /// The preview's size and orientation as found.
    fn found(data: &[u8], format: RawFormat) -> (u32, u32, Orientation) {
        let preview = find(data, format).unwrap();
        (preview.width, preview.height, preview.orientation)
    }

    #[test]
    fn finds_the_largest_preview_of_each_format() {
        use Orientation::*;

        assert_eq!(found(&nef(), RawFormat::Nef), (64, 48, Rotate90));
        assert_eq!(found(&cr2(), RawFormat::Cr2), (32, 24, NoTransforms));
        assert_eq!(found(&dng(true), RawFormat::Dng), (40, 30, NoTransforms));
        assert_eq!(found(&pef(), RawFormat::Pef), (60, 40, Rotate180));
        assert_eq!(found(&arw(), RawFormat::Arw), (48, 32, Rotate270));
        assert_eq!(found(&srw(), RawFormat::Srw), (50, 30, NoTransforms));
        assert_eq!(found(&rw2(), RawFormat::Rw2), (40, 30, NoTransforms));
        assert_eq!(found(&orf(), RawFormat::Orf), (36, 24, NoTransforms));
        // A RAF records its orientation only in its JPEG's EXIF.
        assert_eq!(found(&raf(), RawFormat::Raf), (40, 30, Rotate90));
        // The track's full-size JPEG beats `PRVW` and `THMB`.
        assert_eq!(found(&cr3(), RawFormat::Cr3), (64, 48, Rotate180));
    }

    #[test]
    fn reads_the_preview_it_found() {
        for (data, format) in [
            (nef(), RawFormat::Nef),
            (orf(), RawFormat::Orf),
            (raf(), RawFormat::Raf),
            (cr3(), RawFormat::Cr3),
        ] {
            let mut cursor = Cursor::new(data.as_slice());
            let preview = find_preview(&mut cursor, format).unwrap();
            let jpeg = read_preview(&mut cursor, &preview).unwrap();
            let image = image::load_from_memory(&jpeg).unwrap();
            assert_eq!(image.dimensions(), (preview.width, preview.height));
            // Red top-left, lime bottom-right, as stored.
            assert!(image.get_pixel(0, 0).0[0] > 200, "{format:?}");
            let (right, bottom) = (preview.width - 1, preview.height - 1);
            assert!(image.get_pixel(right, bottom).0[1] > 200, "{format:?}");
        }
    }

    #[test]
    fn files_without_a_preview_say_so() {
        // Only sensor data, stored as lossless JPEG.
        assert!(matches!(
            find(&dng(false), RawFormat::Dng),
            Err(Error::NoPreview)
        ));
        let mut file = Builder::new(b"II*\0");
        let fields = vec![file.short(tag::ORIENTATION, 1)];
        let first = file.directory(fields, 0);
        assert!(matches!(
            find(&file.finish(first), RawFormat::Nef),
            Err(Error::NoPreview)
        ));
        // Not TIFF at all.
        assert!(matches!(
            find(b"not a raw file", RawFormat::Nef),
            Err(Error::Decode(_))
        ));
        assert!(matches!(
            find(b"FUJIFILM", RawFormat::Raf),
            Err(Error::Decode(_))
        ));
        assert!(matches!(find(b"", RawFormat::Cr3), Err(Error::NoPreview)));
    }

    #[test]
    fn dngs_are_told_apart_from_tiffs() {
        assert!(is_dng(&dng(true)));
        assert!(!is_dng(&nef()));
        assert!(!is_dng(b"II*\0"));
        assert!(!is_dng(&[]));
    }

    #[test]
    fn loops_and_impossible_offsets_end() {
        // IFD0 whose next directory, SubIFD, and EXIF IFD are itself.
        let mut file = Builder::new(b"II*\0");
        let mut fields: Vec<Field> = file.jpeg_fields(&jpeg(20, 10)).into();
        fields.push(file.long(tag::SUB_IFDS, 0));
        fields.push(file.long(tag::EXIF_IFD, 0));
        let at = file.directory(fields, 0);
        let itself = file.u32(at);
        let entries = at as usize + 2;
        for value in [entries + 12 * 2 + 8, entries + 12 * 3 + 8, entries + 12 * 4] {
            file.bytes[value..value + 4].copy_from_slice(&itself);
        }
        assert_eq!(found(&file.finish(at), RawFormat::Nef).0, 20);

        // Offsets and lengths past the end of the file, and overflowing.
        let mut file = Builder::new(b"II*\0");
        let fields = vec![
            file.long(tag::JPEG_INTERCHANGE_FORMAT, 10_000),
            file.long(tag::JPEG_INTERCHANGE_FORMAT_LENGTH, 100),
            file.short(tag::COMPRESSION, 6),
            file.long(tag::STRIP_OFFSETS, u32::MAX),
            file.long(tag::STRIP_BYTE_COUNTS, u32::MAX),
            file.longs(tag::SUB_IFDS, &[u32::MAX, 3, 0]),
            file.long(tag::EXIF_IFD, u32::MAX - 1),
            Field {
                tag: tag::JPG_FROM_RAW,
                kind: 7,
                count: u32::MAX,
                data: file.u32(u32::MAX - 8).to_vec(),
            },
        ];
        let first = file.directory(fields, u32::MAX);
        assert!(matches!(
            find(&file.finish(first), RawFormat::Nef),
            Err(Error::NoPreview)
        ));

        // A directory that claims more entries than the file holds.
        let mut file = Builder::new(b"II*\0");
        let first = file.blob(&[0xFF, 0xFF, 0, 0]);
        assert!(matches!(
            find(&file.finish(first), RawFormat::Nef),
            Err(Error::NoPreview)
        ));
    }

    #[test]
    fn cut_files_never_panic() {
        for (data, format) in samples() {
            for length in 0..data.len() {
                let mut cursor = Cursor::new(&data[..length]);
                if let Ok(preview) = find_preview(&mut cursor, format) {
                    // Whatever it found lies inside what is left.
                    assert!(preview.offset + preview.length <= length as u64);
                    read_preview(&mut cursor, &preview).unwrap();
                }
            }
        }
    }

    #[test]
    fn damaged_files_never_panic() {
        // A fixed xorshift sequence, so failures reproduce.
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for (data, format) in samples() {
            for _ in 0..300 {
                let mut damaged = data.clone();
                for _ in 0..1 + next() % 8 {
                    let at = (next() % damaged.len() as u64) as usize;
                    damaged[at] = next() as u8;
                }
                let mut cursor = Cursor::new(damaged.as_slice());
                if let Ok(preview) = find_preview(&mut cursor, format) {
                    let jpeg = read_preview(&mut cursor, &preview).unwrap();
                    let _ = image::load_from_memory(&jpeg);
                }
                let _ = exif(&mut Cursor::new(damaged.as_slice()), format);
            }
        }
    }

    fn samples() -> Vec<(Vec<u8>, RawFormat)> {
        vec![
            (nef(), RawFormat::Nef),
            (cr2(), RawFormat::Cr2),
            (dng(true), RawFormat::Dng),
            (pef(), RawFormat::Pef),
            (arw(), RawFormat::Arw),
            (srw(), RawFormat::Srw),
            (rw2(), RawFormat::Rw2),
            (orf(), RawFormat::Orf),
            (raf(), RawFormat::Raf),
            (cr3(), RawFormat::Cr3),
        ]
    }

    fn exif_of(data: &[u8], format: RawFormat) -> exif::Exif {
        let tiff = exif(&mut Cursor::new(data), format).unwrap().unwrap();
        exif::Reader::new().read_raw(tiff).unwrap()
    }

    #[test]
    fn exif_keeps_what_describes_the_picture() {
        use exif::{In, Tag};

        let text = |exif: &exif::Exif, tag| {
            exif.get_field(tag, In::PRIMARY)
                .map(|field| field.display_value().to_string())
        };
        let olympus = exif_of(&orf(), RawFormat::Orf);
        assert_eq!(
            text(&olympus, Tag::Make).as_deref(),
            Some("\"OLYMPUS IMAGING CORP.\"")
        );
        assert_eq!(text(&olympus, Tag::ExposureTime).as_deref(), Some("1/250"));
        // Neither the maker note nor where the RAW keeps its data.
        for tag in [Tag::MakerNote, Tag::StripOffsets, Tag::Compression] {
            assert_eq!(text(&olympus, tag), None, "{tag}");
        }

        // A CR3's IFD0 and EXIF IFD come from separate boxes.
        let canon = exif_of(&cr3(), RawFormat::Cr3);
        assert_eq!(text(&canon, Tag::Make).as_deref(), Some("\"Canon\""));
        assert_eq!(
            text(&canon, Tag::Orientation).as_deref(),
            Some("row 0 at bottom and column 0 at right")
        );
        assert_eq!(text(&canon, Tag::ExposureTime).as_deref(), Some("1/125"));

        // A RAF's comes from its JPEG.
        let fuji = exif_of(&raf(), RawFormat::Raf);
        assert!(text(&fuji, Tag::Orientation).is_some());

        // Nothing to keep.
        assert_eq!(
            exif(&mut Cursor::new(dng(true)), RawFormat::Dng).unwrap(),
            None
        );
    }

    #[test]
    fn read_preview_rejects_oversized_preview_without_allocating() {
        let preview = Preview {
            offset: 0,
            length: MAX_PREVIEW_BYTES + 1,
            width: 100,
            height: 100,
            orientation: Orientation::NoTransforms,
            icc_profile: false,
        };
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert!(matches!(
            read_preview(&mut empty, &preview),
            Err(Error::Decode(_))
        ));
    }
}
