//! Pure-Rust lossless ISOBMFF (MP4 / MOV) container editor (Approach 1).
//!
//! Supports keyframe-accurate trim, rotation/flip via the `tkhd` display
//! matrix, and audio track stripping without re-encoding a single video or
//! audio frame. Writes a `faststart` layout (`[ftyp][moov][mdat]`) by
//! streaming `mdat` spans directly from the source file in 64 KiB chunks.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::avif::{be_u32, boxes, find};
use crate::video::{
    ElstInfo, MAX_SAMPLES_PER_TRACK, MAX_VIDEO_MOOV_BYTES, audio_sample_byte_size,
    matrix_from_tkhd, parse_elst_info, parse_hdlr_type, parse_mdhd, parse_mvhd, parse_stsd_entry,
    parse_stss_indices, parse_stts_entries, read_box_bytes, read_top_boxes,
    tkhd_matrix_to_exif_orientation,
};
use crate::{Error, Result};

/// Maximum total samples across all parsed tracks during lossless editing.
const MAX_TOTAL_SAMPLES: usize = 16_000_000;

/// Maximum contiguous bytes grouped into one chunk during rebuild.
const MAX_CHUNK_BYTES: u64 = 512 * 1024;

/// Streaming copy buffer size for `mdat` payload writes.
const COPY_BUF_BYTES: usize = 64 * 1024;

/// Threshold above which `co64` 64-bit chunk offsets are used instead of `stco`.
const CO64_THRESHOLD: u64 = u32::MAX as u64 - 64 * 1024 * 1024;

/// Edits applied losslessly to an MP4 or MOV container.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoEditPlan {
    #[serde(default)]
    pub trim_start_secs: Option<f64>,
    #[serde(default)]
    pub trim_end_secs: Option<f64>,
    /// Clockwise quarter turns (0..=3) composed onto existing `tkhd` matrix.
    #[serde(default)]
    pub rotate_quarters: u8,
    /// Horizontal mirror applied after `rotate_quarters` (matches frontend `Orientation`).
    #[serde(default)]
    pub mirror_horizontal: bool,
    /// Strip all audio (`soun`) tracks.
    #[serde(default)]
    pub mute_audio: bool,
}

/// Summary returned after writing an edited video container.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoEditResult {
    pub duration_secs: f64,
    pub actual_start_secs: f64,
    pub actual_end_secs: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Copy)]
struct CopySpan {
    src_offset: u64,
    len: u64,
}

#[derive(Debug, Clone)]
struct SampleTable {
    timescale: u32,
    movie_timescale: u32,
    /// `(file_offset, byte_size, sample_description_index)` for every sample.
    samples: Vec<(u64, u32, u32)>,
    /// Constant sample size from `stsz` if non-zero (e.g. PCM audio; `1` for QuickTime PCM frames).
    constant_sample_size: u32,
    /// Per-sample decode duration deltas (expanded from `stts`).
    deltas: Vec<u32>,
    /// Per-sample decode timestamp (cumulative `deltas`).
    dts: Vec<u64>,
    /// Optional composition time offsets (`ctts`).
    ctts: Option<CttsTable>,
    /// Optional 1-based sync sample indices (`stss`); `None` means all intra.
    stss: Option<Vec<u32>>,
    /// Leading empty edits and initial active `media_time` from `edts/elst`.
    elst: ElstInfo,
    /// Verbatim `stsd` full-box body (starting at version/flags).
    stsd_body: Vec<u8>,
}

impl SampleTable {
    fn ctts_offset(&self, idx: usize) -> i32 {
        self.ctts
            .as_ref()
            .and_then(|c| c.offsets.get(idx).copied())
            .unwrap_or(0)
    }

    fn pts_secs(&self, idx: usize) -> f64 {
        let ts = self.timescale as f64;
        let empty_delay = if self.movie_timescale > 0 {
            self.elst.empty_delay_movie as f64 / self.movie_timescale as f64
        } else {
            0.0
        };
        let pts = i128::from(self.dts[idx])
            .saturating_add(i128::from(self.ctts_offset(idx)))
            .saturating_sub(i128::from(self.elst.media_time))
            .max(0);
        pts as f64 / ts + empty_delay
    }
}

#[derive(Debug, Clone)]
struct CttsTable {
    version: u8,
    offsets: Vec<i32>,
}

struct ParsedTrack {
    is_video: bool,
    raw_tkhd: Vec<u8>,
    raw_edts: Option<Vec<u8>>,
    raw_mdhd: Vec<u8>,
    raw_hdlr: Vec<u8>,
    other_trak_children: Vec<Vec<u8>>,
    other_mdia_children: Vec<Vec<u8>>,
    other_minf_children: Vec<Vec<u8>>,
    table: SampleTable,
}

struct PreparedTrack {
    raw_tkhd: Vec<u8>,
    raw_edts: Option<Vec<u8>>,
    raw_mdhd: Vec<u8>,
    raw_hdlr: Vec<u8>,
    other_mdia_children: Vec<Vec<u8>>,
    other_minf_children: Vec<Vec<u8>>,
    other_trak_children: Vec<Vec<u8>>,
    is_video: bool,
    table: SampleTable,
    start_idx: usize,
    end_idx: usize,
    /// Chunks relative to the start of `mdat` payload.
    chunks: Vec<ChunkInfo>,
    stsc_entries: Vec<(u32, u32, u32)>,
    new_media_duration: u64,
    first_ctts_offset: i32,
    audio_elst_media_time: Option<i64>,
    audio_elst_empty_delay_movie: u64,
    stored_width: u32,
    stored_height: u32,
}

struct ChunkInfo {
    samples_in_chunk: u32,
    sdi: u32,
    rel_offset: u64,
}

