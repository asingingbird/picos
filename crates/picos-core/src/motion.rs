//! Live Photo (Apple `.heic`/`.jpg` + companion `.mov`) and Motion Photo
//! (Android embedded MP4 in `.jpg`/`.heic`) detection, range reading, and
//! video extraction.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::ImageFormat;
use crate::avif::{be_u16, be_u32, boxes, find};

/// Maximum motion video size picos will serve or extract (64 MiB).
pub const MAX_MOTION_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum XMP packet size inspected when looking for Motion Photo metadata.
const MAX_XMP_BYTES: usize = 256 * 1024;

/// Maximum `moov` atom size inspected in a companion `.mov`.
const MAX_MOOV_BYTES: usize = 4 * 1024 * 1024;

/// Maximum duration (in seconds) for a companion `.mov` without Apple Live
/// Photo metadata to still pair with a same-stem still photo.
const MAX_UNMARKED_SIDECAR_SECS: f64 = 15.0;

/// Kind of motion video attached to a still photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MotionKind {
    /// Apple Live Photo paired with a companion `.mov`.
    LivePhoto,
    /// Android Motion Photo with an embedded MP4 clip.
    MotionPhoto,
}

/// Where a Live Photo or Motion Photo's video bytes live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MotionSource {
    /// Companion QuickTime video next to the still photo.
    Sidecar {
        path: PathBuf,
        mime_type: &'static str,
        size: u64,
    },
    /// Video embedded inside the still image file at `[offset .. offset + length]`.
    Embedded {
        offset: u64,
        length: u64,
        mime_type: &'static str,
    },
}

impl MotionSource {
    pub fn kind(&self) -> MotionKind {
        match self {
            Self::Sidecar { .. } => MotionKind::LivePhoto,
            Self::Embedded { .. } => MotionKind::MotionPhoto,
        }
    }

    pub fn mime_type(&self) -> &'static str {
        match self {
            Self::Sidecar { mime_type, .. } | Self::Embedded { mime_type, .. } => mime_type,
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Sidecar { size, .. } => *size,
            Self::Embedded { length, .. } => *length,
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Sidecar { .. } => "mov",
            Self::Embedded { mime_type, .. } if *mime_type == "video/quicktime" => "mov",
            Self::Embedded { .. } => "mp4",
        }
    }

    /// Companion file path when this is a sidecar Live Photo; `None` for
    /// embedded Motion Photos (whose bytes live inside the still image).
    pub fn sidecar_path(&self) -> Option<&Path> {
        match self {
            Self::Sidecar { path, .. } => Some(path),
            Self::Embedded { .. } => None,
        }
    }

    /// Reads `len` bytes starting at `start` within the video clip.
    pub fn read_range(&self, still_path: &Path, start: u64, len: u64) -> io::Result<Vec<u8>> {
        let total = self.size();
        let end = start
            .checked_add(len)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range overflow"))?;
        if end > total {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "range past end of motion video",
            ));
        }
        let (path, base_offset) = match self {
            Self::Sidecar { path, .. } => (path.as_path(), 0),
            Self::Embedded { offset, .. } => (still_path, *offset),
        };
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(base_offset.saturating_add(start)))?;
        let capacity = usize::try_from(len)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "range too large"))?;
        let mut buf = Vec::new();
        buf.try_reserve_exact(capacity)
            .map_err(|_| io::Error::new(io::ErrorKind::OutOfMemory, "range too large"))?;
        file.take(len).read_to_end(&mut buf)?;
        if buf.len() as u64 != len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "motion video truncated while reading",
            ));
        }
        Ok(buf)
    }

    /// Streams the complete video clip into `dest`.
    pub fn write_to(&self, still_path: &Path, dest: &mut impl Write) -> io::Result<()> {
        let (path, base_offset, length) = match self {
            Self::Sidecar { path, size, .. } => (path.as_path(), 0, *size),
            Self::Embedded { offset, length, .. } => (still_path, *offset, *length),
        };
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(base_offset))?;
        let mut limited = file.take(length);
        let copied = io::copy(&mut limited, dest)?;
        if copied != length {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "motion video truncated while exporting",
            ));
        }
        Ok(())
    }
}

/// Detects whether `path` (already probed as `format`) is an Android Motion
/// Photo or an Apple Live Photo with a companion `.mov`.
pub fn detect(path: &Path, format: ImageFormat) -> Option<MotionSource> {
    detect_with_allow(path, format, |_| true)
}

/// Like [`detect`], consulting `allow_sidecar` before opening or probing any
/// companion `.mov` file so callers can enforce access boundaries (e.g. `PathGrants`).
pub fn detect_with_allow(
    path: &Path,
    format: ImageFormat,
    allow_sidecar: impl Fn(&Path) -> bool,
) -> Option<MotionSource> {
    if !matches!(format, ImageFormat::Jpeg | ImageFormat::Heif) {
        return None;
    }
    if let Some(embedded) = detect_embedded(path, format) {
        return Some(embedded);
    }
    detect_sidecar(path, format, allow_sidecar)
}

