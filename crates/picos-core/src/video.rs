//! Video container probing for MP4, MOV, and WebM without decoding frames.
//!
//! Reads only container headers (`moov` for ISOBMFF, `Info` and `Tracks` for
//! WebM) and skips media payload boxes (`mdat`, `Cluster`) so opening large
//! videos is fast and bounded in memory.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;

use crate::avif::{be_u16, be_u32, boxes, find};
use crate::{Error, Result, VideoFormat};

/// Maximum `moov` box size read into memory (64 MiB).
pub(crate) const MAX_VIDEO_MOOV_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum EBML `Info` / `Tracks` element size read into memory (4 MiB).
const MAX_WEBM_HEADER_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum number of keyframe timestamps returned to the UI.
const MAX_UI_KEYFRAMES: usize = 2048;

/// Metadata about a video container returned in `ImageInfo::video`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub duration_secs: f64,
    pub fps: f64,
    pub frame_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<String>,
    pub has_audio: bool,
    pub editable: bool,
    pub keyframes: Vec<f64>,
}

/// Dimensions, EXIF-equivalent orientation, and container metadata of a video.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoProbe {
    pub width: u32,
    pub height: u32,
    pub orientation: u8,
    pub info: VideoInfo,
}

/// Describes a top-level ISO BMFF / QuickTime box located on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TopBox {
    pub kind: [u8; 4],
    pub offset: u64,
    pub header_len: u64,
    pub size: u64,
}

impl TopBox {
    pub(crate) fn body_offset(self) -> u64 {
        self.offset + self.header_len
    }

    pub(crate) fn body_len(self) -> u64 {
        self.size.saturating_sub(self.header_len)
    }
}

/// Walks top-level ISO BMFF / QuickTime boxes without reading their payloads.
pub(crate) fn read_top_boxes(file: &mut File, file_size: u64) -> io::Result<Vec<TopBox>> {
    let mut out = Vec::new();
    let mut pos = 0u64;
    while pos + 8 <= file_size {
        file.seek(SeekFrom::Start(pos))?;
        let mut hdr = [0u8; 8];
        file.read_exact(&mut hdr)?;
        let raw_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
        let kind: [u8; 4] = hdr[4..8].try_into().expect("4 bytes");
        let (size, header_len) = match raw_size {
            0 => (file_size - pos, 8u64),
            1 => {
                if pos + 16 > file_size {
                    break;
                }
                let mut ext = [0u8; 8];
                file.read_exact(&mut ext)?;
                (u64::from_be_bytes(ext), 16u64)
            }
            n => (u64::from(n), 8u64),
        };
        if size < header_len || pos.checked_add(size).is_none_or(|end| end > file_size) {
            break;
        }
        out.push(TopBox {
            kind,
            offset: pos,
            header_len,
            size,
        });
        pos += size;
    }
    Ok(out)
}

/// Reads the full raw bytes (including box header) of `top` into memory.
pub(crate) fn read_box_bytes(file: &mut File, top: TopBox, limit: u64) -> Result<Vec<u8>> {
    if top.size > limit {
        return Err(Error::InvalidEdit("video header box is too large"));
    }
    let len = usize::try_from(top.size)
        .map_err(|_| Error::InvalidEdit("video header box is too large"))?;
    file.seek(SeekFrom::Start(top.offset))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|_| Error::InvalidEdit("video header box is too large"))?;
    file.take(top.size).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Probes a video file by container format without decoding any frames.
pub fn probe_video(path: &Path, format: VideoFormat) -> Result<VideoProbe> {
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();
    match format {
        VideoFormat::Mp4 | VideoFormat::Mov => probe_isobmff(&mut file, file_size),
        VideoFormat::Webm => probe_webm(&mut file, file_size),
    }
}