/// Applies `plan` losslessly to the MP4/MOV file at `src_path` and streams the
/// resulting `faststart` container into `dest`.
pub fn apply_video_edit(
    src_path: &Path,
    plan: &VideoEditPlan,
    dest: &mut File,
) -> Result<VideoEditResult> {
    let trimming = plan.trim_start_secs.is_some() || plan.trim_end_secs.is_some();
    if let Some(s) = plan.trim_start_secs
        && (!s.is_finite() || s < 0.0)
    {
        return Err(Error::InvalidEdit("trim start must be non-negative"));
    }
    if let Some(e) = plan.trim_end_secs
        && (!e.is_finite() || e < 0.0)
    {
        return Err(Error::InvalidEdit("trim end must be non-negative"));
    }
    if let (Some(s), Some(e)) = (plan.trim_start_secs, plan.trim_end_secs)
        && e <= s
    {
        return Err(Error::InvalidEdit("trim end must be after trim start"));
    }

    let mut src = File::open(src_path)?;
    let file_size = src.metadata()?.len();
    let top_boxes = read_top_boxes(&mut src, file_size)?;

    let ftyp_box = top_boxes
        .iter()
        .copied()
        .find(|b| &b.kind == b"ftyp")
        .ok_or(Error::InvalidEdit("missing ftyp box"))?;
    let moov_box = top_boxes
        .iter()
        .copied()
        .find(|b| &b.kind == b"moov")
        .ok_or(Error::InvalidEdit("missing moov box"))?;

    let mut ftyp_bytes = read_box_bytes(&mut src, ftyp_box, 1024 * 1024)?;
    // If `ftyp` had raw size 0 ("extends to EOF"), rewrite its header with an explicit size.
    if ftyp_bytes.get(0..4) == Some(&[0, 0, 0, 0]) {
        ftyp_bytes = wrap_box(b"ftyp", &ftyp_bytes[ftyp_box.header_len as usize..]);
    }
    let moov_raw = read_box_bytes(&mut src, moov_box, MAX_VIDEO_MOOV_BYTES)?;
    let moov_body = &moov_raw[moov_box.header_len as usize..];

    if find(moov_body, b"mvex").is_some() {
        return Err(Error::InvalidEdit(
            "fragmented MP4 files cannot be edited losslessly",
        ));
    }

    let raw_mvhd = find(moov_body, b"mvhd")
        .ok_or(Error::InvalidEdit("missing mvhd box"))?
        .to_vec();
    let (movie_timescale, _) =
        parse_mvhd(&raw_mvhd).ok_or(Error::InvalidEdit("invalid mvhd box"))?;
    if movie_timescale == 0 {
        return Err(Error::InvalidEdit("movie timescale is zero"));
    }

    let mut other_moov_children: Vec<Vec<u8>> = Vec::new();
    let mut parsed_tracks: Vec<ParsedTrack> = Vec::new();
    let mut total_samples_across_tracks = 0usize;

    for child in boxes(moov_body) {
        match &child.kind {
            b"mvhd" => {}
            b"trak" => {
                let Some(mdia) = find(child.body, b"mdia") else {
                    continue;
                };
                let handler = find(mdia, b"hdlr").and_then(parse_hdlr_type);
                let is_video = match handler.as_ref() {
                    Some(b"vide") => true,
                    Some(b"soun") => {
                        if plan.mute_audio {
                            continue;
                        }
                        false
                    }
                    _ => {
                        // Drop non-media tracks because rebuilding `mdat` invalidates raw `stco`/`co64` offsets.
                        continue;
                    }
                };
                let Some(tkhd) = find(child.body, b"tkhd") else {
                    if is_video {
                        return Err(Error::InvalidEdit("video track missing tkhd"));
                    }
                    continue;
                };
                let Some(mdhd) = find(mdia, b"mdhd") else {
                    if is_video {
                        return Err(Error::InvalidEdit("video track missing mdhd"));
                    }
                    continue;
                };
                let Some(hdlr) = find(mdia, b"hdlr") else {
                    continue;
                };
                let Some(minf) = find(mdia, b"minf") else {
                    if is_video {
                        return Err(Error::InvalidEdit("video track missing minf"));
                    }
                    continue;
                };
                let Some(stbl) = find(minf, b"stbl") else {
                    if is_video {
                        return Err(Error::InvalidEdit("video track missing stbl"));
                    }
                    continue;
                };
                let (timescale, _) =
                    parse_mdhd(mdhd).ok_or(Error::InvalidEdit("invalid mdhd box"))?;
                if timescale == 0 {
                    return Err(Error::InvalidEdit("track timescale is zero"));
                }
                let raw_edts = find(child.body, b"edts").map(<[u8]>::to_vec);
                let elst = raw_edts
                    .as_deref()
                    .and_then(|edts| find(edts, b"elst"))
                    .and_then(parse_elst_info)
                    .unwrap_or_default();
                let table = parse_sample_table(
                    stbl,
                    is_video,
                    timescale,
                    movie_timescale,
                    elst,
                    file_size,
                )?;
                total_samples_across_tracks =
                    total_samples_across_tracks.saturating_add(table.samples.len());
                if total_samples_across_tracks > MAX_TOTAL_SAMPLES {
                    return Err(Error::InvalidEdit("too many samples across tracks"));
                }
                let other_trak: Vec<Vec<u8>> = boxes(child.body)
                    .filter(|b| !matches!(&b.kind, b"tkhd" | b"mdia" | b"edts"))
                    .map(|b| wrap_box(&b.kind, b.body))
                    .collect();
                let other_mdia: Vec<Vec<u8>> = boxes(mdia)
                    .filter(|b| !matches!(&b.kind, b"mdhd" | b"hdlr" | b"minf"))
                    .map(|b| wrap_box(&b.kind, b.body))
                    .collect();
                let other_minf: Vec<Vec<u8>> = boxes(minf)
                    .filter(|b| &b.kind != b"stbl")
                    .map(|b| wrap_box(&b.kind, b.body))
                    .collect();
                parsed_tracks.push(ParsedTrack {
                    is_video,
                    raw_tkhd: tkhd.to_vec(),
                    raw_edts,
                    raw_mdhd: mdhd.to_vec(),
                    raw_hdlr: hdlr.to_vec(),
                    other_trak_children: other_trak,
                    other_mdia_children: other_mdia,
                    other_minf_children: other_minf,
                    table,
                });
            }
            _ => {
                other_moov_children.push(wrap_box(&child.kind, child.body));
            }
        }
    }

    let primary_video_idx = parsed_tracks
        .iter()
        .position(|t| t.is_video)
        .ok_or(Error::InvalidEdit("no video track found"))?;

    // Compute synchronized trim window from the primary video track using PTS.
    let (actual_start_secs, actual_end_secs, video_slice) = {
        let table = &parsed_tracks[primary_video_idx].table;
        let (k_start, k_end) = if trimming {
            slice_video_range(table, plan.trim_start_secs, plan.trim_end_secs)
        } else {
            (0, table.samples.len())
        };
        if k_start >= k_end {
            return Err(Error::InvalidEdit("trim range contains no video frames"));
        }
        let ts = table.timescale as f64;
        let start_secs = table.pts_secs(k_start);
        let mut end_secs = start_secs;
        for i in k_start..k_end {
            let sample_end = table.pts_secs(i) + f64::from(table.deltas[i]) / ts;
            if sample_end > end_secs {
                end_secs = sample_end;
            }
        }
        (start_secs, end_secs, (k_start, k_end))
    };

    let mut copy_spans: Vec<CopySpan> = Vec::new();
    let mut rel_mdat_offset = 0u64;
    let mut prepared: Vec<PreparedTrack> = Vec::with_capacity(parsed_tracks.len());
    let mut max_tkhd_duration = 0u64;
    let mut has_audio = false;
    let mut out_width = 0u32;
    let mut out_height = 0u32;

    for (idx, mut track) in parsed_tracks.into_iter().enumerate() {
        let is_video = track.is_video;
        let (start_idx, end_idx) = if idx == primary_video_idx {
            video_slice
        } else if is_video {
            if trimming {
                slice_video_range(&track.table, Some(actual_start_secs), Some(actual_end_secs))
            } else {
                (0, track.table.samples.len())
            }
        } else if trimming {
            slice_audio_range(&track.table, actual_start_secs, actual_end_secs)
        } else {
            (0, track.table.samples.len())
        };

        if start_idx >= end_idx {
            if is_video && idx == primary_video_idx {
                return Err(Error::InvalidEdit("trim range contains no video frames"));
            }
            continue;
        }
        if !is_video {
            has_audio = true;
        }

        let (chunks, stsc_entries) = coalesce_chunks(
            &track.table.samples[start_idx..end_idx],
            &mut copy_spans,
            &mut rel_mdat_offset,
        );

        let new_media_duration: u64 = track.table.deltas[start_idx..end_idx]
            .iter()
            .fold(0u64, |acc, &d| acc.saturating_add(u64::from(d)));
        let (audio_elst_media_time, audio_elst_empty_delay_movie) = if !is_video && trimming {
            let audio_start = track.table.pts_secs(start_idx);
            if audio_start < actual_start_secs - 0.0005 {
                let skip_media = ((actual_start_secs - audio_start) * track.table.timescale as f64)
                    .round()
                    .max(0.0) as i64;
                (Some(skip_media), 0)
            } else if audio_start > actual_start_secs + 0.0005 {
                let delay_movie = ((audio_start - actual_start_secs) * movie_timescale as f64)
                    .round()
                    .max(0.0) as u64;
                (Some(0), delay_movie)
            } else {
                (None, 0)
            }
        } else {
            (None, 0)
        };

        if trimming {
            let tkhd_duration = if track.table.timescale > 0 {
                ((u128::from(new_media_duration) * u128::from(movie_timescale))
                    / u128::from(track.table.timescale))
                .min(u128::from(u64::MAX)) as u64
            } else {
                0
            };
            max_tkhd_duration = max_tkhd_duration.max(tkhd_duration);
            patch_mdhd_duration(&mut track.raw_mdhd, new_media_duration);
            patch_tkhd_duration(&mut track.raw_tkhd, tkhd_duration);
        } else {
            // Preserve original durations when not trimming (keeps non-destructive `elst` trims intact).
            if let Some(orig_dur) = tkhd_duration_of(&track.raw_tkhd) {
                max_tkhd_duration = max_tkhd_duration.max(orig_dur);
            }
        }

        let (mut stored_width, mut stored_height) =
            tkhd_stored_dimensions(&track.raw_tkhd).unwrap_or((0, 0));
        if is_video && (stored_width == 0 || stored_height == 0) {
            let (_, coded_w, coded_h) = parse_stsd_entry(&track.table.stsd_body, true);
            if stored_width == 0 {
                stored_width = coded_w;
            }
            if stored_height == 0 {
                stored_height = coded_h;
            }
        }
        if is_video {
            let new_matrix = compose_tkhd_matrix(
                &track.raw_tkhd,
                stored_width,
                stored_height,
                plan.rotate_quarters,
                plan.mirror_horizontal,
            )?;
            patch_tkhd_matrix(&mut track.raw_tkhd, new_matrix);
            if idx == primary_video_idx {
                let orient = tkhd_matrix_to_exif_orientation(new_matrix);
                if (5..=8).contains(&orient) {
                    out_width = stored_height;
                    out_height = stored_width;
                } else {
                    out_width = stored_width;
                    out_height = stored_height;
                }
            }
        }

        let first_ctts_offset = track.table.ctts_offset(start_idx);

        prepared.push(PreparedTrack {
            raw_tkhd: track.raw_tkhd,
            raw_edts: (!trimming).then_some(track.raw_edts).flatten(),
            raw_mdhd: track.raw_mdhd,
            raw_hdlr: track.raw_hdlr,
            other_mdia_children: track.other_mdia_children,
            other_minf_children: track.other_minf_children,
            other_trak_children: track.other_trak_children,
            is_video,
            table: track.table,
            start_idx,
            end_idx,
            chunks,
            stsc_entries,
            new_media_duration,
            first_ctts_offset,
            audio_elst_media_time,
            audio_elst_empty_delay_movie,
            stored_width,
            stored_height,
        });
    }

    let mut mvhd_patched = raw_mvhd;
    if trimming {
        patch_mdhd_duration(&mut mvhd_patched, max_tkhd_duration);
    }

    let mdat_payload_len = rel_mdat_offset;
    let mdat_header_len = if mdat_payload_len.saturating_add(8) > u64::from(u32::MAX) {
        16u64
    } else {
        8u64
    };
    let mut use_co64 = ftyp_bytes.len() as u64 + moov_box.size + mdat_payload_len > CO64_THRESHOLD;

    // Pass 1: serialize `moov` with zero chunk offsets to lock its exact byte length.
    // Re-run with `co64` if the rebuilt `moov` expanded past the 32-bit `stco` ceiling.
    let (moov_pass1, mdat_data_start) = loop {
        let candidate = build_moov(
            &mvhd_patched,
            &prepared,
            &other_moov_children,
            movie_timescale,
            0,
            use_co64,
        );
        let moov_len = candidate.len() as u64;
        let data_start = ftyp_bytes.len() as u64 + moov_len + mdat_header_len;
        if !use_co64
            && data_start
                .checked_add(mdat_payload_len)
                .is_none_or(|end| end > u64::from(u32::MAX))
        {
            use_co64 = true;
            continue;
        }
        break (candidate, data_start);
    };

    // Pass 2: serialize `moov` with absolute file offsets for every chunk.
    let moov_pass2 = build_moov(
        &mvhd_patched,
        &prepared,
        &other_moov_children,
        movie_timescale,
        mdat_data_start,
        use_co64,
    );
    debug_assert_eq!(moov_pass1.len(), moov_pass2.len());
    if moov_pass1.len() != moov_pass2.len() {
        return Err(Error::InvalidEdit("moov size changed between passes"));
    }

    dest.write_all(&ftyp_bytes)?;
    dest.write_all(&moov_pass2)?;
    if mdat_header_len == 16 {
        dest.write_all(&1u32.to_be_bytes())?;
        dest.write_all(b"mdat")?;
        dest.write_all(&(mdat_payload_len + 16).to_be_bytes())?;
    } else {
        dest.write_all(&((mdat_payload_len + 8) as u32).to_be_bytes())?;
        dest.write_all(b"mdat")?;
    }

    let mut copy_buf = vec![0u8; COPY_BUF_BYTES];
    for span in copy_spans {
        src.seek(SeekFrom::Start(span.src_offset))?;
        let mut remaining = span.len;
        while remaining > 0 {
            let chunk = remaining.min(copy_buf.len() as u64) as usize;
            src.read_exact(&mut copy_buf[..chunk])?;
            dest.write_all(&copy_buf[..chunk])?;
            remaining -= chunk as u64;
        }
    }

    let duration_secs = max_tkhd_duration as f64 / movie_timescale as f64;
    Ok(VideoEditResult {
        duration_secs,
        actual_start_secs,
        actual_end_secs,
        width: out_width,
        height: out_height,
        has_audio,
    })
}