fn detect_embedded(path: &Path, format: ImageFormat) -> Option<MotionSource> {
    let mut file = File::open(path).ok()?;
    let file_size = file.metadata().ok()?.len();
    if file_size < 32 {
        return None;
    }

    let xmp = match format {
        ImageFormat::Jpeg => read_jpeg_xmp(&mut file),
        ImageFormat::Heif => read_heif_xmp(&mut file, file_size),
        _ => None,
    };

    if let Some(xmp) = xmp
        && let Some(parsed) = parse_motion_xmp(&xmp)
    {
        for offset in candidate_offsets(file_size, parsed.length, parsed.padding, parsed.trailing) {
            let length = parsed.length;
            if length > 8
                && length <= MAX_MOTION_BYTES
                && offset
                    .checked_add(length)
                    .is_some_and(|end| end <= file_size)
                && has_ftyp_at(&mut file, offset)
            {
                return Some(MotionSource::Embedded {
                    offset,
                    length,
                    mime_type: parsed.mime_type,
                });
            }
        }
    }

    if format == ImageFormat::Jpeg
        && let Some((offset, length)) = detect_samsung_seft(&mut file, file_size)
        && length > 8
        && length <= MAX_MOTION_BYTES
        && has_ftyp_at(&mut file, offset)
    {
        return Some(MotionSource::Embedded {
            offset,
            length,
            mime_type: "video/mp4",
        });
    }

    None
}

fn candidate_offsets(
    file_size: u64,
    length: u64,
    padding: u64,
    trailing: u64,
) -> impl Iterator<Item = u64> {
    let with_trailing = length
        .checked_add(trailing)
        .and_then(|total| file_size.checked_sub(total));
    let with_padding_and_trailing = (padding > 0)
        .then(|| {
            length
                .checked_add(padding)
                .and_then(|t| t.checked_add(trailing))
                .and_then(|total| file_size.checked_sub(total))
        })
        .flatten();
    let legacy = (trailing > 0)
        .then(|| file_size.checked_sub(length))
        .flatten();
    let legacy_pad = (trailing > 0 && padding > 0)
        .then(|| {
            length
                .checked_add(padding)
                .and_then(|total| file_size.checked_sub(total))
        })
        .flatten();
    with_trailing
        .into_iter()
        .chain(with_padding_and_trailing)
        .chain(legacy)
        .chain(legacy_pad)
}

fn has_ftyp_at(file: &mut File, offset: u64) -> bool {
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    if file.read_exact(&mut head).is_err() {
        return false;
    }
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    (size == 1 || size >= 12) && &head[4..8] == b"ftyp"
}