fn probe_isobmff(file: &mut File, file_size: u64) -> Result<VideoProbe> {
    let top_boxes = read_top_boxes(file, file_size)?;
    let moov_box = top_boxes
        .into_iter()
        .find(|b| &b.kind == b"moov")
        .ok_or(Error::UnsupportedFormat)?;
    if moov_box.body_len() > MAX_VIDEO_MOOV_BYTES {
        return Err(Error::InvalidEdit("moov box exceeds size limit"));
    }
    let body_len = usize::try_from(moov_box.body_len())
        .map_err(|_| Error::InvalidEdit("moov box exceeds size limit"))?;
    file.seek(SeekFrom::Start(moov_box.body_offset()))?;
    let mut moov = Vec::new();
    moov.try_reserve_exact(body_len)
        .map_err(|_| Error::InvalidEdit("moov box exceeds size limit"))?;
    file.take(moov_box.body_len()).read_to_end(&mut moov)?;

    let (movie_timescale, movie_duration) =
        find(&moov, b"mvhd").and_then(parse_mvhd).unwrap_or((0, 0));
    let fragmented = find(&moov, b"mvex").is_some();

    let mut width = 0u32;
    let mut height = 0u32;
    let mut orientation = 1u8;
    let mut duration_secs = if movie_timescale > 0 {
        movie_duration as f64 / movie_timescale as f64
    } else {
        0.0
    };
    let mut fps = 0.0f64;
    let mut frame_count = 0u32;
    let mut video_codec: Option<String> = None;
    let mut audio_codec: Option<String> = None;
    let mut has_audio = false;
    let mut has_video_track = false;
    let mut has_valid_stbl = false;
    let mut keyframes = Vec::new();

    for item in boxes(&moov) {
        if &item.kind != b"trak" {
            continue;
        }
        let Some(mdia) = find(item.body, b"mdia") else {
            continue;
        };
        let handler = find(mdia, b"hdlr").and_then(parse_hdlr_type);
        let Some(stbl) = find(mdia, b"minf").and_then(|minf| find(minf, b"stbl")) else {
            continue;
        };
        match handler.as_ref() {
            Some(b"vide") if !has_video_track => {
                has_video_track = true;
                if let Some(tkhd) = find(item.body, b"tkhd")
                    && let Some(parsed) = parse_tkhd_info(tkhd)
                {
                    width = parsed.width;
                    height = parsed.height;
                    orientation = tkhd_matrix_to_exif_orientation(parsed.matrix);
                }
                if let Some(stsd) = find(stbl, b"stsd") {
                    let (fourcc, coded_w, coded_h) = parse_stsd_entry(stsd, true);
                    if let Some(code) = fourcc {
                        video_codec = Some(codec_name(code));
                    }
                    if width == 0 || height == 0 {
                        width = coded_w;
                        height = coded_h;
                    }
                }
                let (media_ts, media_dur) = find(mdia, b"mdhd")
                    .and_then(parse_mdhd)
                    .unwrap_or((movie_timescale, 0));
                if duration_secs <= 0.0 && media_ts > 0 && media_dur > 0 {
                    duration_secs = media_dur as f64 / media_ts as f64;
                }
                let stsz_count = find(stbl, b"stsz")
                    .and_then(parse_stsz_count)
                    .or_else(|| find(stbl, b"stz2").and_then(parse_stz2_count))
                    .unwrap_or(0);
                let stts_entries = find(stbl, b"stts")
                    .map(parse_stts_entries)
                    .unwrap_or_default();
                let stts_count: u64 = stts_entries.iter().map(|&(c, _)| u64::from(c)).sum();
                let total_delta: u64 = stts_entries
                    .iter()
                    .map(|&(c, d)| u64::from(c).saturating_mul(u64::from(d)))
                    .sum();
                frame_count = stsz_count.max(stts_count).min(u64::from(u32::MAX)) as u32;
                if media_ts > 0 && total_delta > 0 && stts_count > 0 {
                    fps = (stts_count as f64 * media_ts as f64) / total_delta as f64;
                    if duration_secs <= 0.0 {
                        duration_secs = total_delta as f64 / media_ts as f64;
                    }
                } else if duration_secs > 0.0 && frame_count > 0 {
                    fps = frame_count as f64 / duration_secs;
                }

                let elst_offset = find(item.body, b"edts")
                    .and_then(|edts| find(edts, b"elst"))
                    .and_then(parse_elst_media_time)
                    .unwrap_or(0);
                if media_ts > 0 && !stts_entries.is_empty() {
                    let stss = find(stbl, b"stss").map(parse_stss_indices);
                    keyframes =
                        build_keyframe_times(&stts_entries, stss.as_deref(), media_ts, elst_offset);
                }

                let has_required = find(stbl, b"stsd").is_some()
                    && find(stbl, b"stts").is_some()
                    && find(stbl, b"stsc").is_some()
                    && (find(stbl, b"stsz").is_some() || find(stbl, b"stz2").is_some())
                    && (find(stbl, b"stco").is_some() || find(stbl, b"co64").is_some());
                has_valid_stbl = has_required && frame_count > 0;
            }
            Some(b"soun") => {
                has_audio = true;
                if audio_codec.is_none()
                    && let Some(stsd) = find(stbl, b"stsd")
                {
                    let (fourcc, _, _) = parse_stsd_entry(stsd, false);
                    if let Some(code) = fourcc {
                        audio_codec = Some(codec_name(code));
                    }
                }
            }
            _ => {}
        }
    }

    let (disp_w, disp_h) = if (5..=8).contains(&orientation) {
        (height, width)
    } else {
        (width, height)
    };
    let editable = !fragmented && has_video_track && frame_count > 0 && has_valid_stbl;

    Ok(VideoProbe {
        width: disp_w,
        height: disp_h,
        orientation,
        info: VideoInfo {
            duration_secs,
            fps,
            frame_count,
            video_codec,
            audio_codec,
            has_audio,
            editable,
            keyframes,
        },
    })
}