fn parse_sample_table(
    stbl: &[u8],
    is_video: bool,
    timescale: u32,
    movie_timescale: u32,
    elst: ElstInfo,
    file_size: u64,
) -> Result<SampleTable> {
    let stsd_body = find(stbl, b"stsd")
        .ok_or(Error::InvalidEdit("missing stsd"))?
        .to_vec();
    let stts_box = find(stbl, b"stts").ok_or(Error::InvalidEdit("missing stts"))?;
    let stsc_box = find(stbl, b"stsc").ok_or(Error::InvalidEdit("missing stsc"))?;
    let (mut sample_sizes, constant_sample_size) = if let Some(stsz) = find(stbl, b"stsz") {
        parse_stsz(stsz)?
    } else if let Some(stz2) = find(stbl, b"stz2") {
        (parse_stz2(stz2)?, 0)
    } else {
        return Err(Error::InvalidEdit("missing stsz"));
    };

    if !is_video && constant_sample_size == 1 {
        let pcm_byte_size = audio_sample_byte_size(&stsd_body, constant_sample_size)?;
        if pcm_byte_size != 1 {
            sample_sizes.fill(pcm_byte_size);
        }
    }

    let chunk_offsets = if let Some(stco) = find(stbl, b"stco") {
        parse_stco(stco)?
    } else if let Some(co64) = find(stbl, b"co64") {
        parse_co64(co64)?
    } else {
        return Err(Error::InvalidEdit("missing stco/co64"));
    };

    let sample_count = sample_sizes.len();
    if sample_count > MAX_SAMPLES_PER_TRACK {
        return Err(Error::InvalidEdit("too many samples in track"));
    }

    let stsc_entries = parse_stsc(stsc_box)?;
    let mut samples = Vec::with_capacity(sample_count);
    let mut sample_idx = 0usize;
    let mut stsc_idx = 0usize;
    for (chunk_idx, &chunk_offset) in chunk_offsets.iter().enumerate() {
        let chunk_num = (chunk_idx + 1) as u32;
        while stsc_idx + 1 < stsc_entries.len() && chunk_num >= stsc_entries[stsc_idx + 1].0 {
            stsc_idx += 1;
        }
        let (_, spc, sdi) = stsc_entries[stsc_idx];
        let mut cursor = chunk_offset;
        for _ in 0..(spc as usize) {
            if sample_idx >= sample_count {
                break;
            }
            let size = sample_sizes[sample_idx];
            if cursor
                .checked_add(u64::from(size))
                .is_none_or(|end| end > file_size)
            {
                return Err(Error::InvalidEdit("sample points past end of file"));
            }
            samples.push((cursor, size, sdi));
            cursor += u64::from(size);
            sample_idx += 1;
        }
    }
    if samples.len() != sample_count {
        return Err(Error::InvalidEdit("chunk tables do not match sample count"));
    }

    let stts_runs = parse_stts_entries(stts_box);
    let mut deltas = Vec::with_capacity(sample_count);
    let mut dts = Vec::with_capacity(sample_count);
    let mut cur_dts = 0u64;
    for (cnt, delta) in stts_runs {
        if deltas.len().saturating_add(cnt as usize) > MAX_SAMPLES_PER_TRACK {
            return Err(Error::InvalidEdit("stts exceeds sample limit"));
        }
        for _ in 0..cnt {
            if deltas.len() >= sample_count {
                break;
            }
            dts.push(cur_dts);
            deltas.push(delta);
            cur_dts = cur_dts.saturating_add(u64::from(delta));
        }
    }
    if deltas.len() < sample_count {
        let pad_delta = deltas.last().copied().unwrap_or(1);
        while deltas.len() < sample_count {
            dts.push(cur_dts);
            deltas.push(pad_delta);
            cur_dts = cur_dts.saturating_add(u64::from(pad_delta));
        }
    }

    let ctts = match find(stbl, b"ctts") {
        Some(box_body) => Some(parse_ctts(box_body, sample_count)?),
        None => None,
    };
    let stss = find(stbl, b"stss").map(parse_stss_indices);

    Ok(SampleTable {
        timescale,
        movie_timescale,
        samples,
        constant_sample_size,
        deltas,
        dts,
        ctts,
        stss,
        elst,
        stsd_body,
    })
}