/// Extracts the primary XMP XML string from a JPEG's APP1 segments before SOS.
fn read_jpeg_xmp(file: &mut File) -> Option<String> {
    const XMP_PREFIX: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

    file.seek(SeekFrom::Start(0)).ok()?;
    let mut reader = BufReader::new(file);
    let mut soi = [0u8; 2];
    reader.read_exact(&mut soi).ok()?;
    if soi != [0xFF, 0xD8] {
        return None;
    }

    loop {
        let mut byte = [0u8; 1];
        // Advance to next marker prefix 0xFF.
        loop {
            if reader.read_exact(&mut byte).is_err() {
                return None;
            }
            if byte[0] == 0xFF {
                break;
            }
        }
        // Skip fill 0xFF bytes.
        let marker = loop {
            if reader.read_exact(&mut byte).is_err() {
                return None;
            }
            if byte[0] != 0xFF {
                break byte[0];
            }
        };
        // Stop at SOS, EOI, or stuffed zero.
        if marker == 0xDA || marker == 0xD9 || marker == 0x00 {
            return None;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        let mut len_bytes = [0u8; 2];
        reader.read_exact(&mut len_bytes).ok()?;
        let seg_len = u16::from_be_bytes(len_bytes) as usize;
        if seg_len < 2 {
            return None;
        }
        let payload_len = seg_len - 2;
        if marker == 0xE1 && payload_len > XMP_PREFIX.len() && payload_len <= MAX_XMP_BYTES {
            let mut payload = vec![0u8; payload_len];
            reader.read_exact(&mut payload).ok()?;
            if let Some(rest) = payload.strip_prefix(XMP_PREFIX)
                && let Ok(text) = std::str::from_utf8(rest)
            {
                return Some(text.to_owned());
            }
        } else {
            reader.seek_relative(payload_len as i64).ok()?;
        }
    }
}

/// Extracts an XMP (`application/rdf+xml`) item from a HEIF file's `meta` box.
fn read_heif_xmp(file: &mut File, file_size: u64) -> Option<String> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let meta = read_top_box(file, file_size, b"meta", MAX_MOOV_BYTES)?;
    let meta_body = meta.get(4..)?;
    let xmp_id = find_heif_xmp_item_id(meta_body)?;
    let (offset, length) = find_heif_item_extent(meta_body, xmp_id)?;
    let len = usize::try_from(length).ok()?;
    if len == 0 || len > MAX_XMP_BYTES || offset.checked_add(length)? > file_size {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn find_heif_xmp_item_id(meta_body: &[u8]) -> Option<u32> {
    let iinf = find(meta_body, b"iinf")?;
    let entries = iinf.get(if *iinf.first()? == 0 { 6 } else { 8 }..)?;
    for entry in boxes(entries).filter(|b| b.kind == *b"infe") {
        let body = entry.body;
        let (id, item_type, rest) = match *body.first()? {
            2 => (
                u32::from(be_u16(body, 4)?),
                body.get(8..12)?,
                body.get(12..)?,
            ),
            3 => (be_u32(body, 4)?, body.get(10..14)?, body.get(14..)?),
            _ => continue,
        };
        if item_type != b"mime" {
            continue;
        }
        // After item_type: item_name\0, then content_type\0.
        let mut parts = rest.split(|&b| b == 0);
        let _name = parts.next();
        let content_type = parts.next().unwrap_or_default();
        if content_type.eq_ignore_ascii_case(b"application/rdf+xml") {
            return Some(id);
        }
    }
    None
}

fn find_heif_item_extent(meta_body: &[u8], target_id: u32) -> Option<(u64, u64)> {
    let iloc = find(meta_body, b"iloc")?;
    let version = *iloc.first()?;
    if iloc.len() < 8 {
        return None;
    }
    let offset_size = usize::from(iloc[4] >> 4);
    let length_size = usize::from(iloc[4] & 0x0F);
    let base_offset_size = usize::from(iloc[5] >> 4);
    let index_size = if version == 1 || version == 2 {
        usize::from(iloc[5] & 0x0F)
    } else {
        0
    };
    let (item_count, mut pos) = if version < 2 {
        (u32::from(be_u16(iloc, 6)?), 8)
    } else {
        (be_u32(iloc, 6)?, 10)
    };
    for _ in 0..item_count {
        if pos >= iloc.len() {
            return None;
        }
        let item_id = if version < 2 {
            let id = u32::from(be_u16(iloc, pos)?);
            pos += 2;
            id
        } else {
            let id = be_u32(iloc, pos)?;
            pos += 4;
            id
        };
        let construction_method = if version == 1 || version == 2 {
            let method = be_u16(iloc, pos)? & 0x000F;
            pos += 2;
            method
        } else {
            0
        };
        let data_ref_index = be_u16(iloc, pos)?;
        pos += 2;
        let base_offset = read_be_sized(iloc, &mut pos, base_offset_size)?;
        let extent_count = be_u16(iloc, pos)?;
        pos += 2;
        if offset_size == 0 && length_size == 0 && index_size == 0 && extent_count > 1 {
            return None;
        }
        for extent_idx in 0..extent_count {
            let _index = read_be_sized(iloc, &mut pos, index_size)?;
            let extent_offset = read_be_sized(iloc, &mut pos, offset_size)?;
            let extent_length = read_be_sized(iloc, &mut pos, length_size)?;
            if item_id == target_id
                && extent_idx == 0
                && extent_count == 1
                && construction_method == 0
                && data_ref_index == 0
            {
                return Some((base_offset.checked_add(extent_offset)?, extent_length));
            }
        }
    }
    None
}

fn read_be_sized(bytes: &[u8], pos: &mut usize, size: usize) -> Option<u64> {
    let value = match size {
        0 => 0,
        2 => u64::from(be_u16(bytes, *pos)?),
        4 => u64::from(be_u32(bytes, *pos)?),
        8 => u64::from_be_bytes(bytes.get(*pos..*pos + 8)?.try_into().ok()?),
        _ => return None,
    };
    *pos += size;
    Some(value)
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedMotionXmp {
    length: u64,
    padding: u64,
    trailing: u64,
    mime_type: &'static str,
}

/// Parses Google / Android Motion Photo 1.0 (`Container:Directory`) or legacy
/// MicroVideo (`GCamera:MicroVideoOffset`) fields from an XMP packet.
fn parse_motion_xmp(xmp: &str) -> Option<ParsedMotionXmp> {
    let is_motion_photo = xmp_field(xmp, "MotionPhoto").is_some_and(|v| v == "1");
    if is_motion_photo && let Some(item) = parse_container_video_item(xmp) {
        return Some(item);
    }

    let is_micro_video = xmp_field(xmp, "MicroVideo").is_some_and(|v| v == "1");
    if is_micro_video
        && let Some(length) = xmp_field(xmp, "MicroVideoOffset").and_then(|v| v.parse::<u64>().ok())
    {
        return Some(ParsedMotionXmp {
            length,
            padding: 0,
            trailing: 0,
            mime_type: "video/mp4",
        });
    }

    None
}

fn parse_container_video_item(xmp: &str) -> Option<ParsedMotionXmp> {
    // Motion Photo 1.0 lists items inside `<rdf:li ...>...</rdf:li>` or self-closing
    // `<rdf:li .../>` / `<Container:Item .../>` blocks. Collect every item so we
    // also account for trailing items (e.g. Android 14+ Ultra HDR `GainMap`).
    struct DirItem {
        mime: String,
        length: u64,
        padding: u64,
    }
    let mut items: Vec<DirItem> = Vec::new();
    let mut rest = xmp;
    while let Some(idx) = find_next_item_start(rest) {
        let after = &rest[idx..];
        let end = if let Some(gt) = after.find('>') {
            let is_self_closing = gt > 0 && after.as_bytes()[gt - 1] == b'/';
            if is_self_closing {
                gt + 1
            } else {
                after
                    .find("</rdf:li>")
                    .map(|i| i + "</rdf:li>".len())
                    .or_else(|| {
                        after
                            .find("</Container:Item>")
                            .map(|i| i + "</Container:Item>".len())
                    })
                    .or_else(|| after.find("/>").map(|i| i + 2))
                    .unwrap_or(gt + 1)
            }
        } else {
            after.len()
        };
        let block = &after[..end];
        if let Some(mime) = xmp_field(block, "Mime") {
            let length = xmp_field(block, "Length")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let padding = xmp_field(block, "Padding")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            items.push(DirItem {
                mime: mime.to_owned(),
                length,
                padding,
            });
        }
        let advance = end.max(1);
        rest = &after[advance..];
    }

    let video_idx = items.iter().position(|item| {
        item.length > 0
            && (item.mime.eq_ignore_ascii_case("video/mp4")
                || item.mime.eq_ignore_ascii_case("video/quicktime"))
    })?;
    let video = &items[video_idx];
    let trailing = items[video_idx + 1..].iter().fold(0u64, |acc, item| {
        acc.saturating_add(item.length).saturating_add(item.padding)
    });
    let mime_type = if video.mime.eq_ignore_ascii_case("video/quicktime") {
        "video/quicktime"
    } else {
        "video/mp4"
    };
    Some(ParsedMotionXmp {
        length: video.length,
        padding: video.padding,
        trailing,
        mime_type,
    })
}

fn find_next_item_start(text: &str) -> Option<usize> {
    let a = text.find("<rdf:li");
    let b = text.find(":Item");
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (a, b) => a.or(b),
    }
}

/// Finds an XML attribute `...:Name="value"` or element `<...:Name>value</...:Name>`.
fn xmp_field<'a>(xml: &'a str, local_name: &str) -> Option<&'a str> {
    let mut search = xml;
    while let Some(pos) = search.find(local_name) {
        let before = pos
            .checked_sub(1)
            .and_then(|i| search.as_bytes().get(i))
            .copied();
        let after = &search[pos + local_name.len()..];
        if matches!(
            before,
            Some(b':') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            let trimmed = after.trim_start();
            if let Some(rest) = trimmed.strip_prefix('=') {
                let rest = rest.trim_start();
                if let Some(quote) = rest.as_bytes().first().copied()
                    && (quote == b'"' || quote == b'\'')
                    && let Some(end) = rest[1..].find(quote as char)
                {
                    return Some(rest[1..1 + end].trim());
                }
            }
            if let Some(rest) = after.strip_prefix('>')
                && let Some(end) = rest.find('<')
            {
                let val = rest[..end].trim();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
        search = &search[pos + local_name.len()..];
    }
    None
}

/// Parses Samsung's SEFT trailer (last 4 bytes == `b"SEFT"`) for the
/// `MotionPhoto_Data` block (block type `0x0A30`).
fn detect_samsung_seft(file: &mut File, file_size: u64) -> Option<(u64, u64)> {
    if file_size < 16 {
        return None;
    }
    file.seek(SeekFrom::End(-8)).ok()?;
    let mut tail = [0u8; 8];
    file.read_exact(&mut tail).ok()?;
    if &tail[4..8] != b"SEFT" {
        return None;
    }
    let dir_size = u64::from(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]));
    let sefh_pos = file_size.checked_sub(8)?.checked_sub(dir_size)?;
    if !(12..=256 * 1024).contains(&dir_size) {
        return None;
    }
    file.seek(SeekFrom::Start(sefh_pos)).ok()?;
    let mut dir = vec![0u8; usize::try_from(dir_size).ok()?];
    file.read_exact(&mut dir).ok()?;
    if !dir.starts_with(b"SEFH") {
        return None;
    }
    let count = u32::from_le_bytes([dir[8], dir[9], dir[10], dir[11]]) as usize;
    let mut pos = 12;
    for _ in 0..count {
        if pos + 12 > dir.len() {
            break;
        }
        let block_type = u16::from_le_bytes([dir[pos + 2], dir[pos + 3]]);
        let offset_before_sefh = u64::from(u32::from_le_bytes([
            dir[pos + 4],
            dir[pos + 5],
            dir[pos + 6],
            dir[pos + 7],
        ]));
        let block_len = u64::from(u32::from_le_bytes([
            dir[pos + 8],
            dir[pos + 9],
            dir[pos + 10],
            dir[pos + 11],
        ]));
        pos += 12;
        if block_type != 0x0A30 {
            continue;
        }
        let block_start = sefh_pos.checked_sub(offset_before_sefh)?;
        // Block layout: [2 padding][2 type][4 name_len][name bytes][video payload].
        if block_len < 16 || block_start.checked_add(block_len)? > sefh_pos {
            continue;
        }
        file.seek(SeekFrom::Start(block_start)).ok()?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header).ok()?;
        let name_len = u64::from(u32::from_le_bytes([
            header[4], header[5], header[6], header[7],
        ]));
        if name_len > 64 {
            continue;
        }
        let mut name = vec![0u8; usize::try_from(name_len).ok()?];
        file.read_exact(&mut name).ok()?;
        if name == b"MotionPhoto_Data" {
            let header_total = 8u64.checked_add(name_len)?;
            let video_offset = block_start.checked_add(header_total)?;
            let video_len = block_len.checked_sub(header_total)?;
            return Some((video_offset, video_len));
        }
    }
    None
}