/// Returns `(timescale, duration)` from an `mvhd` box body.
pub(crate) fn parse_mvhd(mvhd: &[u8]) -> Option<(u32, u64)> {
    let version = *mvhd.first()?;
    match version {
        0 => Some((be_u32(mvhd, 12)?, u64::from(be_u32(mvhd, 16)?))),
        1 => Some((
            be_u32(mvhd, 20)?,
            u64::from_be_bytes(mvhd.get(24..32)?.try_into().ok()?),
        )),
        _ => None,
    }
}

/// Returns `(timescale, duration)` from an `mdhd` box body.
pub(crate) fn parse_mdhd(mdhd: &[u8]) -> Option<(u32, u64)> {
    parse_mvhd(mdhd)
}

/// Parses the 4-byte handler type from an `hdlr` box body.
pub(crate) fn parse_hdlr_type(hdlr: &[u8]) -> Option<[u8; 4]> {
    hdlr.get(8..12)?.try_into().ok()
}

/// Returns the first media_time (>= 0) from an `elst` box body, ignoring empty edits.
pub(crate) fn parse_elst_media_time(elst: &[u8]) -> Option<i64> {
    let version = *elst.first()?;
    let count = be_u32(elst, 4)? as usize;
    let mut pos = 8usize;
    for _ in 0..count.min(64) {
        let media_time = match version {
            0 => {
                let mt = be_u32(elst, pos + 4)? as i32;
                pos += 12;
                i64::from(mt)
            }
            1 => {
                let mt = i64::from_be_bytes(elst.get(pos + 8..pos + 16)?.try_into().ok()?);
                pos += 20;
                mt
            }
            _ => return None,
        };
        if media_time >= 0 {
            return Some(media_time);
        }
    }
    None
}

struct TkhdInfo {
    width: u32,
    height: u32,
    matrix: [i32; 9],
}

/// Parses the 3×3 fixed-point matrix from a `tkhd` box body.
pub(crate) fn matrix_from_tkhd(tkhd: &[u8]) -> Option<[i32; 9]> {
    let version = *tkhd.first()?;
    let matrix_offset = match version {
        0 => 40,
        1 => 52,
        _ => return None,
    };
    let mut matrix = [0i32; 9];
    for (idx, slot) in matrix.iter_mut().enumerate() {
        *slot = i32::from_be_bytes(
            tkhd.get(matrix_offset + idx * 4..matrix_offset + idx * 4 + 4)?
                .try_into()
                .ok()?,
        );
    }
    Some(matrix)
}