fn parse_stsz(stsz: &[u8]) -> Result<(Vec<u32>, u32)> {
    let constant = be_u32(stsz, 4).ok_or(Error::InvalidEdit("invalid stsz"))?;
    let count = be_u32(stsz, 8).ok_or(Error::InvalidEdit("invalid stsz"))? as usize;
    if count > MAX_SAMPLES_PER_TRACK {
        return Err(Error::InvalidEdit("stsz exceeds sample limit"));
    }
    if constant > 0 {
        return Ok((vec![constant; count], constant));
    }
    let max_entries = stsz.len().saturating_sub(12) / 4;
    if count > max_entries {
        return Err(Error::InvalidEdit("truncated stsz"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let size = be_u32(stsz, 12 + i * 4).ok_or(Error::InvalidEdit("truncated stsz"))?;
        out.push(size);
    }
    Ok((out, 0))
}

fn parse_stz2(stz2: &[u8]) -> Result<Vec<u32>> {
    let field_size = *stz2.get(7).ok_or(Error::InvalidEdit("invalid stz2"))?;
    let count = be_u32(stz2, 8).ok_or(Error::InvalidEdit("invalid stz2"))? as usize;
    if count > MAX_SAMPLES_PER_TRACK {
        return Err(Error::InvalidEdit("stz2 exceeds sample limit"));
    }
    let data = stz2.get(12..).ok_or(Error::InvalidEdit("truncated stz2"))?;
    let needed = match field_size {
        4 => count.div_ceil(2),
        8 => count,
        16 => count.saturating_mul(2),
        _ => return Err(Error::InvalidEdit("unsupported stz2 field size")),
    };
    if data.len() < needed {
        return Err(Error::InvalidEdit("truncated stz2"));
    }
    let mut out = Vec::with_capacity(count);
    match field_size {
        4 => {
            for i in 0..count {
                let byte = data[i / 2];
                let val = if i % 2 == 0 { byte >> 4 } else { byte & 0x0F };
                out.push(u32::from(val));
            }
        }
        8 => {
            for &val in &data[..count] {
                out.push(u32::from(val));
            }
        }
        16 => {
            for i in 0..count {
                out.push(u32::from(u16::from_be_bytes([
                    data[i * 2],
                    data[i * 2 + 1],
                ])));
            }
        }
        _ => unreachable!(),
    }
    Ok(out)
}

fn parse_stsc(stsc: &[u8]) -> Result<Vec<(u32, u32, u32)>> {
    let count = be_u32(stsc, 4).ok_or(Error::InvalidEdit("invalid stsc"))? as usize;
    let max_entries = stsc.len().saturating_sub(8) / 12;
    if count == 0 {
        return Err(Error::InvalidEdit("empty stsc"));
    }
    if count > max_entries {
        return Err(Error::InvalidEdit("truncated stsc"));
    }
    let mut out = Vec::with_capacity(count);
    let mut prev_first = 0u32;
    for i in 0..count {
        let base = 8 + i * 12;
        let first_chunk = be_u32(stsc, base).ok_or(Error::InvalidEdit("truncated stsc"))?;
        let spc = be_u32(stsc, base + 4).ok_or(Error::InvalidEdit("truncated stsc"))?;
        let sdi = be_u32(stsc, base + 8).ok_or(Error::InvalidEdit("truncated stsc"))?;
        if first_chunk == 0 || (i > 0 && first_chunk <= prev_first) {
            return Err(Error::InvalidEdit("invalid stsc chunk order"));
        }
        prev_first = first_chunk;
        out.push((first_chunk, spc, sdi.max(1)));
    }
    Ok(out)
}

fn parse_stco(stco: &[u8]) -> Result<Vec<u64>> {
    let count = be_u32(stco, 4).ok_or(Error::InvalidEdit("invalid stco"))? as usize;
    let max_entries = stco.len().saturating_sub(8) / 4;
    if count > max_entries {
        return Err(Error::InvalidEdit("truncated stco"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = be_u32(stco, 8 + i * 4).ok_or(Error::InvalidEdit("truncated stco"))?;
        out.push(u64::from(off));
    }
    Ok(out)
}

fn parse_co64(co64: &[u8]) -> Result<Vec<u64>> {
    let count = be_u32(co64, 4).ok_or(Error::InvalidEdit("invalid co64"))? as usize;
    let max_entries = co64.len().saturating_sub(8) / 8;
    if count > max_entries {
        return Err(Error::InvalidEdit("truncated co64"));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = 8 + i * 8;
        let bytes: [u8; 8] = co64
            .get(base..base + 8)
            .ok_or(Error::InvalidEdit("truncated co64"))?
            .try_into()
            .expect("8 bytes");
        out.push(u64::from_be_bytes(bytes));
    }
    Ok(out)
}

fn parse_ctts(ctts: &[u8], sample_count: usize) -> Result<CttsTable> {
    let version = *ctts.first().ok_or(Error::InvalidEdit("invalid ctts"))?;
    if version > 1 {
        return Err(Error::InvalidEdit("unsupported ctts version"));
    }
    let count = be_u32(ctts, 4).ok_or(Error::InvalidEdit("invalid ctts"))? as usize;
    let max_entries = ctts.len().saturating_sub(8) / 8;
    if count > max_entries {
        return Err(Error::InvalidEdit("truncated ctts"));
    }
    let mut offsets = Vec::with_capacity(sample_count);
    for i in 0..count {
        let base = 8 + i * 8;
        let cnt = be_u32(ctts, base).ok_or(Error::InvalidEdit("truncated ctts"))? as usize;
        let raw = be_u32(ctts, base + 4).ok_or(Error::InvalidEdit("truncated ctts"))?;
        let off = if version == 1 {
            raw as i32
        } else {
            raw.min(i32::MAX as u32) as i32
        };
        if offsets.len().saturating_add(cnt) > MAX_SAMPLES_PER_TRACK {
            return Err(Error::InvalidEdit("ctts exceeds sample limit"));
        }
        for _ in 0..cnt {
            if offsets.len() >= sample_count {
                break;
            }
            offsets.push(off);
        }
    }
    offsets.resize(sample_count, 0);
    Ok(CttsTable { version, offsets })
}

fn slice_video_range(
    table: &SampleTable,
    trim_start: Option<f64>,
    trim_end: Option<f64>,
) -> (usize, usize) {
    let count = table.samples.len();
    if count == 0 {
        return (0, 0);
    }

    let start_idx = match trim_start {
        Some(target) if target > 0.0 => {
            let mut chosen = 0usize;
            if let Some(ref stss) = table.stss {
                for &sample_1based in stss {
                    let idx = (sample_1based as usize).saturating_sub(1);
                    if idx >= count {
                        break;
                    }
                    if table.pts_secs(idx) <= target + 0.001 {
                        chosen = idx;
                    } else {
                        break;
                    }
                }
            } else {
                for idx in 0..count {
                    if table.pts_secs(idx) <= target + 0.001 {
                        chosen = idx;
                    } else {
                        break;
                    }
                }
            }
            chosen
        }
        _ => 0,
    };

    let end_idx = match trim_end {
        Some(target) => {
            let mut last_in_window: Option<usize> = None;
            for idx in start_idx..count {
                if table.pts_secs(idx) < target - 0.0005 {
                    last_in_window = Some(idx);
                }
            }
            last_in_window
                .map_or(start_idx + 1, |last| last + 1)
                .min(count)
        }
        None => count,
    };

    (start_idx, end_idx)
}

fn slice_audio_range(table: &SampleTable, start_secs: f64, end_secs: f64) -> (usize, usize) {
    let count = table.samples.len();
    if count == 0 || end_secs <= start_secs {
        return (0, 0);
    }
    let ts = table.timescale as f64;
    let mut start_idx: Option<usize> = None;
    for idx in 0..count {
        let sample_end = table.pts_secs(idx) + f64::from(table.deltas[idx]) / ts;
        if sample_end > start_secs + 0.0005 {
            start_idx = Some(idx);
            break;
        }
    }
    let Some(start_idx) = start_idx else {
        return (0, 0);
    };
    let mut end_idx = count;
    for idx in start_idx..count {
        if table.pts_secs(idx) >= end_secs - 0.0005 {
            end_idx = idx;
            break;
        }
    }
    if end_idx <= start_idx {
        return (0, 0);
    }
    (start_idx, end_idx)
}

fn coalesce_chunks(
    samples: &[(u64, u32, u32)],
    copy_spans: &mut Vec<CopySpan>,
    rel_offset: &mut u64,
) -> (Vec<ChunkInfo>, Vec<(u32, u32, u32)>) {
    let mut chunks = Vec::new();
    let mut cur_chunk_rel = *rel_offset;
    let mut cur_chunk_samples = 0u32;
    let mut cur_chunk_sdi = 1u32;
    let mut cur_chunk_bytes = 0u64;
    let mut cur_span_start = 0u64;
    let mut cur_span_len = 0u64;

    for &(off, size, sdi) in samples {
        let len = u64::from(size);
        let contiguous = cur_span_len > 0 && off == cur_span_start + cur_span_len;
        let fits = cur_chunk_bytes.saturating_add(len) <= MAX_CHUNK_BYTES;
        let same_sdi = sdi == cur_chunk_sdi;
        if cur_chunk_samples > 0 && (!contiguous || !fits || !same_sdi) {
            copy_spans.push(CopySpan {
                src_offset: cur_span_start,
                len: cur_span_len,
            });
            chunks.push(ChunkInfo {
                samples_in_chunk: cur_chunk_samples,
                sdi: cur_chunk_sdi,
                rel_offset: cur_chunk_rel,
            });
            cur_chunk_rel = *rel_offset;
            cur_chunk_samples = 0;
            cur_chunk_sdi = sdi;
            cur_chunk_bytes = 0;
            cur_span_start = off;
            cur_span_len = len;
        } else if cur_chunk_samples == 0 {
            cur_span_start = off;
            cur_span_len = len;
            cur_chunk_sdi = sdi;
        } else {
            cur_span_len += len;
        }
        cur_chunk_samples += 1;
        cur_chunk_bytes += len;
        *rel_offset += len;
    }
    if cur_chunk_samples > 0 {
        copy_spans.push(CopySpan {
            src_offset: cur_span_start,
            len: cur_span_len,
        });
        chunks.push(ChunkInfo {
            samples_in_chunk: cur_chunk_samples,
            sdi: cur_chunk_sdi,
            rel_offset: cur_chunk_rel,
        });
    }

    // RLE `stsc` entries: (first_chunk_1based, samples_per_chunk, sample_description_index).
    let mut stsc: Vec<(u32, u32, u32)> = Vec::new();
    for (idx, chunk) in chunks.iter().enumerate() {
        let chunk_num = (idx + 1) as u32;
        if stsc
            .last()
            .is_none_or(|&(_, spc, sdi)| spc != chunk.samples_in_chunk || sdi != chunk.sdi)
        {
            stsc.push((chunk_num, chunk.samples_in_chunk, chunk.sdi));
        }
    }
    (chunks, stsc)
}

fn tkhd_duration_of(tkhd: &[u8]) -> Option<u64> {
    let version = *tkhd.first()?;
    match version {
        0 => be_u32(tkhd, 20).map(u64::from),
        1 => Some(u64::from_be_bytes(tkhd.get(28..36)?.try_into().ok()?)),
        _ => None,
    }
}

fn tkhd_stored_dimensions(tkhd: &[u8]) -> Option<(u32, u32)> {
    let version = *tkhd.first()?;
    let dim_offset = match version {
        0 => 76,
        1 => 88,
        _ => return None,
    };
    Some((
        be_u32(tkhd, dim_offset)? >> 16,
        be_u32(tkhd, dim_offset + 4)? >> 16,
    ))
}

fn patch_mdhd_duration(box_body: &mut [u8], duration: u64) {
    let Some(&version) = box_body.first() else {
        return;
    };
    match version {
        0 if box_body.len() >= 20 => {
            // Clamp to u32::MAX - 1 so we never write the indeterminate sentinel (0xFFFF_FFFF).
            box_body[16..20]
                .copy_from_slice(&(duration.min(u64::from(u32::MAX - 1)) as u32).to_be_bytes());
        }
        1 if box_body.len() >= 32 => {
            box_body[24..32].copy_from_slice(&duration.to_be_bytes());
        }
        _ => {}
    }
}

fn patch_tkhd_duration(tkhd: &mut [u8], duration: u64) {
    let Some(&version) = tkhd.first() else {
        return;
    };
    match version {
        0 if tkhd.len() >= 24 => {
            tkhd[20..24]
                .copy_from_slice(&(duration.min(u64::from(u32::MAX - 1)) as u32).to_be_bytes());
        }
        1 if tkhd.len() >= 36 => {
            tkhd[28..36].copy_from_slice(&duration.to_be_bytes());
        }
        _ => {}
    }
}

fn compose_tkhd_matrix(
    tkhd: &[u8],
    stored_w: u32,
    stored_h: u32,
    rotate_quarters: u8,
    mirror_horizontal: bool,
) -> Result<[i32; 9]> {
    let old = matrix_from_tkhd(tkhd).ok_or(Error::InvalidEdit("invalid tkhd matrix"))?;
    let turns = rotate_quarters % 4;
    if turns == 0 && !mirror_horizontal {
        return Ok(old);
    }
    const ONE: i64 = 0x0001_0000;
    // Normalize existing 2x2 components to integer unit signs.
    let norm = |v: i32| -> i64 {
        if v > 0x4000 {
            1
        } else if v < -0x4000 {
            -1
        } else {
            0
        }
    };
    let (mut a1, mut b1, mut c1, mut d1) = (norm(old[0]), norm(old[1]), norm(old[3]), norm(old[4]));
    if (a1, b1, c1, d1) == (0, 0, 0, 0) {
        (a1, b1, c1, d1) = (1, 0, 0, 1);
    }

    // Delta matrix matching `orientation.ts`: clockwise `turns`, then optional flipH.
    let (mut a2, b2, mut c2, d2) = match turns {
        1 => (0i64, 1i64, -1i64, 0i64),
        2 => (-1, 0, 0, -1),
        3 => (0, -1, 1, 0),
        _ => (1, 0, 0, 1),
    };
    if mirror_horizontal {
        a2 = -a2;
        c2 = -c2;
    }

    // M_new = M_delta o M_old:
    // x' = a*x + c*y, y' = b*x + d*y
    let a = a2 * a1 + c2 * b1;
    let b = b2 * a1 + d2 * b1;
    let c = a2 * c1 + c2 * d1;
    let d = b2 * c1 + d2 * d1;

    let w = i64::from(stored_w);
    let h = i64::from(stored_h);
    let corners = [(0, 0), (w, 0), (0, h), (w, h)];
    let min_x = corners
        .iter()
        .map(|&(x, y)| a * x + c * y)
        .min()
        .unwrap_or(0);
    let min_y = corners
        .iter()
        .map(|&(x, y)| b * x + d * y)
        .min()
        .unwrap_or(0);
    let tx = (-min_x).saturating_mul(ONE);
    let ty = (-min_y).saturating_mul(ONE);

    Ok([
        (a * ONE) as i32,
        (b * ONE) as i32,
        0,
        (c * ONE) as i32,
        (d * ONE) as i32,
        0,
        tx.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        ty.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        0x4000_0000,
    ])
}

fn patch_tkhd_matrix(tkhd: &mut [u8], matrix: [i32; 9]) {
    let Some(&version) = tkhd.first() else {
        return;
    };
    let offset = match version {
        0 => 40,
        1 => 52,
        _ => return,
    };
    if tkhd.len() < offset + 36 {
        return;
    }
    for (idx, val) in matrix.iter().enumerate() {
        tkhd[offset + idx * 4..offset + idx * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
}

fn build_moov(
    mvhd_body: &[u8],
    tracks: &[PreparedTrack],
    other_moov_children: &[Vec<u8>],
    movie_timescale: u32,
    mdat_data_start: u64,
    use_co64: bool,
) -> Vec<u8> {
    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&wrap_box(b"mvhd", mvhd_body));

    for track in tracks {
        let mut trak_body = Vec::new();
        trak_body.extend_from_slice(&wrap_box(b"tkhd", &track.raw_tkhd));

        // Preserve original `edts` when not trimming; synthesize clean edit lists when trimming.
        if let Some(ref raw_edts) = track.raw_edts {
            trak_body.extend_from_slice(&wrap_box(b"edts", raw_edts));
        } else if track.is_video && track.first_ctts_offset > 0 && track.table.timescale > 0 {
            let seg_dur = ((u128::from(track.new_media_duration) * u128::from(movie_timescale))
                / u128::from(track.table.timescale))
            .min(u128::from(u64::MAX)) as u64;
            trak_body.extend_from_slice(&build_single_elst(
                seg_dur,
                i64::from(track.first_ctts_offset),
            ));
        } else if !track.is_video
            && (track.audio_elst_media_time.is_some() || track.audio_elst_empty_delay_movie > 0)
            && track.table.timescale > 0
        {
            let seg_dur = ((u128::from(track.new_media_duration) * u128::from(movie_timescale))
                / u128::from(track.table.timescale))
            .min(u128::from(u64::MAX)) as u64;
            let mt = track.audio_elst_media_time.unwrap_or(0);
            if track.audio_elst_empty_delay_movie > 0 {
                trak_body.extend_from_slice(&build_delayed_elst(
                    track.audio_elst_empty_delay_movie,
                    seg_dur,
                    mt,
                ));
            } else {
                trak_body.extend_from_slice(&build_single_elst(seg_dur, mt));
            }
        }

        let stbl_body = build_stbl(track, mdat_data_start, use_co64);
        let mut minf_body = Vec::new();
        for child in &track.other_minf_children {
            minf_body.extend_from_slice(child);
        }
        minf_body.extend_from_slice(&wrap_box(b"stbl", &stbl_body));

        let mut mdia_body = Vec::new();
        mdia_body.extend_from_slice(&wrap_box(b"mdhd", &track.raw_mdhd));
        mdia_body.extend_from_slice(&wrap_box(b"hdlr", &track.raw_hdlr));
        for child in &track.other_mdia_children {
            mdia_body.extend_from_slice(child);
        }
        mdia_body.extend_from_slice(&wrap_box(b"minf", &minf_body));

        trak_body.extend_from_slice(&wrap_box(b"mdia", &mdia_body));
        for child in &track.other_trak_children {
            trak_body.extend_from_slice(child);
        }
        moov_body.extend_from_slice(&wrap_box(b"trak", &trak_body));
    }

    for child in other_moov_children {
        moov_body.extend_from_slice(child);
    }

    wrap_box(b"moov", &moov_body)
}

fn build_stbl(track: &PreparedTrack, mdat_data_start: u64, use_co64: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let table = &track.table;
    let start = track.start_idx;
    let end = track.end_idx;

    out.extend_from_slice(&wrap_box(b"stsd", &table.stsd_body));

    // `stts` (RLE)
    let mut stts_runs: Vec<(u32, u32)> = Vec::new();
    for &delta in &table.deltas[start..end] {
        if let Some(last) = stts_runs.last_mut()
            && last.1 == delta
        {
            last.0 += 1;
        } else {
            stts_runs.push((1, delta));
        }
    }
    let mut stts = Vec::with_capacity(8 + stts_runs.len() * 8);
    stts.extend_from_slice(&0u32.to_be_bytes());
    stts.extend_from_slice(&(stts_runs.len() as u32).to_be_bytes());
    for (cnt, delta) in stts_runs {
        stts.extend_from_slice(&cnt.to_be_bytes());
        stts.extend_from_slice(&delta.to_be_bytes());
    }
    out.extend_from_slice(&wrap_box(b"stts", &stts));

    // `ctts` (RLE)
    if let Some(ref ctts_tbl) = table.ctts {
        let mut runs: Vec<(u32, i32)> = Vec::new();
        for &off in &ctts_tbl.offsets[start..end] {
            if let Some(last) = runs.last_mut()
                && last.1 == off
            {
                last.0 += 1;
            } else {
                runs.push((1, off));
            }
        }
        let mut ctts = Vec::with_capacity(8 + runs.len() * 8);
        ctts.push(ctts_tbl.version);
        ctts.extend_from_slice(&[0, 0, 0]);
        ctts.extend_from_slice(&(runs.len() as u32).to_be_bytes());
        for (cnt, off) in runs {
            ctts.extend_from_slice(&cnt.to_be_bytes());
            ctts.extend_from_slice(&off.to_be_bytes());
        }
        out.extend_from_slice(&wrap_box(b"ctts", &ctts));
    }

    // `stss` (rebased 1-based sync sample indices; keep even when empty so non-intra tracks stay accurate)
    if let Some(ref stss_tbl) = table.stss {
        let rebased: Vec<u32> = stss_tbl
            .iter()
            .filter_map(|&s| {
                let idx = (s as usize).checked_sub(1)?;
                (idx >= start && idx < end).then(|| (idx - start + 1) as u32)
            })
            .collect();
        let mut stss = Vec::with_capacity(8 + rebased.len() * 4);
        stss.extend_from_slice(&0u32.to_be_bytes());
        stss.extend_from_slice(&(rebased.len() as u32).to_be_bytes());
        for s in rebased {
            stss.extend_from_slice(&s.to_be_bytes());
        }
        out.extend_from_slice(&wrap_box(b"stss", &stss));
    }

    // `stsc`
    let mut stsc = Vec::with_capacity(8 + track.stsc_entries.len() * 12);
    stsc.extend_from_slice(&0u32.to_be_bytes());
    stsc.extend_from_slice(&(track.stsc_entries.len() as u32).to_be_bytes());
    for &(first_chunk, spc, sdi) in &track.stsc_entries {
        stsc.extend_from_slice(&first_chunk.to_be_bytes());
        stsc.extend_from_slice(&spc.to_be_bytes());
        stsc.extend_from_slice(&sdi.to_be_bytes());
    }
    out.extend_from_slice(&wrap_box(b"stsc", &stsc));

    // `stsz` (preserve constant sample size if source used constant size)
    let sample_count = (end - start) as u32;
    if table.constant_sample_size > 0 {
        let mut stsz = Vec::with_capacity(12);
        stsz.extend_from_slice(&0u32.to_be_bytes());
        stsz.extend_from_slice(&table.constant_sample_size.to_be_bytes());
        stsz.extend_from_slice(&sample_count.to_be_bytes());
        out.extend_from_slice(&wrap_box(b"stsz", &stsz));
    } else {
        let mut stsz = Vec::with_capacity(12 + (end - start) * 4);
        stsz.extend_from_slice(&0u32.to_be_bytes());
        stsz.extend_from_slice(&0u32.to_be_bytes());
        stsz.extend_from_slice(&sample_count.to_be_bytes());
        for &(_, size, _) in &table.samples[start..end] {
            stsz.extend_from_slice(&size.to_be_bytes());
        }
        out.extend_from_slice(&wrap_box(b"stsz", &stsz));
    }

    // `stco` or `co64`
    if use_co64 {
        let mut co64 = Vec::with_capacity(8 + track.chunks.len() * 8);
        co64.extend_from_slice(&0u32.to_be_bytes());
        co64.extend_from_slice(&(track.chunks.len() as u32).to_be_bytes());
        for chunk in &track.chunks {
            co64.extend_from_slice(&(mdat_data_start + chunk.rel_offset).to_be_bytes());
        }
        out.extend_from_slice(&wrap_box(b"co64", &co64));
    } else {
        let mut stco = Vec::with_capacity(8 + track.chunks.len() * 4);
        stco.extend_from_slice(&0u32.to_be_bytes());
        stco.extend_from_slice(&(track.chunks.len() as u32).to_be_bytes());
        for chunk in &track.chunks {
            stco.extend_from_slice(&((mdat_data_start + chunk.rel_offset) as u32).to_be_bytes());
        }
        out.extend_from_slice(&wrap_box(b"stco", &stco));
    }

    let _ = (track.stored_width, track.stored_height);
    out
}

fn build_single_elst(seg_dur: u64, media_time: i64) -> Vec<u8> {
    let use_v1 = seg_dur > u64::from(u32::MAX - 1)
        || media_time > i64::from(i32::MAX)
        || media_time < i64::from(i32::MIN);
    let mut elst = Vec::with_capacity(if use_v1 { 28 } else { 20 });
    if use_v1 {
        elst.extend_from_slice(&[1, 0, 0, 0]);
        elst.extend_from_slice(&1u32.to_be_bytes());
        elst.extend_from_slice(&seg_dur.to_be_bytes());
        elst.extend_from_slice(&media_time.to_be_bytes());
    } else {
        elst.extend_from_slice(&0u32.to_be_bytes());
        elst.extend_from_slice(&1u32.to_be_bytes());
        elst.extend_from_slice(&(seg_dur as u32).to_be_bytes());
        elst.extend_from_slice(&(media_time as i32).to_be_bytes());
    }
    elst.extend_from_slice(&1u16.to_be_bytes());
    elst.extend_from_slice(&0u16.to_be_bytes());
    wrap_box(b"edts", &wrap_box(b"elst", &elst))
}

fn build_delayed_elst(empty_dur: u64, seg_dur: u64, media_time: i64) -> Vec<u8> {
    let use_v1 = empty_dur > u64::from(u32::MAX - 1)
        || seg_dur > u64::from(u32::MAX - 1)
        || media_time > i64::from(i32::MAX)
        || media_time < i64::from(i32::MIN);
    let mut elst = Vec::with_capacity(if use_v1 { 48 } else { 32 });
    if use_v1 {
        elst.extend_from_slice(&[1, 0, 0, 0]);
        elst.extend_from_slice(&2u32.to_be_bytes());
        elst.extend_from_slice(&empty_dur.to_be_bytes());
        elst.extend_from_slice(&(-1i64).to_be_bytes());
        elst.extend_from_slice(&1u16.to_be_bytes());
        elst.extend_from_slice(&0u16.to_be_bytes());
        elst.extend_from_slice(&seg_dur.to_be_bytes());
        elst.extend_from_slice(&media_time.to_be_bytes());
    } else {
        elst.extend_from_slice(&0u32.to_be_bytes());
        elst.extend_from_slice(&2u32.to_be_bytes());
        elst.extend_from_slice(&(empty_dur as u32).to_be_bytes());
        elst.extend_from_slice(&(-1i32).to_be_bytes());
        elst.extend_from_slice(&1u16.to_be_bytes());
        elst.extend_from_slice(&0u16.to_be_bytes());
        elst.extend_from_slice(&(seg_dur as u32).to_be_bytes());
        elst.extend_from_slice(&(media_time as i32).to_be_bytes());
    }
    elst.extend_from_slice(&1u16.to_be_bytes());
    elst.extend_from_slice(&0u16.to_be_bytes());
    wrap_box(b"edts", &wrap_box(b"elst", &elst))
}

fn wrap_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VideoFormat;
    use crate::video::probe_video;

    struct SyntheticOptions {
        width: u32,
        height: u32,
        matrix: [i32; 9],
        video_samples: usize,
        video_delta: u32,
        video_timescale: u32,
        sync_samples: Vec<u32>,
        ctts_offsets: Option<Vec<i32>>,
        audio_samples: usize,
        audio_const_size: u32,
        audio_delta: u32,
        audio_timescale: u32,
        fragmented: bool,
    }

    impl Default for SyntheticOptions {
        fn default() -> Self {
            Self {
                width: 640,
                height: 360,
                matrix: [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000],
                video_samples: 10,
                video_delta: 1000,
                video_timescale: 1000,
                sync_samples: vec![1, 5, 9],
                ctts_offsets: None,
                audio_samples: 10,
                audio_const_size: 0,
                audio_delta: 1000,
                audio_timescale: 1000,
                fragmented: false,
            }
        }
    }

    fn make_synthetic_mp4(opts: &SyntheticOptions) -> (Vec<u8>, Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let mut v_payloads = Vec::new();
        let mut a_payloads = Vec::new();
        let mut mdat_body = Vec::new();
        let mut v_offsets = Vec::new();
        let mut a_offsets = Vec::new();

        for i in 0..opts.video_samples {
            let payload = vec![0xA0 + (i as u8); 16];
            v_offsets.push(mdat_body.len() as u32);
            mdat_body.extend_from_slice(&payload);
            v_payloads.push(payload);
        }
        for i in 0..opts.audio_samples {
            let size = if opts.audio_const_size > 0 {
                opts.audio_const_size as usize
            } else {
                12
            };
            let payload = vec![0x50 + (i as u8); size];
            a_offsets.push(mdat_body.len() as u32);
            mdat_body.extend_from_slice(&payload);
            a_payloads.push(payload);
        }

        let ftyp = wrap_box(b"ftyp", b"isom\0\0\x02\0isommp42");

        let build_moov_with = |base: u32| -> Vec<u8> {
            let mut mvhd = vec![0u8; 96];
            mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
            let dur = opts.video_samples as u32 * opts.video_delta * 1000 / opts.video_timescale;
            mvhd[16..20].copy_from_slice(&dur.to_be_bytes());

            let make_trak = |id: u32,
                             is_video: bool,
                             ts: u32,
                             delta: u32,
                             offsets: &[u32],
                             payloads: &[Vec<u8>],
                             const_size: u32| {
                let mut tkhd = vec![0u8; 84];
                tkhd[12..16].copy_from_slice(&id.to_be_bytes());
                tkhd[20..24].copy_from_slice(&dur.to_be_bytes());
                if is_video {
                    for (i, v) in opts.matrix.iter().enumerate() {
                        tkhd[40 + i * 4..44 + i * 4].copy_from_slice(&v.to_be_bytes());
                    }
                    tkhd[76..80].copy_from_slice(&(opts.width << 16).to_be_bytes());
                    tkhd[80..84].copy_from_slice(&(opts.height << 16).to_be_bytes());
                } else {
                    tkhd[40..44].copy_from_slice(&0x10000i32.to_be_bytes());
                    tkhd[56..60].copy_from_slice(&0x10000i32.to_be_bytes());
                    tkhd[72..76].copy_from_slice(&0x40000000i32.to_be_bytes());
                }

                let mut mdhd = vec![0u8; 24];
                mdhd[12..16].copy_from_slice(&ts.to_be_bytes());
                mdhd[16..20].copy_from_slice(&(payloads.len() as u32 * delta).to_be_bytes());

                let mut hdlr = vec![0u8; 24];
                hdlr[8..12].copy_from_slice(if is_video { b"vide" } else { b"soun" });

                let mut stsd = vec![0u8; 44];
                stsd[4..8].copy_from_slice(&1u32.to_be_bytes());
                stsd[8..12].copy_from_slice(&36u32.to_be_bytes());
                stsd[12..16].copy_from_slice(if is_video { b"avc1" } else { b"mp4a" });
                if is_video {
                    stsd[40..42].copy_from_slice(&(opts.width as u16).to_be_bytes());
                    stsd[42..44].copy_from_slice(&(opts.height as u16).to_be_bytes());
                }

                let mut stts = Vec::new();
                stts.extend_from_slice(&0u32.to_be_bytes());
                stts.extend_from_slice(&1u32.to_be_bytes());
                stts.extend_from_slice(&(payloads.len() as u32).to_be_bytes());
                stts.extend_from_slice(&delta.to_be_bytes());

                let mut stsc = Vec::new();
                stsc.extend_from_slice(&0u32.to_be_bytes());
                stsc.extend_from_slice(&1u32.to_be_bytes());
                stsc.extend_from_slice(&1u32.to_be_bytes());
                stsc.extend_from_slice(&1u32.to_be_bytes());
                stsc.extend_from_slice(&1u32.to_be_bytes());

                let mut stsz = Vec::new();
                stsz.extend_from_slice(&0u32.to_be_bytes());
                stsz.extend_from_slice(&const_size.to_be_bytes());
                stsz.extend_from_slice(&(payloads.len() as u32).to_be_bytes());
                if const_size == 0 {
                    for p in payloads {
                        stsz.extend_from_slice(&(p.len() as u32).to_be_bytes());
                    }
                }

                let mut stco = Vec::new();
                stco.extend_from_slice(&0u32.to_be_bytes());
                stco.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
                for o in offsets {
                    stco.extend_from_slice(&(base + o).to_be_bytes());
                }

                let mut stbl = Vec::new();
                stbl.extend_from_slice(&wrap_box(b"stsd", &stsd));
                stbl.extend_from_slice(&wrap_box(b"stts", &stts));
                if is_video && let Some(ref ctts_vals) = opts.ctts_offsets {
                    let mut ctts = Vec::new();
                    ctts.push(0);
                    ctts.extend_from_slice(&[0, 0, 0]);
                    ctts.extend_from_slice(&(ctts_vals.len() as u32).to_be_bytes());
                    for &v in ctts_vals {
                        ctts.extend_from_slice(&1u32.to_be_bytes());
                        ctts.extend_from_slice(&(v as u32).to_be_bytes());
                    }
                    stbl.extend_from_slice(&wrap_box(b"ctts", &ctts));
                }
                if is_video && !opts.sync_samples.is_empty() {
                    let mut stss = Vec::new();
                    stss.extend_from_slice(&0u32.to_be_bytes());
                    stss.extend_from_slice(&(opts.sync_samples.len() as u32).to_be_bytes());
                    for &s in &opts.sync_samples {
                        stss.extend_from_slice(&s.to_be_bytes());
                    }
                    stbl.extend_from_slice(&wrap_box(b"stss", &stss));
                }
                stbl.extend_from_slice(&wrap_box(b"stsc", &stsc));
                stbl.extend_from_slice(&wrap_box(b"stsz", &stsz));
                stbl.extend_from_slice(&wrap_box(b"stco", &stco));

                let minf = wrap_box(b"stbl", &stbl);
                let mut mdia = Vec::new();
                mdia.extend_from_slice(&wrap_box(b"mdhd", &mdhd));
                mdia.extend_from_slice(&wrap_box(b"hdlr", &hdlr));
                mdia.extend_from_slice(&wrap_box(b"minf", &minf));

                let mut trak = Vec::new();
                trak.extend_from_slice(&wrap_box(b"tkhd", &tkhd));
                trak.extend_from_slice(&wrap_box(b"mdia", &mdia));
                wrap_box(b"trak", &trak)
            };

            let mut moov = Vec::new();
            moov.extend_from_slice(&wrap_box(b"mvhd", &mvhd));
            moov.extend_from_slice(&make_trak(
                1,
                true,
                opts.video_timescale,
                opts.video_delta,
                &v_offsets,
                &v_payloads,
                0,
            ));
            if opts.audio_samples > 0 {
                moov.extend_from_slice(&make_trak(
                    2,
                    false,
                    opts.audio_timescale,
                    opts.audio_delta,
                    &a_offsets,
                    &a_payloads,
                    opts.audio_const_size,
                ));
            }
            if opts.fragmented {
                moov.extend_from_slice(&wrap_box(b"mvex", &[0u8; 8]));
            }
            wrap_box(b"moov", &moov)
        };

        let mdat_base = ftyp.len() as u32 + build_moov_with(0).len() as u32 + 8;
        let moov = build_moov_with(mdat_base);
        let mdat = wrap_box(b"mdat", &mdat_body);
        let mut out = Vec::new();
        out.extend_from_slice(&ftyp);
        out.extend_from_slice(&moov);
        out.extend_from_slice(&mdat);
        (out, v_payloads, a_payloads)
    }

    fn read_track_payloads(path: &Path, is_video: bool) -> Vec<Vec<u8>> {
        let mut file = File::open(path).unwrap();
        let file_size = file.metadata().unwrap().len();
        let tops = read_top_boxes(&mut file, file_size).unwrap();
        let moov_top = tops.into_iter().find(|b| &b.kind == b"moov").unwrap();
        let moov = read_box_bytes(&mut file, moov_top, MAX_VIDEO_MOOV_BYTES).unwrap();
        for item in boxes(&moov[moov_top.header_len as usize..]) {
            if &item.kind != b"trak" {
                continue;
            }
            let mdia = find(item.body, b"mdia").unwrap();
            let handler = find(mdia, b"hdlr").and_then(parse_hdlr_type).unwrap();
            if (is_video && &handler == b"vide") || (!is_video && &handler == b"soun") {
                let stbl = find(find(mdia, b"minf").unwrap(), b"stbl").unwrap();
                let tbl =
                    parse_sample_table(stbl, is_video, 1000, 1000, ElstInfo::default(), file_size)
                        .unwrap();
                let mut out = Vec::new();
                for (off, sz, _) in tbl.samples {
                    file.seek(SeekFrom::Start(off)).unwrap();
                    let mut buf = vec![0u8; sz as usize];
                    file.read_exact(&mut buf).unwrap();
                    out.push(buf);
                }
                return out;
            }
        }
        Vec::new()
    }

    #[test]
    fn probes_upright_rotated_and_fragmented_mp4() {
        let dir = tempfile::tempdir().unwrap();
        let upright_path = dir.path().join("u.mp4");
        let (bytes, _, _) = make_synthetic_mp4(&SyntheticOptions::default());
        std::fs::write(&upright_path, &bytes).unwrap();
        let probe = probe_video(&upright_path, VideoFormat::Mp4).unwrap();
        assert_eq!(
            (probe.width, probe.height, probe.orientation),
            (640, 360, 1)
        );
        assert!(probe.info.editable);
        assert!(probe.info.has_audio);
        assert_eq!(probe.info.video_codec.as_deref(), Some("H.264"));
        assert_eq!(probe.info.audio_codec.as_deref(), Some("AAC"));
        assert_eq!(probe.info.keyframes, vec![0.0, 4.0, 8.0]);

        let rot90 = [0, 0x10000, 0, -0x10000, 0, 0, 0, 0, 0x40000000];
        let rot_path = dir.path().join("r.mp4");
        let (rot_bytes, _, _) = make_synthetic_mp4(&SyntheticOptions {
            matrix: rot90,
            ..Default::default()
        });
        std::fs::write(&rot_path, &rot_bytes).unwrap();
        let rprobe = probe_video(&rot_path, VideoFormat::Mp4).unwrap();
        assert_eq!(
            (rprobe.width, rprobe.height, rprobe.orientation),
            (360, 640, 6)
        );

        let frag_path = dir.path().join("f.mp4");
        let (frag_bytes, _, _) = make_synthetic_mp4(&SyntheticOptions {
            fragmented: true,
            ..Default::default()
        });
        std::fs::write(&frag_path, &frag_bytes).unwrap();
        let fprobe = probe_video(&frag_path, VideoFormat::Mp4).unwrap();
        assert!(!fprobe.info.editable);
    }

    #[test]
    fn lossless_trim_snaps_to_keyframe_and_preserves_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.mp4");
        let dst = dir.path().join("dst.mp4");
        let (bytes, v_payloads, a_payloads) = make_synthetic_mp4(&SyntheticOptions {
            ctts_offsets: Some(vec![200, 0, 100, 0, 200, 0, 100, 0, 200, 0]),
            audio_const_size: 8,
            ..Default::default()
        });
        std::fs::write(&src, &bytes).unwrap();

        let plan = VideoEditPlan {
            trim_start_secs: Some(5.5), // snaps back to keyframe index 4 (t = 4.0s)
            trim_end_secs: Some(8.0),   // stops before index 8
            ..Default::default()
        };
        let mut out_file = File::create(&dst).unwrap();
        let res = apply_video_edit(&src, &plan, &mut out_file).unwrap();
        drop(out_file);

        assert!((res.actual_start_secs - 4.2).abs() < 0.01);
        assert!((res.actual_end_secs - 8.0).abs() < 0.01);
        assert!(res.has_audio);

        let kept_v = read_track_payloads(&dst, true);
        let kept_a = read_track_payloads(&dst, false);
        assert_eq!(kept_v, v_payloads[4..8].to_vec());
        assert_eq!(kept_a, a_payloads[4..8].to_vec());

        // Re-probe verifies `elst` was written for the positive initial `ctts` offset.
        let mut f = File::open(&dst).unwrap();
        let len = f.metadata().unwrap().len();
        let moov_top = read_top_boxes(&mut f, len)
            .unwrap()
            .into_iter()
            .find(|b| &b.kind == b"moov")
            .unwrap();
        let moov = read_box_bytes(&mut f, moov_top, MAX_VIDEO_MOOV_BYTES).unwrap();
        assert!(
            find(&moov[moov_top.header_len as usize..], b"trak")
                .and_then(|t| find(t, b"edts"))
                .is_some()
        );
    }

    #[test]
    fn lossless_rotate_flip_and_mute_compose_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.mp4");
        let dst = dir.path().join("dst.mp4");
        // Start with a 90° CW phone video (640x360 stored -> 360x640 display).
        let rot90 = [0, 0x10000, 0, -0x10000, 0, 0, 0, 0, 0x40000000];
        let (bytes, v_payloads, _) = make_synthetic_mp4(&SyntheticOptions {
            matrix: rot90,
            ..Default::default()
        });
        std::fs::write(&src, &bytes).unwrap();

        // Rotate another 90° CW -> 180° total (display back to 640x360), and strip audio.
        let plan = VideoEditPlan {
            rotate_quarters: 1,
            mirror_horizontal: false,
            mute_audio: true,
            ..Default::default()
        };
        let mut out_file = File::create(&dst).unwrap();
        let res = apply_video_edit(&src, &plan, &mut out_file).unwrap();
        drop(out_file);

        assert_eq!((res.width, res.height), (640, 360));
        assert!(!res.has_audio);
        let probe = probe_video(&dst, VideoFormat::Mp4).unwrap();
        assert_eq!(probe.orientation, 3);
        assert!(!probe.info.has_audio);
        assert_eq!(read_track_payloads(&dst, true), v_payloads);
        assert!(read_track_payloads(&dst, false).is_empty());

        // Horizontal flip on upright 640x360 -> EXIF 2.
        let dst_flip = dir.path().join("flip.mp4");
        let mut f2 = File::create(&dst_flip).unwrap();
        let (u_bytes, _, _) = make_synthetic_mp4(&SyntheticOptions::default());
        std::fs::write(&src, &u_bytes).unwrap();
        apply_video_edit(
            &src,
            &VideoEditPlan {
                mirror_horizontal: true,
                ..Default::default()
            },
            &mut f2,
        )
        .unwrap();
        assert_eq!(
            probe_video(&dst_flip, VideoFormat::Mp4)
                .unwrap()
                .orientation,
            2
        );
    }

    #[test]
    fn rejects_fragmented_mp4_and_invalid_trim() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("frag.mp4");
        let dst = dir.path().join("out.mp4");
        let (bytes, _, _) = make_synthetic_mp4(&SyntheticOptions {
            fragmented: true,
            ..Default::default()
        });
        std::fs::write(&src, &bytes).unwrap();
        let mut f = File::create(&dst).unwrap();
        assert!(matches!(
            apply_video_edit(&src, &VideoEditPlan::default(), &mut f),
            Err(Error::InvalidEdit(_))
        ));

        let (ok_bytes, _, _) = make_synthetic_mp4(&SyntheticOptions::default());
        std::fs::write(&src, &ok_bytes).unwrap();
        assert!(matches!(
            apply_video_edit(
                &src,
                &VideoEditPlan {
                    trim_start_secs: Some(5.0),
                    trim_end_secs: Some(2.0),
                    ..Default::default()
                },
                &mut f
            ),
            Err(Error::InvalidEdit(_))
        ));
    }

    #[test]
    fn probes_minimal_webm() {
        fn ebml_elem(id: &[u8], body: &[u8]) -> Vec<u8> {
            let mut out = id.to_vec();
            out.push(0x80 | body.len() as u8);
            out.extend_from_slice(body);
            out
        }
        let header_body = [
            ebml_elem(&[0x42, 0x86], &[1]),
            ebml_elem(&[0x42, 0x82], b"webm"),
        ]
        .concat();
        let ebml_hdr = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &header_body);

        let info_body = [
            ebml_elem(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
            ebml_elem(&[0x44, 0x89], &5000.0f64.to_be_bytes()),
        ]
        .concat();
        let video_body = [
            ebml_elem(&[0xB0], &1280u16.to_be_bytes()),
            ebml_elem(&[0xBA], &720u16.to_be_bytes()),
        ]
        .concat();
        let v_track = [
            ebml_elem(&[0x83], &[1]),
            ebml_elem(&[0x86], b"V_VP9"),
            ebml_elem(&[0x23, 0xE3, 0x83], &33_333_333u32.to_be_bytes()),
            ebml_elem(&[0xE0], &video_body),
        ]
        .concat();
        let tracks_body = ebml_elem(&[0xAE], &v_track);
        let seg_body = [
            ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body),
            ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &tracks_body),
        ]
        .concat();
        let seg = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &seg_body);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.webm");
        std::fs::write(&path, [ebml_hdr, seg].concat()).unwrap();
        let probe = probe_video(&path, VideoFormat::Webm).unwrap();
        assert_eq!((probe.width, probe.height), (1280, 720));
        assert_eq!(probe.info.video_codec.as_deref(), Some("VP9"));
        assert!((probe.info.duration_secs - 5.0).abs() < 0.01);
        assert!((probe.info.fps - 30.0).abs() < 0.1);
        assert!(!probe.info.editable);
    }

    #[test]
    fn probes_webm_with_8byte_unknown_size_segment_and_rejects_nan_duration() {
        fn ebml_elem(id: &[u8], body: &[u8]) -> Vec<u8> {
            let mut out = id.to_vec();
            out.push(0x80 | body.len() as u8);
            out.extend_from_slice(body);
            out
        }
        let header_body = [
            ebml_elem(&[0x42, 0x86], &[1]),
            ebml_elem(&[0x42, 0x82], b"webm"),
        ]
        .concat();
        let ebml_hdr = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &header_body);
        let info_body = [
            ebml_elem(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
            ebml_elem(&[0x44, 0x89], &f64::NAN.to_be_bytes()),
        ]
        .concat();
        let video_body = [
            ebml_elem(&[0xB0], &640u16.to_be_bytes()),
            ebml_elem(&[0xBA], &360u16.to_be_bytes()),
        ]
        .concat();
        let v_track = [
            ebml_elem(&[0x83], &[1]),
            ebml_elem(&[0x86], b"V_VP8"),
            ebml_elem(&[0xE0], &video_body),
        ]
        .concat();
        let mut seg = vec![
            0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ];
        seg.extend_from_slice(&ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info_body));
        seg.extend_from_slice(&ebml_elem(
            &[0x16, 0x54, 0xAE, 0x6B],
            &ebml_elem(&[0xAE], &v_track),
        ));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stream.webm");
        std::fs::write(&path, [ebml_hdr, seg].concat()).unwrap();
        let probe = probe_video(&path, VideoFormat::Webm).unwrap();
        assert_eq!((probe.width, probe.height), (640, 360));
        assert_eq!(probe.info.video_codec.as_deref(), Some("VP8"));
        assert_eq!(probe.info.duration_secs, 0.0);
    }

    #[test]
    fn rejects_crafted_oversized_stsc_stco_co64_counts_without_oom() {
        let mut bad = vec![0, 0, 0, 0];
        bad.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(parse_stsc(&bad), Err(Error::InvalidEdit(_))));
        assert!(matches!(parse_stco(&bad), Err(Error::InvalidEdit(_))));
        assert!(matches!(parse_co64(&bad), Err(Error::InvalidEdit(_))));
        let mut bad_stsz = vec![0, 0, 0, 0, 0, 0, 0, 0];
        bad_stsz.extend_from_slice(&1000u32.to_be_bytes());
        assert!(matches!(parse_stsz(&bad_stsz), Err(Error::InvalidEdit(_))));
    }

    #[test]
    fn all_intra_stts_u32_max_completes_without_hanging() {
        let mut stts = vec![0, 0, 0, 0];
        stts.extend_from_slice(&1u32.to_be_bytes());
        stts.extend_from_slice(&u32::MAX.to_be_bytes());
        stts.extend_from_slice(&u32::MAX.to_be_bytes());
        let stts_box = wrap_box(b"stts", &stts);
        let ftyp = wrap_box(b"ftyp", b"isom\0\0\0\0isom");
        let mut mvhd = vec![0u8; 96];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        let mut mdhd = vec![0u8; 20];
        mdhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        let mut hdlr = vec![0u8; 20];
        hdlr[8..12].copy_from_slice(b"vide");
        let stbl = stts_box;
        let mdia = [
            wrap_box(b"mdhd", &mdhd),
            wrap_box(b"hdlr", &hdlr),
            wrap_box(b"minf", &wrap_box(b"stbl", &stbl)),
        ]
        .concat();
        let moov = wrap_box(
            b"moov",
            &[wrap_box(b"mvhd", &mvhd), wrap_box(b"trak", &mdia)].concat(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hang.mp4");
        std::fs::write(&path, [ftyp, moov].concat()).unwrap();
        let probe = probe_video(&path, VideoFormat::Mp4).unwrap();
        assert!(probe.info.keyframes.len() <= 2048);
        assert!(!probe.info.editable);
    }

    #[test]
    fn preserves_pcm_sowt_audio_bytes_and_drops_out_of_window_audio() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("pcm.mp4");
        let dst = dir.path().join("pcm_out.mp4");
        // Audio has only 3 samples (t=0..3s); trimming video to [5s, 8s] drops audio cleanly.
        let (bytes, v_payloads, _) = make_synthetic_mp4(&SyntheticOptions {
            audio_samples: 3,
            ..Default::default()
        });
        std::fs::write(&src, &bytes).unwrap();
        let mut out = File::create(&dst).unwrap();
        let res = apply_video_edit(
            &src,
            &VideoEditPlan {
                trim_start_secs: Some(5.0),
                trim_end_secs: Some(8.0),
                ..Default::default()
            },
            &mut out,
        )
        .unwrap();
        drop(out);
        assert!(!res.has_audio);
        assert_eq!(read_track_payloads(&dst, true), v_payloads[4..8].to_vec());
        assert!(read_track_payloads(&dst, false).is_empty());

        // QuickTime PCM (`sowt`, v0, 2ch 16-bit = 4 bytes/frame) resolves `stsz.sample_size = 1`.
        let mut stsd = vec![0u8; 44];
        stsd[7] = 1; // entry_count = 1
        stsd[8..12].copy_from_slice(&36u32.to_be_bytes());
        stsd[12..16].copy_from_slice(b"sowt");
        // entry starts at offset 8; version=0 at 24..26; channels=2 at 32..34; bits=16 at 34..36
        stsd[32..34].copy_from_slice(&2u16.to_be_bytes());
        stsd[34..36].copy_from_slice(&16u16.to_be_bytes());
        assert_eq!(audio_sample_byte_size(&stsd, 1).unwrap(), 4);
    }

    #[test]
    fn coalesce_chunks_preserves_sample_description_index() {
        let samples = vec![(0u64, 10u32, 1u32), (10, 10, 1), (20, 10, 2), (30, 10, 2)];
        let mut spans = Vec::new();
        let mut rel = 0u64;
        let (chunks, stsc) = coalesce_chunks(&samples, &mut spans, &mut rel);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].sdi, 1);
        assert_eq!(chunks[1].sdi, 2);
        assert_eq!(stsc, vec![(1, 2, 1), (2, 2, 2)]);
    }

    #[test]
    fn rotate_only_preserves_existing_edts_box() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("trimmed_orig.mp4");
        let dst = dir.path().join("rotated.mp4");
        let (mut bytes, _, _) = make_synthetic_mp4(&SyntheticOptions::default());
        // Insert a synthetic `edts/elst` into the first `trak` by rebuilding with a helper.
        let mut f = std::io::Cursor::new(&bytes);
        let len = bytes.len() as u64;
        let mut f_disk = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f_disk, &bytes).unwrap();
        let tops = read_top_boxes(f_disk.as_file_mut(), len).unwrap();
        let ftyp_top = tops[0];
        let moov_top = tops[1];
        let mdat_top = tops[2];
        let ftyp = read_box_bytes(f_disk.as_file_mut(), ftyp_top, 1024).unwrap();
        let moov_raw =
            read_box_bytes(f_disk.as_file_mut(), moov_top, MAX_VIDEO_MOOV_BYTES).unwrap();
        let mdat = read_box_bytes(f_disk.as_file_mut(), mdat_top, MAX_VIDEO_MOOV_BYTES).unwrap();
        let _ = &mut f;

        let elst_box = build_single_elst(2000, 1000);
        let mut new_moov_body = Vec::new();
        let mut patched_once = false;
        for b in boxes(&moov_raw[moov_top.header_len as usize..]) {
            if &b.kind == b"trak" && !patched_once {
                patched_once = true;
                let mut tb = b.body.to_vec();
                tb.extend_from_slice(&elst_box);
                new_moov_body.extend_from_slice(&wrap_box(b"trak", &tb));
            } else {
                new_moov_body.extend_from_slice(&wrap_box(&b.kind, b.body));
            }
        }
        let old_moov_len = moov_top.size as i64;
        let new_moov = wrap_box(b"moov", &new_moov_body);
        let delta = new_moov.len() as i64 - old_moov_len;
        // Shift stco offsets by delta.
        let mut final_moov = new_moov;
        fn shift_stco(buf: &mut [u8], delta: i64) {
            let mut pos = 0usize;
            while pos + 8 <= buf.len() {
                let sz = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]])
                    as usize;
                if sz < 8 || pos + sz > buf.len() {
                    break;
                }
                let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
                if &kind == b"stco" {
                    let count = u32::from_be_bytes([
                        buf[pos + 12],
                        buf[pos + 13],
                        buf[pos + 14],
                        buf[pos + 15],
                    ]) as usize;
                    for i in 0..count {
                        let o = pos + 16 + i * 4;
                        let v = u32::from_be_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
                        let nv = (i64::from(v) + delta) as u32;
                        buf[o..o + 4].copy_from_slice(&nv.to_be_bytes());
                    }
                } else if matches!(&kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl") {
                    shift_stco(&mut buf[pos + 8..pos + sz], delta);
                }
                pos += sz;
            }
        }
        shift_stco(&mut final_moov, delta);
        bytes = [ftyp, final_moov, mdat].concat();
        std::fs::write(&src, &bytes).unwrap();

        let mut out = File::create(&dst).unwrap();
        apply_video_edit(
            &src,
            &VideoEditPlan {
                rotate_quarters: 1,
                ..Default::default()
            },
            &mut out,
        )
        .unwrap();
        drop(out);

        let mut rf = File::open(&dst).unwrap();
        let rlen = rf.metadata().unwrap().len();
        let rmoov_top = read_top_boxes(&mut rf, rlen)
            .unwrap()
            .into_iter()
            .find(|b| &b.kind == b"moov")
            .unwrap();
        let rmoov = read_box_bytes(&mut rf, rmoov_top, MAX_VIDEO_MOOV_BYTES).unwrap();
        let trak = find(&rmoov[rmoov_top.header_len as usize..], b"trak").unwrap();
        let edts = find(trak, b"edts").expect("edts must be preserved on rotate-only");
        let elst = find(edts, b"elst").unwrap();
        let info = parse_elst_info(elst).unwrap();
        assert_eq!(info.media_time, 1000);
    }
}