/// Returns `true` when `mov_path` is a valid Live Photo companion for `still_path`.
pub(crate) fn is_paired_sidecar(
    mov_path: &Path,
    still_path: &Path,
    still_format: ImageFormat,
) -> bool {
    check_sidecar_pair(mov_path, still_path, still_format).is_some()
}

/// Looks for a companion Apple Live Photo `.MOV` / `.mov` next to `still_path`.
fn detect_sidecar(
    still_path: &Path,
    format: ImageFormat,
    allow_sidecar: impl Fn(&Path) -> bool,
) -> Option<MotionSource> {
    let candidate = find_sidecar_mov(still_path)?;
    if !allow_sidecar(&candidate) {
        return None;
    }
    check_sidecar_pair(&candidate, still_path, format)
}

fn check_sidecar_pair(
    candidate: &Path,
    still_path: &Path,
    format: ImageFormat,
) -> Option<MotionSource> {
    let meta = fs::metadata(candidate).ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    if !(16..=MAX_MOTION_BYTES).contains(&size) {
        return None;
    }

    let mut file = File::open(candidate).ok()?;
    if !is_quicktime_or_mp4(&mut file) {
        return None;
    }

    let mov_info = inspect_mov(&mut file, size)?;
    if let Some(mov_id) = mov_info.content_id.as_deref() {
        // If the still image also records an Apple MakerNote content ID, require a match.
        if let Some(still_id) = read_apple_content_id(still_path, format)
            && !still_id.eq_ignore_ascii_case(mov_id)
        {
            return None;
        }
        return Some(MotionSource::Sidecar {
            path: candidate.to_path_buf(),
            mime_type: "video/quicktime",
            size,
        });
    }

    if mov_info.has_still_image_time
        || mov_info
            .duration_secs
            .is_some_and(|secs| secs > 0.0 && secs <= MAX_UNMARKED_SIDECAR_SECS)
    {
        return Some(MotionSource::Sidecar {
            path: candidate.to_path_buf(),
            mime_type: "video/quicktime",
            size,
        });
    }

    None
}