fn parse_tkhd_info(tkhd: &[u8]) -> Option<TkhdInfo> {
    let version = *tkhd.first()?;
    let dim_offset = match version {
        0 => 76,
        1 => 88,
        _ => return None,
    };
    let matrix = matrix_from_tkhd(tkhd)?;
    let width = be_u32(tkhd, dim_offset)? >> 16;
    let height = be_u32(tkhd, dim_offset + 4)? >> 16;
    Some(TkhdInfo {
        width,
        height,
        matrix,
    })
}

/// Maps a QuickTime `tkhd` 2×2 upper-left rotation/flip matrix to an EXIF
/// orientation value (`1..=8`).
pub(crate) fn tkhd_matrix_to_exif_orientation(matrix: [i32; 9]) -> u8 {
    let sign = |v: i32| -> i8 {
        if v > 0x4000 {
            1
        } else if v < -0x4000 {
            -1
        } else {
            0
        }
    };
    // Stored in row-major order: [a, b, u, c, d, v, tx, ty, w]
    // Transforms stored (x, y) -> display (a*x + c*y, b*x + d*y).
    let (a, b, c, d) = (
        sign(matrix[0]),
        sign(matrix[1]),
        sign(matrix[3]),
        sign(matrix[4]),
    );
    match (a, b, c, d) {
        (1, 0, 0, 1) => 1,   // identity
        (-1, 0, 0, 1) => 2,  // flip horizontal
        (-1, 0, 0, -1) => 3, // rotate 180
        (1, 0, 0, -1) => 4,  // flip vertical
        (0, 1, 1, 0) => 5,   // transpose (rot90 + flipH)
        (0, 1, -1, 0) => 6,  // rotate 90 CW
        (0, -1, -1, 0) => 7, // transverse (rot270 + flipH)
        (0, -1, 1, 0) => 8,  // rotate 270 CW
        _ => 1,
    }
}

fn parse_stsd_entry(stsd: &[u8], is_video: bool) -> (Option<[u8; 4]>, u32, u32) {
    // FullBox (4) + entry_count (4) + sample entry header (size + fourcc).
    let entry_count = be_u32(stsd, 4).unwrap_or(0);
    if entry_count == 0 || stsd.len() < 16 {
        return (None, 0, 0);
    }
    let fourcc: Option<[u8; 4]> = stsd.get(12..16).and_then(|s| s.try_into().ok());
    let (w, h) = if is_video && stsd.len() >= 44 {
        // Video sample entry starts at offset 8; body starts at 16; coded width/height at body + 24..28.
        let w = u32::from(be_u16(stsd, 40).unwrap_or(0));
        let h = u32::from(be_u16(stsd, 42).unwrap_or(0));
        (w, h)
    } else {
        (0, 0)
    };
    (fourcc, w, h)
}

fn codec_name(fourcc: [u8; 4]) -> String {
    match &fourcc {
        b"avc1" | b"avc3" => "H.264".to_owned(),
        b"hvc1" | b"hev1" => "HEVC".to_owned(),
        b"av01" => "AV1".to_owned(),
        b"vp09" => "VP9".to_owned(),
        b"mp4v" => "MPEG-4".to_owned(),
        b"mp4a" => "AAC".to_owned(),
        b"Opus" => "Opus".to_owned(),
        b"ac-3" => "AC-3".to_owned(),
        b"ec-3" => "E-AC-3".to_owned(),
        b"alac" => "ALAC".to_owned(),
        b"fLaC" => "FLAC".to_owned(),
        b"lpcm" | b"sowt" | b"twos" | b"in24" | b"raw " => "PCM".to_owned(),
        other => other
            .iter()
            .filter(|b| b.is_ascii_graphic())
            .map(|b| (*b as char).to_ascii_uppercase())
            .collect(),
    }
}

pub(crate) fn parse_stts_entries(stts: &[u8]) -> Vec<(u32, u32)> {
    let Some(count) = be_u32(stts, 4).map(|n| n as usize) else {
        return Vec::new();
    };
    let max_entries = (stts.len().saturating_sub(8)) / 8;
    let count = count.min(max_entries);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = 8 + i * 8;
        if let (Some(c), Some(d)) = (be_u32(stts, base), be_u32(stts, base + 4)) {
            out.push((c, d));
        }
    }
    out
}

fn parse_stsz_count(stsz: &[u8]) -> Option<u64> {
    be_u32(stsz, 8).map(u64::from)
}

fn parse_stz2_count(stz2: &[u8]) -> Option<u64> {
    be_u32(stz2, 8).map(u64::from)
}

pub(crate) fn parse_stss_indices(stss: &[u8]) -> Vec<u32> {
    let Some(count) = be_u32(stss, 4).map(|n| n as usize) else {
        return Vec::new();
    };
    let max_entries = (stss.len().saturating_sub(8)) / 4;
    let count = count.min(max_entries);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if let Some(sample) = be_u32(stss, 8 + i * 4) {
            out.push(sample);
        }
    }
    out
}

fn build_keyframe_times(
    stts: &[(u32, u32)],
    stss: Option<&[u32]>,
    timescale: u32,
    elst_offset: i64,
) -> Vec<f64> {
    let total_samples: u64 = stts.iter().map(|&(c, _)| u64::from(c)).sum();
    if total_samples == 0 || timescale == 0 {
        return Vec::new();
    }
    let ts = timescale as f64;
    let time_at = |sample_dts: u64| -> f64 {
        let adjusted = (sample_dts as i64).saturating_sub(elst_offset).max(0);
        adjusted as f64 / ts
    };

    if let Some(sync_samples) = stss {
        let mut out = Vec::with_capacity(sync_samples.len().min(MAX_UI_KEYFRAMES));
        let mut run_idx = 0usize;
        let mut cur_sample = 1u64;
        let mut cur_dts = 0u64;
        for &target in sync_samples {
            let target = u64::from(target);
            if target < cur_sample {
                continue;
            }
            while run_idx < stts.len() {
                let (cnt, delta) = stts[run_idx];
                let run_end = cur_sample + u64::from(cnt);
                if target < run_end {
                    let dts = cur_dts + (target - cur_sample) * u64::from(delta);
                    out.push(time_at(dts));
                    break;
                }
                cur_dts += u64::from(cnt) * u64::from(delta);
                cur_sample = run_end;
                run_idx += 1;
            }
        }
        return cap_keyframes(out);
    }

    // All-intra video: every sample is a keyframe; sample evenly if very long.
    let stride = (total_samples as usize).div_ceil(MAX_UI_KEYFRAMES).max(1);
    let mut out = Vec::with_capacity((total_samples as usize).min(MAX_UI_KEYFRAMES));
    let mut sample_idx = 0u64;
    let mut cur_dts = 0u64;
    for &(cnt, delta) in stts {
        for _ in 0..cnt {
            if sample_idx.is_multiple_of(stride as u64) {
                out.push(time_at(cur_dts));
            }
            cur_dts += u64::from(delta);
            sample_idx += 1;
        }
    }
    cap_keyframes(out)
}

fn cap_keyframes(keyframes: Vec<f64>) -> Vec<f64> {
    if keyframes.len() <= MAX_UI_KEYFRAMES {
        return keyframes;
    }
    let step = keyframes.len() as f64 / MAX_UI_KEYFRAMES as f64;
    (0..MAX_UI_KEYFRAMES)
        .map(|i| keyframes[(i as f64 * step) as usize])
        .collect()
}

// ---------------------------------------------------------------------------
// WebM (EBML) probing
// ---------------------------------------------------------------------------