fn find_sidecar_mov(still_path: &Path) -> Option<PathBuf> {
    let stem = still_path.file_stem()?.to_str()?;
    let stem_lower = stem.to_ascii_lowercase();
    let dir = match still_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut exact_match: Option<PathBuf> = None;
    let mut folded_match: Option<PathBuf> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path == still_path {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("mov") {
            continue;
        }
        let Some(cand_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        if cand_stem == stem {
            exact_match = Some(path);
            break;
        }
        if folded_match.is_none() && cand_stem.to_ascii_lowercase() == stem_lower {
            folded_match = Some(path);
        }
    }
    exact_match.or(folded_match)
}

fn is_quicktime_or_mp4(file: &mut File) -> bool {
    if file.seek(SeekFrom::Start(0)).is_err() {
        return false;
    }
    let mut head = [0u8; 16];
    if file.read_exact(&mut head).is_err() {
        return false;
    }
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if (size != 1 && size < 16) || &head[4..8] != b"ftyp" {
        return false;
    }
    let brand = &head[8..12];
    matches!(
        brand,
        b"qt  " | b"mp41" | b"mp42" | b"isom" | b"iso2" | b"iso5" | b"M4V " | b"avc1"
    )
}

struct MovInfo {
    content_id: Option<String>,
    has_still_image_time: bool,
    duration_secs: Option<f64>,
}

fn inspect_mov(file: &mut File, file_size: u64) -> Option<MovInfo> {
    let moov = read_top_box(file, file_size, b"moov", MAX_MOOV_BYTES)?;
    let duration_secs = find(&moov, b"mvhd").and_then(parse_mvhd_duration);
    let (content_id, has_still_image_time) = find(&moov, b"meta")
        .map(parse_quicktime_meta)
        .unwrap_or((None, false));
    Some(MovInfo {
        content_id,
        has_still_image_time,
        duration_secs,
    })
}

/// Walks top-level ISO BMFF / QuickTime boxes and returns the body of the first
/// box matching `target_kind`, up to `max_bytes`.
fn read_top_box(
    file: &mut File,
    file_size: u64,
    target_kind: &[u8; 4],
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let mut pos = 0u64;
    while pos + 8 <= file_size {
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut hdr = [0u8; 8];
        file.read_exact(&mut hdr).ok()?;
        let raw_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
        let kind = &hdr[4..8];
        let (box_size, header_len) = match raw_size {
            0 => (file_size - pos, 8u64),
            1 => {
                let mut ext = [0u8; 8];
                file.read_exact(&mut ext).ok()?;
                (u64::from_be_bytes(ext), 16u64)
            }
            n => (u64::from(n), 8u64),
        };
        if box_size < header_len || pos.checked_add(box_size)? > file_size {
            return None;
        }
        let body_len = box_size - header_len;
        if kind == target_kind {
            let len = usize::try_from(body_len).ok()?;
            if len > max_bytes {
                return None;
            }
            let mut body = vec![0u8; len];
            file.read_exact(&mut body).ok()?;
            return Some(body);
        }
        pos += box_size;
    }
    None
}

fn parse_mvhd_duration(mvhd: &[u8]) -> Option<f64> {
    let version = *mvhd.first()?;
    let (timescale, duration) = match version {
        0 => (u64::from(be_u32(mvhd, 12)?), u64::from(be_u32(mvhd, 16)?)),
        1 => (
            u64::from(be_u32(mvhd, 20)?),
            u64::from_be_bytes(mvhd.get(24..32)?.try_into().ok()?),
        ),
        _ => return None,
    };
    (timescale > 0).then_some(duration as f64 / timescale as f64)
}

/// Parses QuickTime `moov/meta` (`keys` + `ilst`) for Apple Live Photo keys.
fn parse_quicktime_meta(meta: &[u8]) -> (Option<String>, bool) {
    // QuickTime `meta` may be a plain container (no version/flags) or a full box (4-byte header).
    let candidates = [meta, meta.get(4..).unwrap_or_default()];
    for body in candidates {
        let Some(keys_box) = find(body, b"keys") else {
            continue;
        };
        let keys = parse_quicktime_keys(keys_box);
        if keys.is_empty() {
            continue;
        }
        let has_still_time = keys
            .iter()
            .any(|k| k == "com.apple.quicktime.still-image-time");
        let content_id_index = keys
            .iter()
            .position(|k| k == "com.apple.quicktime.content.identifier")
            .map(|i| (i + 1) as u32);
        let content_id = content_id_index
            .and_then(|idx| find(body, b"ilst").and_then(|ilst| parse_ilst_utf8(ilst, idx)));
        return (content_id, has_still_time);
    }
    (None, false)
}

fn parse_quicktime_keys(keys: &[u8]) -> Vec<String> {
    // Full box: 4 bytes version/flags, 4 bytes entry_count, then [4 len][4 namespace][key bytes].
    let Some(count) = be_u32(keys, 4) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pos = 8usize;
    for _ in 0..count.min(256) {
        let Some(entry_size) = be_u32(keys, pos).map(|n| n as usize) else {
            break;
        };
        if entry_size < 8 || pos + entry_size > keys.len() {
            break;
        }
        let name = std::str::from_utf8(&keys[pos + 8..pos + entry_size])
            .unwrap_or_default()
            .to_owned();
        out.push(name);
        pos += entry_size;
    }
    out
}

fn parse_ilst_utf8(ilst: &[u8], target_index: u32) -> Option<String> {
    for item in boxes(ilst) {
        if u32::from_be_bytes(item.kind) != target_index {
            continue;
        }
        let data = find(item.body, b"data")?;
        // `data` atom: 4-byte type indicator, 4-byte locale, then UTF-8 payload.
        let payload = data.get(8..)?;
        let text = std::str::from_utf8(payload)
            .ok()?
            .trim_end_matches('\0')
            .trim();
        if !text.is_empty() {
            return Some(text.to_owned());
        }
    }
    None
}

/// Reads Apple's Live Photo content identifier (MakerNote tag `0x0011`) from
/// the still image's EXIF, when present.
fn read_apple_content_id(path: &Path, format: ImageFormat) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif = match format {
        ImageFormat::Jpeg | ImageFormat::Heif => {
            exif::Reader::new().read_from_container(&mut reader).ok()?
        }
        _ => return None,
    };
    let field = exif.get_field(exif::Tag::MakerNote, exif::In::PRIMARY)?;
    let bytes = match &field.value {
        exif::Value::Undefined(bytes, _) => bytes.as_slice(),
        _ => return None,
    };
    parse_apple_makernote_content_id(bytes)
}