fn probe_webm(file: &mut File, file_size: u64) -> Result<VideoProbe> {
    file.seek(SeekFrom::Start(0))?;
    // Skip EBML header.
    let (ebml_id, ebml_hdr_len, ebml_size) = read_ebml_header(file, file_size)?;
    if ebml_id != 0x1A45DFA3 {
        return Err(Error::UnsupportedFormat);
    }
    let Some(ebml_size) = ebml_size else {
        return Err(Error::UnsupportedFormat);
    };
    let segment_start = ebml_hdr_len
        .checked_add(ebml_size)
        .ok_or(Error::UnsupportedFormat)?;
    file.seek(SeekFrom::Start(segment_start))?;
    let (seg_id, seg_hdr_len, seg_size) = read_ebml_header(file, file_size)?;
    if seg_id != 0x18538067 {
        return Err(Error::UnsupportedFormat);
    }
    let seg_body_start = segment_start + seg_hdr_len;
    let seg_end = seg_size
        .and_then(|s| seg_body_start.checked_add(s))
        .map_or(file_size, |e| e.min(file_size));

    let mut timestamp_scale = 1_000_000u64;
    let mut raw_duration: Option<f64> = None;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps = 0.0f64;
    let mut video_codec: Option<String> = None;
    let mut audio_codec: Option<String> = None;
    let mut has_audio = false;

    let mut pos = seg_body_start;
    let mut found_info = false;
    let mut found_tracks = false;
    while pos < seg_end && !(found_info && found_tracks) {
        file.seek(SeekFrom::Start(pos))?;
        let Ok((id, hdr_len, size)) = read_ebml_header(file, seg_end) else {
            break;
        };
        let body_start = pos + hdr_len;
        // Stop or skip Cluster payloads.
        if id == 0x1F43B675 {
            break;
        }
        let Some(elem_size) = size else {
            break;
        };
        let next_pos = body_start.saturating_add(elem_size);
        if next_pos > seg_end {
            break;
        }
        match id {
            0x1549A966 if elem_size <= MAX_WEBM_HEADER_BYTES => {
                found_info = true;
                let mut buf = vec![0u8; elem_size as usize];
                file.read_exact(&mut buf)?;
                let (ts, dur) = parse_webm_info(&buf);
                if let Some(ts) = ts {
                    timestamp_scale = ts;
                }
                raw_duration = dur;
            }
            0x1654AE6B if elem_size <= MAX_WEBM_HEADER_BYTES => {
                found_tracks = true;
                let mut buf = vec![0u8; elem_size as usize];
                file.read_exact(&mut buf)?;
                let parsed = parse_webm_tracks(&buf);
                width = parsed.width;
                height = parsed.height;
                fps = parsed.fps;
                video_codec = parsed.video_codec;
                audio_codec = parsed.audio_codec;
                has_audio = parsed.has_audio;
            }
            _ => {}
        }
        pos = next_pos;
    }

    let duration_secs = raw_duration
        .map(|d| (d * timestamp_scale as f64) / 1_000_000_000.0)
        .unwrap_or(0.0);
    let frame_count = if duration_secs > 0.0 && fps > 0.0 {
        (duration_secs * fps).round().min(f64::from(u32::MAX)) as u32
    } else {
        0
    };

    Ok(VideoProbe {
        width,
        height,
        orientation: 1,
        info: VideoInfo {
            duration_secs,
            fps,
            frame_count,
            video_codec,
            audio_codec,
            has_audio,
            editable: false,
            keyframes: Vec::new(),
        },
    })
}

fn read_ebml_header(file: &mut File, limit: u64) -> Result<(u32, u64, Option<u64>)> {
    let start = file.stream_position()?;
    if start + 2 > limit {
        return Err(Error::UnsupportedFormat);
    }
    let mut first = [0u8; 1];
    file.read_exact(&mut first)?;
    let id_len = first[0].leading_zeros() as usize + 1;
    if id_len > 4 {
        return Err(Error::UnsupportedFormat);
    }
    let mut id_bytes = [0u8; 4];
    id_bytes[0] = first[0];
    if id_len > 1 {
        file.read_exact(&mut id_bytes[1..id_len])?;
    }
    let mut id = 0u32;
    for &b in &id_bytes[..id_len] {
        id = (id << 8) | u32::from(b);
    }

    file.read_exact(&mut first)?;
    let size_len = first[0].leading_zeros() as usize + 1;
    if size_len > 8 {
        return Err(Error::UnsupportedFormat);
    }
    let mask = 0xFFu8 >> size_len;
    let mut raw_val = u64::from(first[0] & mask);
    let mut all_ones = (first[0] & mask) == mask;
    if size_len > 1 {
        let mut rest = [0u8; 7];
        file.read_exact(&mut rest[..size_len - 1])?;
        for &b in &rest[..size_len - 1] {
            raw_val = (raw_val << 8) | u64::from(b);
            if b != 0xFF {
                all_ones = false;
            }
        }
    }
    let size = if all_ones { None } else { Some(raw_val) };
    Ok((id, (id_len + size_len) as u64, size))
}