/// Parses Apple's MakerNote IFD (`b"Apple iOS\0\0\x01MM"` or `"II"`) for tag `0x0011`.
fn parse_apple_makernote_content_id(data: &[u8]) -> Option<String> {
    if !data.starts_with(b"Apple iOS\0") || data.len() < 16 {
        return None;
    }
    let big_endian = match &data[12..14] {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |offset: usize| -> Option<u16> {
        let slice: [u8; 2] = data.get(offset..offset + 2)?.try_into().ok()?;
        Some(if big_endian {
            u16::from_be_bytes(slice)
        } else {
            u16::from_le_bytes(slice)
        })
    };
    let u32_at = |offset: usize| -> Option<u32> {
        let slice: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(slice)
        } else {
            u32::from_le_bytes(slice)
        })
    };

    let count = usize::from(u16_at(14)?);
    let mut pos = 16;
    for _ in 0..count.min(256) {
        if pos + 12 > data.len() {
            break;
        }
        let tag = u16_at(pos)?;
        let kind = u16_at(pos + 2)?;
        let value_count = usize::try_from(u32_at(pos + 4)?).ok()?;
        if tag == 0x0011 && kind == 2 && value_count > 1 && value_count <= 128 {
            let slice = if value_count <= 4 {
                data.get(pos + 8..pos + 8 + value_count)?
            } else {
                let offset = usize::try_from(u32_at(pos + 8)?).ok()?;
                data.get(offset..offset + value_count)?
            };
            let text = std::str::from_utf8(slice)
                .ok()?
                .trim_end_matches('\0')
                .trim();
            if !text.is_empty() {
                return Some(text.to_owned());
            }
        }
        pos += 12;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::tests::{jpeg_bytes, with_exif};

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let len = u32::try_from(body.len() + 8).unwrap();
        let mut out = len.to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn with_xmp(jpeg: &[u8], xmp: &str) -> Vec<u8> {
        let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
        payload.extend_from_slice(xmp.as_bytes());
        let len = u16::try_from(payload.len() + 2).unwrap();
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&payload);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn fake_mp4(duration_secs: u32, content_id: Option<&str>, still_time: bool) -> Vec<u8> {
        let ftyp = atom(b"ftyp", b"qt  \0\0\0\0qt  ");
        let mut mvhd_body = vec![0u8; 20];
        mvhd_body[12..16].copy_from_slice(&1000u32.to_be_bytes()); // timescale
        mvhd_body[16..20].copy_from_slice(&(duration_secs * 1000).to_be_bytes());
        let mvhd = atom(b"mvhd", &mvhd_body);

        let mut moov_body = mvhd;
        if content_id.is_some() || still_time {
            let mut key_names: Vec<&str> = Vec::new();
            if content_id.is_some() {
                key_names.push("com.apple.quicktime.content.identifier");
            }
            if still_time {
                key_names.push("com.apple.quicktime.still-image-time");
            }
            let mut keys_body = vec![0u8; 4]; // version/flags
            keys_body.extend_from_slice(&(key_names.len() as u32).to_be_bytes());
            for name in &key_names {
                let entry_len = u32::try_from(8 + name.len()).unwrap();
                keys_body.extend_from_slice(&entry_len.to_be_bytes());
                keys_body.extend_from_slice(b"mdta");
                keys_body.extend_from_slice(name.as_bytes());
            }
            let mut ilst_body = Vec::new();
            if let Some(id) = content_id {
                let mut data_body = vec![0, 0, 0, 1, 0, 0, 0, 0];
                data_body.extend_from_slice(id.as_bytes());
                let item_body = atom(b"data", &data_body);
                ilst_body.extend_from_slice(&atom(&1u32.to_be_bytes(), &item_body));
            }
            let mut meta_body = atom(b"keys", &keys_body);
            meta_body.extend_from_slice(&atom(b"ilst", &ilst_body));
            moov_body.extend_from_slice(&atom(b"meta", &meta_body));
        }

        let moov = atom(b"moov", &moov_body);
        let mdat = atom(b"mdat", b"video-payload-bytes");
        [ftyp, mdat, moov].concat()
    }

    fn jpeg_with_apple_content_id(id: &str) -> Vec<u8> {
        let mut makernote = b"Apple iOS\0\0\x01MM".to_vec();
        makernote.extend_from_slice(&1u16.to_be_bytes()); // 1 entry
        makernote.extend_from_slice(&0x0011u16.to_be_bytes()); // ContentIdentifier
        makernote.extend_from_slice(&2u16.to_be_bytes()); // ASCII
        let value = format!("{id}\0");
        makernote.extend_from_slice(&(value.len() as u32).to_be_bytes());
        let value_offset = 16u32 + 12; // right after the IFD entry
        makernote.extend_from_slice(&value_offset.to_be_bytes());
        makernote.extend_from_slice(value.as_bytes());

        // Minimal EXIF TIFF with IFD0 -> ExifIFD -> MakerNote.
        let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
        // IFD0 at 8: 1 entry (ExifIFDPointer = 0x8769) -> offset 26
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x8769u16.to_be_bytes());
        tiff.extend_from_slice(&4u16.to_be_bytes()); // LONG
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&26u32.to_be_bytes());
        tiff.extend_from_slice(&0u32.to_be_bytes()); // next IFD
        // ExifIFD at 26: 1 entry (MakerNote = 0x927C) -> offset 44
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x927Cu16.to_be_bytes());
        tiff.extend_from_slice(&7u16.to_be_bytes()); // UNDEFINED
        tiff.extend_from_slice(&(makernote.len() as u32).to_be_bytes());
        tiff.extend_from_slice(&44u32.to_be_bytes());
        tiff.extend_from_slice(&0u32.to_be_bytes());
        assert_eq!(tiff.len(), 44);
        tiff.extend_from_slice(&makernote);

        with_exif(&jpeg_bytes(16, 12), &tiff)
    }

    #[test]
    fn detects_android_motion_photo_1_0_and_reads_range() {
        let dir = tempfile::tempdir().unwrap();
        let mp4 = fake_mp4(3, None, false);
        let xmp = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
                <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
                  <rdf:Description GCamera:MotionPhoto="1">
                    <Container:Directory>
                      <rdf:Seq>
                        <rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="image/jpeg" Item:Semantic="Primary"/></rdf:li>
                        <rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="{}"/></rdf:li>
                      </rdf:Seq>
                    </Container:Directory>
                  </rdf:Description>
                </rdf:RDF>
              </x:xmpmeta>"#,
            mp4.len()
        );
        let mut combined = with_xmp(&jpeg_bytes(16, 12), &xmp);
        let expected_offset = combined.len() as u64;
        combined.extend_from_slice(&mp4);

        let path = dir.path().join("PXL_0001.MP.jpg");
        fs::write(&path, &combined).unwrap();

        let source = detect(&path, ImageFormat::Jpeg).expect("should detect Motion Photo");
        assert_eq!(source.kind(), MotionKind::MotionPhoto);
        assert_eq!(source.mime_type(), "video/mp4");
        assert_eq!(source.size(), mp4.len() as u64);
        assert_eq!(
            source,
            MotionSource::Embedded {
                offset: expected_offset,
                length: mp4.len() as u64,
                mime_type: "video/mp4",
            }
        );

        let chunk = source.read_range(&path, 4, 8).unwrap();
        assert_eq!(chunk, &mp4[4..12]);

        let mut exported = Vec::new();
        source.write_to(&path, &mut exported).unwrap();
        assert_eq!(exported, mp4);
    }

    #[test]
    fn detects_legacy_android_microvideo() {
        let dir = tempfile::tempdir().unwrap();
        let mp4 = fake_mp4(2, None, false);
        let xmp = format!(
            r#"<rdf:Description GCamera:MicroVideo="1" GCamera:MicroVideoOffset="{}"/>"#,
            mp4.len()
        );
        let mut combined = with_xmp(&jpeg_bytes(16, 12), &xmp);
        combined.extend_from_slice(&mp4);
        let path = dir.path().join("MVIMG_0001.jpg");
        fs::write(&path, &combined).unwrap();

        let source = detect(&path, ImageFormat::Jpeg).expect("should detect MicroVideo");
        assert_eq!(source.kind(), MotionKind::MotionPhoto);
        assert_eq!(source.size(), mp4.len() as u64);
    }

    #[test]
    fn detects_apple_live_photo_sidecar_and_verifies_content_id() {
        let dir = tempfile::tempdir().unwrap();
        let still = dir.path().join("IMG_1234.JPG");
        let mov = dir.path().join("IMG_1234.MOV");
        let uuid = "12345678-ABCD-1234-ABCD-1234567890AB";
        fs::write(&still, jpeg_with_apple_content_id(uuid)).unwrap();
        let mov_bytes = fake_mp4(3, Some(uuid), true);
        fs::write(&mov, &mov_bytes).unwrap();

        let source = detect(&still, ImageFormat::Jpeg).expect("should pair matching Live Photo");
        assert_eq!(source.kind(), MotionKind::LivePhoto);
        assert_eq!(source.sidecar_path(), Some(mov.as_path()));
        assert_eq!(source.mime_type(), "video/quicktime");
        assert_eq!(source.size(), mov_bytes.len() as u64);

        // A mismatched Apple ContentIdentifier rejects pairing.
        fs::write(
            &mov,
            fake_mp4(3, Some("00000000-0000-0000-0000-000000000000"), true),
        )
        .unwrap();
        assert_eq!(detect(&still, ImageFormat::Jpeg), None);
    }

    #[test]
    fn rejects_long_unrelated_sidecar_mov_without_live_photo_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let still = dir.path().join("clip.jpg");
        let mov = dir.path().join("clip.mov");
        fs::write(&still, jpeg_bytes(16, 12)).unwrap();
        fs::write(&mov, fake_mp4(120, None, false)).unwrap();

        assert_eq!(detect(&still, ImageFormat::Jpeg), None);

        // Short unmarked QuickTime clip (e.g. stripped Live Photo) still pairs.
        fs::write(&mov, fake_mp4(3, None, false)).unwrap();
        let source = detect(&still, ImageFormat::Jpeg).expect("short clip should pair");
        assert_eq!(source.kind(), MotionKind::LivePhoto);
    }

    #[test]
    fn detects_samsung_seft_motion_photo() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = jpeg_bytes(16, 12);
        let mp4 = fake_mp4(3, None, false);

        let block_start = bytes.len();
        bytes.extend_from_slice(&[0, 0]); // padding
        bytes.extend_from_slice(&0x0A30u16.to_le_bytes());
        let name = b"MotionPhoto_Data";
        bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
        bytes.extend_from_slice(name);
        let video_offset = bytes.len() as u64;
        bytes.extend_from_slice(&mp4);
        let block_len = (bytes.len() - block_start) as u32;

        let sefh_pos = bytes.len();
        let offset_before_sefh = (sefh_pos - block_start) as u32;
        bytes.extend_from_slice(b"SEFH");
        bytes.extend_from_slice(&101u32.to_le_bytes()); // version
        bytes.extend_from_slice(&1u32.to_le_bytes()); // count
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&0x0A30u16.to_le_bytes());
        bytes.extend_from_slice(&offset_before_sefh.to_le_bytes());
        bytes.extend_from_slice(&block_len.to_le_bytes());
        let dir_size = (bytes.len() - sefh_pos) as u32;
        bytes.extend_from_slice(&dir_size.to_le_bytes());
        bytes.extend_from_slice(b"SEFT");

        let path = dir.path().join("20261229_120000.jpg");
        fs::write(&path, &bytes).unwrap();

        let source = detect(&path, ImageFormat::Jpeg).expect("should detect Samsung SEFT");
        assert_eq!(
            source,
            MotionSource::Embedded {
                offset: video_offset,
                length: mp4.len() as u64,
                mime_type: "video/mp4",
            }
        );
    }

    #[test]
    fn parses_self_closing_rdf_li_and_trailing_gainmap_in_motion_xmp() {
        let xmp = r#"
          <x:xmpmeta>
            <rdf:RDF>
              <rdf:Description GCamera:MotionPhoto="1">
                <Container:Directory>
                  <rdf:Seq>
                    <rdf:li Item:Mime="image/jpeg" Item:Semantic="Primary"/>
                    <rdf:li Item:Mime="video/mp4" Item:Semantic="MotionPhoto" Item:Length="5000" Item:Padding="16"/>
                    <rdf:li Item:Mime="image/jpeg" Item:Semantic="GainMap" Item:Length="1200"/>
                  </rdf:Seq>
                </Container:Directory>
                <dc:subject><rdf:Bag><rdf:li>tag</rdf:li></rdf:Bag></dc:subject>
              </rdf:Description>
            </rdf:RDF>
          </x:xmpmeta>
        "#;
        assert_eq!(
            parse_motion_xmp(xmp),
            Some(ParsedMotionXmp {
                length: 5000,
                padding: 16,
                trailing: 1200,
                mime_type: "video/mp4",
            })
        );
    }

    #[test]
    fn rejects_zero_width_iloc_extent_bomb() {
        // iloc v2, offset_size=0, length_size=0, base_offset_size=0, index_size=0,
        // item_count=1, item_id=1, construction_method=0, data_ref_index=0, extent_count=65535
        let mut iloc = vec![2, 0, 0, 0, 0, 0];
        iloc.extend_from_slice(&1u32.to_be_bytes());
        iloc.extend_from_slice(&1u32.to_be_bytes());
        iloc.extend_from_slice(&0u16.to_be_bytes());
        iloc.extend_from_slice(&0u16.to_be_bytes());
        iloc.extend_from_slice(&u16::MAX.to_be_bytes());

        let mut meta = Vec::new();
        meta.extend_from_slice(&((8 + iloc.len()) as u32).to_be_bytes());
        meta.extend_from_slice(b"iloc");
        meta.extend_from_slice(&iloc);

        assert_eq!(find_heif_item_extent(&meta, 1), None);
    }
}