fn iter_ebml_elements(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        if pos >= data.len() {
            return None;
        }
        let id_len = data[pos].leading_zeros() as usize + 1;
        if id_len > 4 || pos + id_len >= data.len() {
            return None;
        }
        let mut id = 0u32;
        for &b in &data[pos..pos + id_len] {
            id = (id << 8) | u32::from(b);
        }
        pos += id_len;
        let size_len = data[pos].leading_zeros() as usize + 1;
        if size_len > 8 || pos + size_len > data.len() {
            return None;
        }
        let mask = 0xFFu8 >> size_len;
        let mut size = u64::from(data[pos] & mask);
        for &b in &data[pos + 1..pos + size_len] {
            size = (size << 8) | u64::from(b);
        }
        pos += size_len;
        let size = usize::try_from(size).ok()?;
        let end = pos.checked_add(size)?;
        if end > data.len() {
            return None;
        }
        let body = &data[pos..end];
        pos = end;
        Some((id, body))
    })
}

fn ebml_uint(bytes: &[u8]) -> u64 {
    let mut val = 0u64;
    for &b in bytes.iter().take(8) {
        val = (val << 8) | u64::from(b);
    }
    val
}

fn ebml_float(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        4 => Some(f64::from(f32::from_be_bytes(bytes.try_into().ok()?))),
        8 => Some(f64::from_be_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

fn parse_webm_info(data: &[u8]) -> (Option<u64>, Option<f64>) {
    let mut scale = None;
    let mut duration = None;
    for (id, body) in iter_ebml_elements(data) {
        match id {
            0x2AD7B1 => scale = Some(ebml_uint(body)),
            0x4489 => duration = ebml_float(body),
            _ => {}
        }
    }
    (scale, duration)
}

struct WebmTracks {
    width: u32,
    height: u32,
    fps: f64,
    video_codec: Option<String>,
    audio_codec: Option<String>,
    has_audio: bool,
}

fn parse_webm_tracks(data: &[u8]) -> WebmTracks {
    let mut out = WebmTracks {
        width: 0,
        height: 0,
        fps: 0.0,
        video_codec: None,
        audio_codec: None,
        has_audio: false,
    };
    for (id, entry) in iter_ebml_elements(data) {
        if id != 0xAE {
            continue;
        }
        let mut track_type = 0u64;
        let mut codec_id = None;
        let mut default_dur_ns = 0u64;
        let mut w = 0u32;
        let mut h = 0u32;
        for (eid, ebody) in iter_ebml_elements(entry) {
            match eid {
                0x83 => track_type = ebml_uint(ebody),
                0x86 => codec_id = std::str::from_utf8(ebody).ok().map(str::to_owned),
                0x23E383 => default_dur_ns = ebml_uint(ebody),
                0xE0 => {
                    for (vid, vbody) in iter_ebml_elements(ebody) {
                        match vid {
                            0xB0 => w = ebml_uint(vbody) as u32,
                            0xBA => h = ebml_uint(vbody) as u32,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        let pretty = codec_id.map(|c| match c.as_str() {
            "V_VP8" => "VP8".to_owned(),
            "V_VP9" => "VP9".to_owned(),
            "V_AV1" => "AV1".to_owned(),
            "A_OPUS" => "Opus".to_owned(),
            "A_VORBIS" => "Vorbis".to_owned(),
            other => other.to_owned(),
        });
        if track_type == 1 && out.video_codec.is_none() {
            out.width = w;
            out.height = h;
            out.video_codec = pretty;
            if default_dur_ns > 0 {
                out.fps = 1_000_000_000.0 / default_dur_ns as f64;
            }
        } else if track_type == 2 {
            out.has_audio = true;
            if out.audio_codec.is_none() {
                out.audio_codec = pretty;
            }
        }
    }
    out
}
