//! The OCR engine: its ONNX Runtime sessions, and the pipeline one picture
//! runs through (DESIGN.md §6.9).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use image::{DynamicImage, RgbImage};
use ort::environment::Environment;
use ort::ep;
use ort::session::{Session, SessionOutputs};
use ort::value::TensorRef;

use super::chains::{self, ChainLine};
use super::geometry::{
    Choice, PageSense, Reading, needs_another_reading, pick_reading, read_best_way, rect_along,
};
use super::gutters::{self, GutterLine};
use super::ink::{self, LineInk};
use super::layout::{self, LayoutBlock};
use super::order;
use super::postprocess::{
    self, DbBox, SmallRegion, ceil_clamp, distance, floor_clamp, is_small_line, line_rect,
    may_hold_small_lines, merge_line_views, reach_small_lines, round_clamp, small_line_regions,
    split_box_at_bands,
};
use super::raster::{self, Normalize, Rect};
use super::rules;
use super::{OcrBlock, OcrDocument, OcrError, OcrLine, OcrModels, OcrOptions, OcrTimings, trim};
use crate::runtime;

/// Detection runs at most this many pixels a side.
const DET_MAX_SIDE: i32 = 960;

/// A region of small text larger than one detection tile is read in bands
/// this tall, which the detector takes at the picture's own scale.
const SMALL_TEXT_BAND: i32 = 320;

/// Lines are read at this height.
const REC_HEIGHT: u32 = 48;

/// The detection map is binarized above this probability.
const DET_THRESHOLD: f64 = 0.2;

/// A gap this many line heights wide ends a line: wider than word spaces, as
/// wide as the narrowest gutter [`gutters::gutter_cuts`] takes. Across lines
/// it ends a block: wider than the space between its lines.
const LINE_GAP: f64 = 1.2;

/// The most threads [`default_threads`] gives one model run.
const MAX_DEFAULT_THREADS: usize = 8;

/// The threads one model run uses when [`OcrOptions::threads`] is 0: the
/// hardware threads, at most [`MAX_DEFAULT_THREADS`].
///
/// ONNX Runtime's own default (one thread a physical core) is far slower on
/// large desktop CPUs: on a 32-thread Core i9-13900K it took 0.6–0.9 s a
/// screenshot where 8 threads took 0.09–0.20 s and 4 threads 0.11–0.27 s
/// (docs/perf/p5.md), as the small per-line runs pay for waking dozens of
/// threads, efficiency cores among them. buddy measured fewer threads only
/// slower on a 10-core desktop (31 s for its evaluation set at its default,
/// 34 s at four, 45 s at two), so the cap is no lower than needed.
pub fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_DEFAULT_THREADS)
}

/// PP-OCRv6 detection and recognition, the optional Korean recognizer and
/// layout model, with sessions created once and reused. One picture is read
/// at a time; [`OcrEngine::recognize`] from several threads waits its turn.
///
/// Sessions run with ONNX Runtime's CPU memory arena off and its threads
/// sleeping between runs, as buddy runs them: buddy measured the arena
/// keeping 681 MB at peak where freeing it kept 405 MB, for 6 % more time
/// (one 6,000 px line's output alone is 56 MB), and spinning threads using
/// 615 s of CPU for 31 s of OCR where sleeping ones used 184 s for 29 s.
pub struct OcrEngine {
    sessions: Mutex<Sessions>,
    /// The recognizer's classes: the CTC blank, the dictionary, and the
    /// space PP-OCR appends.
    dict: Vec<String>,
    korean: Option<(PathBuf, Vec<String>)>,
    threads: usize,
}

struct Sessions {
    det: Session,
    rec: Session,
    layout: Option<Session>,
    /// The Korean recognizer, loaded the first time a line needs it.
    korean: Option<Session>,
    /// Whether the Korean recognizer failed to load: it is then left out for
    /// the engine's life, and lines are read by the general one only.
    korean_failed: bool,
}

impl OcrEngine {
    /// Loads the dictionaries and creates the detection, recognition and
    /// layout sessions. The Korean recognizer is used only when both of its
    /// files are given, and loaded when a line first needs it.
    /// [`crate::runtime::load`] must have succeeded first.
    pub fn new(models: &OcrModels, options: &OcrOptions) -> Result<Self, OcrError> {
        let environment = runtime::environment().ok_or(OcrError::RuntimeNotLoaded)?;
        let threads = if options.threads == 0 {
            default_threads()
        } else {
            options.threads
        };
        let dict = read_dict(&models.dict)?;
        let korean = match (&models.korean_rec, &models.korean_dict) {
            (Some(rec), Some(dict)) => Some((rec.clone(), read_dict(dict)?)),
            _ => None,
        };
        let sessions = Sessions {
            det: open_session(&environment, threads, &models.det)?,
            rec: open_session(&environment, threads, &models.rec)?,
            layout: models
                .layout
                .as_deref()
                .map(|path| open_session(&environment, threads, path))
                .transpose()?,
            korean: None,
            korean_failed: false,
        };
        Ok(Self {
            sessions: Mutex::new(sessions),
            dict,
            korean,
            threads,
        })
    }

    /// Reads `image`, decoded upright. Returns [`OcrError::Cancelled`] soon
    /// after `cancel` is set: it is checked between model runs.
    pub fn recognize(
        &self,
        image: &DynamicImage,
        cancel: &AtomicBool,
    ) -> Result<OcrDocument, OcrError> {
        self.recognize_timed(image, cancel)
            .map(|(document, _)| document)
    }

    /// [`Self::recognize`], with how long each stage took.
    pub fn recognize_timed(
        &self,
        image: &DynamicImage,
        cancel: &AtomicBool,
    ) -> Result<(OcrDocument, OcrTimings), OcrError> {
        let started = Instant::now();
        let src = raster::flatten(image);
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let mut run = Run {
            engine: self,
            sessions: &mut sessions,
            src: &src,
            cancel,
            page: PageSense::default(),
        };
        run.document(started)
    }
}

/// The recognizer's classes from a dictionary file, one character a line:
/// the CTC blank first, and the space PP-OCR's recognizers append last.
fn read_dict(path: &Path) -> Result<Vec<String>, OcrError> {
    let text = fs::read_to_string(path).map_err(|source| OcrError::Dictionary {
        path: path.to_path_buf(),
        source,
    })?;
    let mut dict = vec!["<blank>".to_owned()];
    dict.extend(text.lines().map(str::to_owned));
    dict.push(" ".to_owned());
    Ok(dict)
}

fn open_session(
    environment: &Environment,
    threads: usize,
    path: &Path,
) -> Result<Session, OcrError> {
    let build = || -> ort::Result<Session> {
        Session::builder(environment)?
            .with_execution_providers([ep::CPU::default().with_arena_allocator(false).build()])?
            .with_intra_threads(threads)?
            .with_intra_op_spinning(false)?
            .with_inter_op_spinning(false)?
            .commit_from_file(path)
    };
    build().map_err(|source| OcrError::Model {
        path: path.to_path_buf(),
        source,
    })
}

/// Runs `session` on one 1 × 3 × height × width input.
fn infer<'s>(
    session: &'s mut Session,
    input: &[f32],
    width: u32,
    height: u32,
) -> Result<SessionOutputs<'s>, OcrError> {
    let tensor = TensorRef::from_array_view(([1, 3, height as usize, width as usize], input))
        .map_err(OcrError::Inference)?;
    session
        .run(ort::inputs![tensor])
        .map_err(OcrError::Inference)
}

/// The first output of `outputs` as f32 values with its shape, at least
/// `len` of them.
fn first_output<'a>(
    outputs: &'a SessionOutputs<'_>,
    len: usize,
) -> Result<(&'a [i64], &'a [f32]), OcrError> {
    let (shape, data) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(OcrError::Inference)?;
    if data.len() < len {
        return Err(OcrError::Inference(ort::Error::new(format!(
            "model output {shape} is smaller than expected"
        ))));
    }
    Ok((&shape[..], data))
}

/// Detected lines, in map pixels, and how many picture pixels a map pixel
/// covers across (`sx`) and down (`sy`).
struct Detection {
    lines: Vec<DbBox>,
    sx: f64,
    sy: f64,
    /// For lines in picture pixels already (a picture detected in strips,
    /// `sx` and `sy` 1), how many picture pixels one pixel of the maps they
    /// were found on took: the small-text pass needs it. 1 for lines in map
    /// pixels.
    map_scale: f64,
}

/// The pixels a line is read from: a rectangle of the picture, or a strip
/// sampled along the line's axis.
enum Crop {
    Rect(Rect),
    Strip(RgbImage),
}

/// One line as read: its reading, the turn that reads it upright, and, when
/// it was read down its height as a column, the column's corners in map
/// pixels as it reads.
struct LineRead {
    reading: Reading,
    angle: f64,
    column: Option<[f64; 8]>,
    ink: Option<LineInk>,
}

/// A line read and placed, before the lines are ordered.
struct RawLine {
    text: String,
    confidence: f64,
    angle: f64,
    corners: [[f64; 2]; 4],
    /// Normalized corners along the line's slant for non-level lines; `None`
    /// for level lines.
    quad: Option<[f64; 8]>,
    /// The padded rectangle as fractions of the picture: left, top, width,
    /// height.
    rect: [f64; 4],
    ink: Option<LineInk>,
}

/// Covers an axis `length` long with strips `span` long, overlapping by
/// `overlap` (an eighth of the span, at least 64, when not given; at most
/// half the span) and always advancing: (start, length) pairs.
fn strips(span: i32, length: i32, overlap: Option<i32>) -> (Vec<(i32, i32)>, i32) {
    let overlap = overlap
        .unwrap_or_else(|| (span / 8).max(64))
        .clamp(0, span / 2);
    let step = (span - overlap).max(1);
    let mut out = Vec::new();
    let mut top = 0;
    while top < length {
        let height = span.min(length - top);
        out.push((top, height));
        if top + height >= length {
            break;
        }
        top += step;
    }
    (out, overlap)
}

/// Whether the centre of `f` lies in `k`, `k` scaled by (`kx`, `ky`).
fn centred_in(f: &DbBox, k: &DbBox, kx: f64, ky: f64) -> bool {
    let cx = f64::from(f.left + f.right + 1) / 2.0;
    let cy = f64::from(f.top + f.bottom + 1) / 2.0;
    cx >= f64::from(k.left) * kx
        && cx <= f64::from(k.right + 1) * kx
        && cy >= f64::from(k.top) * ky
        && cy <= f64::from(k.bottom + 1) * ky
}

/// The share of `a`'s area that `b` covers.
fn intersection_ratio(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let left = a[0].max(b[0]);
    let top = a[1].max(b[1]);
    let right = (a[0] + a[2]).min(b[0] + b[2]);
    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
    let intersection = (right - left).max(0.0) * (bottom - top).max(0.0);
    let area = a[2] * a[3];
    if area <= 0.0 {
        0.0
    } else {
        intersection / area
    }
}

fn clamp_unit_rect(r: &[f64; 4]) -> [f64; 4] {
    let left = r[0].clamp(0.0, 1.0);
    let top = r[1].clamp(0.0, 1.0);
    let right = (r[0] + r[2]).clamp(0.0, 1.0);
    let bottom = (r[1] + r[3]).clamp(0.0, 1.0);
    [left, top, (right - left).max(0.0), (bottom - top).max(0.0)]
}

/// A line's rectangle along its axis, corners as it reads, padded as
/// [`line_rect`] pads a level line's box: 15 % of its height at each end,
/// 8 % above and 12 % below. The detector's rectangle hugs the text, so
/// unpadded its outline would cut through the ink of a tilted line.
fn pad_along(c: [[f64; 2]; 4]) -> [[f64; 2]; 4] {
    let along = [c[1][0] - c[0][0], c[1][1] - c[0][1]];
    let across = [c[3][0] - c[0][0], c[3][1] - c[0][1]];
    let length = along[0].hypot(along[1]);
    let thickness = across[0].hypot(across[1]);
    if length < 1e-9 || thickness < 1e-9 {
        return c;
    }
    let u = [along[0] / length, along[1] / length];
    let v = [across[0] / thickness, across[1] / thickness];
    let (end, above, below) = (0.15 * thickness, 0.08 * thickness, 0.12 * thickness);
    let at = |p: [f64; 2], a: f64, b: f64| [p[0] + u[0] * a + v[0] * b, p[1] + u[1] * a + v[1] * b];
    [
        at(c[0], -end, -above),
        at(c[1], end, -above),
        at(c[2], end, below),
        at(c[3], -end, below),
    ]
}

fn union_rects<'a>(rects: impl IntoIterator<Item = &'a [f64; 4]>) -> [f64; 4] {
    let mut rects = rects.into_iter();
    let Some(first) = rects.next() else {
        return [0.0; 4];
    };
    let (mut left, mut top, mut right, mut bottom) =
        (first[0], first[1], first[0] + first[2], first[1] + first[3]);
    for r in rects {
        left = left.min(r[0]);
        top = top.min(r[1]);
        right = right.max(r[0] + r[2]);
        bottom = bottom.max(r[1] + r[3]);
    }
    [left, top, right - left, bottom - top]
}

/// One picture being read.
struct Run<'a> {
    engine: &'a OcrEngine,
    sessions: &'a mut Sessions,
    src: &'a RgbImage,
    cancel: &'a AtomicBool,
    /// What the picture's lines have shown so far about how it reads.
    page: PageSense,
}

impl Run<'_> {
    fn check(&self) -> Result<(), OcrError> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(OcrError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn width(&self) -> i32 {
        self.src.width() as i32
    }

    fn height(&self) -> i32 {
        self.src.height() as i32
    }

    fn document(&mut self, started: Instant) -> Result<(OcrDocument, OcrTimings), OcrError> {
        let (w, h) = (self.width(), self.height());
        let empty = || OcrDocument {
            width: w as u32,
            height: h as u32,
            lines: Vec::new(),
            blocks: Vec::new(),
        };
        let mut timings = OcrTimings::default();
        // A picture with no pixels holds no text, and nothing below can crop
        // from it.
        if w == 0 || h == 0 {
            return Ok((empty(), timings));
        }
        let detection = self.detect_lines()?;
        let detected = self.with_small_lines_found(&detection)?;
        timings.detect = started.elapsed();
        if detected.is_empty() {
            return Ok((empty(), timings));
        }

        let clock = Instant::now();
        let mut raw_lines = Vec::new();
        for (b, sx, sy) in &detected {
            let (b, sx, sy) = (b, *sx, *sy);
            let Some(read) = self.read_line(b, sx, sy)? else {
                continue;
            };
            timings.lines += 1;
            let text = trim(&read.reading.text);
            if text.is_empty() {
                continue;
            }
            let Some((x, y, rw, rh)) = line_rect(b, sx, sy, w, h) else {
                continue;
            };
            // The corners as the line reads: read upside down, the strip's
            // top-left is the far corner (a column read down its height has
            // its corners in order already).
            let order = if read.column.is_some() || read.angle == b.angle {
                [0, 2, 4, 6]
            } else {
                [4, 6, 0, 2]
            };
            let (corners, quad) = match read.column.or(b.quad) {
                Some(q) => {
                    let corners = pad_along(order.map(|k| [q[k] * sx, q[k + 1] * sy]));
                    let (wf, hf) = (f64::from(w), f64::from(h));
                    let norm = [
                        corners[0][0] / wf,
                        corners[0][1] / hf,
                        corners[1][0] / wf,
                        corners[1][1] / hf,
                        corners[2][0] / wf,
                        corners[2][1] / hf,
                        corners[3][0] / wf,
                        corners[3][1] / hf,
                    ];
                    (corners, Some(norm))
                }
                None => {
                    let (x0, y0, x1, y1) = (
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + rw),
                        f64::from(y + rh),
                    );
                    let q = [x0, y0, x1, y0, x1, y1, x0, y1];
                    (order.map(|k| [q[k], q[k + 1]]), None)
                }
            };
            raw_lines.push(RawLine {
                text: text.to_owned(),
                confidence: read.reading.confidence,
                angle: read.angle,
                corners,
                quad,
                rect: [
                    f64::from(x) / f64::from(w),
                    f64::from(y) / f64::from(h),
                    f64::from(rw) / f64::from(w),
                    f64::from(rh) / f64::from(h),
                ],
                ink: read.ink,
            });
        }
        timings.recognize = clock.elapsed();
        if raw_lines.is_empty() {
            return Ok((empty(), timings));
        }

        let clock = Instant::now();
        let blocks = self.layout_blocks()?;
        self.check()?;
        let line_rects: Vec<[f64; 4]> = raw_lines.iter().map(|l| l.rect).collect();
        let walls = rules::rules_outside_text(rules::detect_rules(self.src), &line_rects);
        let document = self.arrange(raw_lines, &blocks, &walls);
        timings.layout = clock.elapsed();
        Ok((document, timings))
    }

    /// The lines grouped into regions and both put in reading order.
    ///
    /// Layout blocks are hard grouping boundaries. A line goes to the block
    /// it overlaps most (at least 18 % of its area), rather than the first
    /// holding its centre, as layout boxes overlap around headings, captions
    /// and body text; a line no block holds continues the block ending just
    /// above it ([`layout::block_continued`]), which grows to hold it. The
    /// rest are cut into regions at their widest empty bands
    /// ([`order::line_blocks`]), so a column stays one region however its
    /// rows interleave with the next column's.
    fn arrange(
        &self,
        lines: Vec<RawLine>,
        blocks: &[LayoutBlock],
        walls: &[[f64; 4]],
    ) -> OcrDocument {
        let (w, h) = (self.width(), self.height());
        let across = f64::from(w) / f64::from(h);
        let block_rects: Vec<[f64; 4]> = blocks.iter().map(|b| b.rect).collect();
        // Regions: their rectangle and lines; the layout block each came from.
        let mut regions: Vec<([f64; 4], Vec<usize>)> = Vec::new();
        let mut region_of_block: Vec<Option<usize>> = vec![None; blocks.len()];
        let mut continued: Vec<Vec<[f64; 4]>> = Vec::new();
        let mut unassigned = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let mut best: Option<(usize, f64)> = None;
            for (k, rect) in block_rects.iter().enumerate() {
                let overlap = intersection_ratio(&line.rect, rect);
                if overlap > best.map_or(0.0, |b| b.1) {
                    best = Some((k, overlap));
                }
            }
            let outside = best.is_none_or(|(_, overlap)| overlap < 0.18);
            let block = if outside {
                layout::block_continued(&line.rect, &block_rects)
            } else {
                best.map(|b| b.0)
            };
            let Some(block) = block else {
                unassigned.push(index);
                continue;
            };
            let region = *region_of_block[block].get_or_insert_with(|| {
                regions.push((clamp_unit_rect(&block_rects[block]), Vec::new()));
                continued.push(Vec::new());
                regions.len() - 1
            });
            regions[region].1.push(index);
            if outside {
                continued[region].push(line.rect);
            }
        }
        // A region holds the lines that continue it.
        for ((rect, _), rects) in regions.iter_mut().zip(&continued) {
            if !rects.is_empty() {
                *rect = clamp_unit_rect(&union_rects(std::iter::once(&*rect).chain(rects)));
            }
        }
        let unassigned_rects: Vec<[f64; 4]> = unassigned.iter().map(|&i| lines[i].rect).collect();
        for block in order::line_blocks(&unassigned_rects, across) {
            let members: Vec<usize> = block.iter().map(|&k| unassigned[k]).collect();
            let rect = union_rects(members.iter().map(|&i| &lines[i].rect));
            regions.push((rect, members));
        }

        // Regions top then left, then in reading order; each region is then
        // chained into paragraph flows and split on list markers (as buddy's
        // OCR tool groups them).
        regions.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
        let region_rects: Vec<[f64; 4]> = regions.iter().map(|r| r.0).collect();
        let ordered_regions: Vec<Vec<usize>> = order::order_regions(&region_rects, across)
            .into_iter()
            .map(|region| {
                let mut members = std::mem::take(&mut regions[region].1);
                members.sort_by(|&a, &b| {
                    let (ra, rb) = (&lines[a].rect, &lines[b].rect);
                    (ra[1] + ra[3] / 2.0)
                        .total_cmp(&(rb[1] + rb[3] / 2.0))
                        .then(ra[0].total_cmp(&rb[0]))
                });
                members
            })
            .collect();
        let grouped = {
            let chain_lines: Vec<ChainLine<'_>> = lines
                .iter()
                .map(|l| ChainLine {
                    text: &l.text,
                    rect: l.rect,
                    quad: l.quad,
                    angle: l.angle,
                    ink: l.ink,
                })
                .collect();
            chains::group_blocks(w as u32, h as u32, &chain_lines, &ordered_regions, walls)
        };

        let mut slots: Vec<Option<RawLine>> = lines.into_iter().map(Some).collect();
        let mut out_lines = Vec::with_capacity(slots.len());
        let mut out_blocks = Vec::with_capacity(grouped.len());
        for members in grouped {
            let mut block = Vec::with_capacity(members.len());
            for i in members {
                let line = slots[i].take().expect("each line is in one block");
                block.push(out_lines.len());
                out_lines.push(OcrLine {
                    text: line.text,
                    confidence: line.confidence as f32,
                    corners: line.corners.map(|[x, y]| [x as f32, y as f32]),
                    angle: line.angle as f32,
                });
            }
            out_blocks.push(OcrBlock { lines: block });
        }
        OcrDocument {
            width: w as u32,
            height: h as u32,
            lines: out_lines,
            blocks: out_blocks,
        }
    }

    /// The layout model's blocks; none without the model. A failed run gives
    /// none too, and the lines are grouped by geometry alone.
    fn layout_blocks(&mut self) -> Result<Vec<LayoutBlock>, OcrError> {
        self.check()?;
        let Some(session) = self.sessions.layout.as_mut() else {
            return Ok(Vec::new());
        };
        let input = raster::tensor(
            self.src,
            Rect::of(self.src),
            layout::INPUT_W,
            layout::INPUT_H,
            false,
            Normalize::LAYOUT,
        );
        let Ok(outputs) = infer(session, &input, layout::INPUT_W, layout::INPUT_H) else {
            return Ok(Vec::new());
        };
        let mut views = Vec::with_capacity(outputs.len());
        for i in 0..outputs.len() {
            let Ok((shape, data)) = outputs[i].try_extract_tensor::<f32>() else {
                return Ok(Vec::new());
            };
            views.push(layout::Output {
                shape: &shape[..],
                data,
            });
        }
        Ok(layout::decode(&views))
    }

    /// Detection over the whole picture: line boxes in map pixels, with
    /// joined small lines cut apart, rows split at column gutters and small
    /// lines reaching as far as their ink.
    fn detect_lines(&mut self) -> Result<Detection, OcrError> {
        let rows = self.detect_rows(Rect::of(self.src))?;
        let joined = self.split_joined_lines(rows)?;
        let det = self.split_at_gutters(joined)?;
        let (sx, sy) = (det.sx, det.sy);
        let lines = reach_small_lines(
            det.lines,
            sx,
            sy,
            |line| self.ink_columns(line, sx, sy),
            det.map_scale,
        )?;
        Ok(Detection { lines, ..det })
    }

    /// One detection run on `rect`, shrunk to at most [`DET_MAX_SIDE`] a
    /// side, each side a multiple of 32; never tiled again.
    fn detect_tile(&mut self, rect: Rect) -> Result<Detection, OcrError> {
        self.check()?;
        let (w, h) = (f64::from(rect.w), f64::from(rect.h));
        let scale = f64::from(DET_MAX_SIDE) / w.max(h);
        let (rw, rh) = if scale < 1.0 {
            (w * scale, h * scale)
        } else {
            (w, h)
        };
        let nw = (((rw / 32.0).round() * 32.0) as u32).max(32);
        let nh = (((rh / 32.0).round() * 32.0) as u32).max(32);
        // Shrinking more than 2× averages blocks, which keeps thin strokes
        // that nearest sampling skips; at 2× or less nearest reads
        // screenshots as well.
        let input = if scale < 0.5 {
            let small = raster::area_resize(self.src, rect, nw, nh);
            raster::tensor(
                &small,
                Rect::of(&small),
                nw,
                nh,
                false,
                Normalize::DETECTION,
            )
        } else {
            raster::tensor(self.src, rect, nw, nh, false, Normalize::DETECTION)
        };
        let outputs = infer(&mut self.sessions.det, &input, nw, nh)?;
        let (_, prob) = first_output(&outputs, nw as usize * nh as usize)?;
        let lines = postprocess::db_boxes(prob, nw as usize, nh as usize, DET_THRESHOLD, 8);
        Ok(Detection {
            lines,
            sx: w / f64::from(nw),
            sy: h / f64::from(nh),
            map_scale: 1.0,
        })
    }

    /// Detection of `rect`: in one run, or for a picture more than twice as
    /// long as wide, in overlapping strips at its own scale. Thin crops keep
    /// their scale rather than slicing a sentence into fragments, and tall
    /// strips keep enough height to hold a whole line of a narrow label.
    fn detect_rows(&mut self, rect: Rect) -> Result<Detection, OcrError> {
        self.check()?;
        let (w, h) = (rect.w as i32, rect.h as i32);
        let wide = w > h * 2;
        if !wide && h <= w * 2 {
            return self.detect_tile(rect);
        }
        let span = (if wide { DET_MAX_SIDE } else { w }).max(DET_MAX_SIDE);
        let length = if wide { w } else { h };
        if length <= span {
            return self.detect_tile(rect);
        }
        let (tiles, overlap) = strips(span, length, wide.then_some(span / 2));
        let mut lines: Vec<DbBox> = Vec::new();
        let mut map_scale: f64 = 1.0;
        for (top, height) in tiles {
            self.check()?;
            let tile = if wide {
                Rect {
                    x: rect.x + top as u32,
                    y: rect.y,
                    w: height as u32,
                    h: rect.h,
                }
            } else {
                Rect {
                    x: rect.x,
                    y: rect.y + top as u32,
                    w: rect.w,
                    h: height as u32,
                }
            };
            let detected = self.detect_tile(tile)?;
            let (sx, sy) = (detected.sx, detected.sy);
            map_scale = map_scale.max(sx.max(sy));
            // A glyph sliced by a strip's edge is not a second line: the
            // neighbouring strip sees the whole line within the overlap. The
            // detector can inset such slices several map pixels from the
            // edge, so eight map pixels inside count as the edge.
            let edge = 8.0 * sy;
            let (ox, oy) = if wide { (top, 0) } else { (0, top) };
            let mut tile_lines = Vec::new();
            for b in detected.lines {
                let at_edge = (top > 0 && f64::from(b.top) * sy <= edge)
                    || (top + height < h && f64::from(b.bottom) * sy >= f64::from(height) - edge);
                if !wide && at_edge && f64::from(b.height()) * sy < f64::from(overlap) - edge {
                    continue;
                }
                let mut source = DbBox {
                    left: ox + (f64::from(b.left) * sx).round() as i32,
                    top: oy + (f64::from(b.top) * sy).round() as i32,
                    right: ox + (f64::from(b.right) * sx).round() as i32,
                    bottom: oy + (f64::from(b.bottom) * sy).round() as i32,
                    quad: b.quad.map(|q| {
                        std::array::from_fn(|k| {
                            if k % 2 == 0 {
                                f64::from(ox) + q[k] * sx
                            } else {
                                f64::from(oy) + q[k] * sy
                            }
                        })
                    }),
                    angle: b.angle,
                };
                // Views of one line in the shared band are merged before
                // recognition: reading each and joining the strings loses
                // characters. Only lines of earlier strips are compared.
                for i in (0..lines.len()).rev() {
                    let other = &lines[i];
                    if (if wide { other.right } else { other.bottom }) <= top {
                        continue;
                    }
                    let x_overlap = source.right.min(other.right) - source.left.max(other.left);
                    let y_overlap = source.bottom.min(other.bottom) - source.top.max(other.top);
                    let same_line = if wide {
                        f64::from(x_overlap) > -2.0 * sx
                            && y_overlap > 0
                            && f64::from(y_overlap) + sy
                                >= f64::from(source.height().min(other.height())) * 0.65
                            && (source.top + source.bottom - other.top - other.bottom).abs()
                                <= source.height().max(other.height())
                    } else {
                        x_overlap > 0
                            && f64::from(y_overlap) > -2.0 * sy
                            && f64::from(x_overlap)
                                >= f64::from(source.width().min(other.width())) * 0.65
                            && (source.left + source.right - other.left - other.right).abs()
                                <= source.width().max(other.width())
                    };
                    if same_line {
                        source = merge_line_views(&source, other, w, h);
                        lines.remove(i);
                    }
                }
                tile_lines.push(source);
            }
            lines.extend(tile_lines);
        }
        Ok(Detection {
            lines,
            sx: 1.0,
            sy: 1.0,
            map_scale,
        })
    }

    /// The picture rectangle (x, y, width, height) under a box in map
    /// pixels, rounded outwards and kept inside the picture.
    fn bounds(&self, b: &DbBox, sx: f64, sy: f64) -> (i32, i32, i32, i32) {
        let (w, h) = (self.width(), self.height());
        let x = floor_clamp(f64::from(b.left) * sx, 0, w - 1);
        let y = floor_clamp(f64::from(b.top) * sy, 0, h - 1);
        let right = ceil_clamp(f64::from(b.right + 1) * sx, x + 1, w);
        let bottom = ceil_clamp(f64::from(b.bottom + 1) * sy, y + 1, h);
        (x, y, right - x, bottom - y)
    }

    fn gray_band(&self, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
        gutters::gray_band(self.src, x as u32, y as u32, w as u32, h as u32)
    }

    /// Boxes that may be several small lines joined
    /// ([`may_hold_small_lines`]) cut at the picture's empty rows between
    /// them: on a map shrunk more than 3× the detector reads 14 px lines
    /// 24 px apart as one block, which no crop reads. Each part is then a
    /// small line [`Self::with_small_lines_found`] detects again.
    fn split_joined_lines(&self, det: Detection) -> Result<Detection, OcrError> {
        let may_hold = |b: &DbBox| may_hold_small_lines(b, det.sx, det.sy, det.map_scale);
        if !det.lines.iter().any(may_hold) {
            return Ok(det);
        }
        let mut out = Vec::with_capacity(det.lines.len());
        for b in &det.lines {
            if !may_hold(b) {
                out.push(b.clone());
                continue;
            }
            self.check()?;
            let (x, y, w, h) = self.bounds(b, det.sx, det.sy);
            let bands = gutters::line_bands(&self.gray_band(x, y, w, h), w as usize, h as usize);
            out.extend(split_box_at_bands(b.clone(), &bands, y, w, det.sy));
        }
        Ok(Detection { lines: out, ..det })
    }

    /// Lines split at the gutters [`gutters::line_cuts`] finds in the
    /// picture: the detector reads close columns as one line. A tilted line's
    /// bounds hold its neighbours' ink too, so it is not cut.
    fn split_at_gutters(&self, det: Detection) -> Result<Detection, OcrError> {
        if det.lines.len() < 2 {
            return Ok(det);
        }
        let mut lines = Vec::with_capacity(det.lines.len());
        for b in &det.lines {
            self.check()?;
            let (x, y, w, h) = self.bounds(b, det.sx, det.sy);
            let runs = if b.quad.is_some() {
                Vec::new()
            } else {
                gutters::ink_free_runs(&self.gray_band(x, y, w, h), w as usize, h as usize)
            };
            lines.push(GutterLine {
                left: f64::from(x),
                right: f64::from(x + w),
                top: f64::from(y),
                bottom: f64::from(y + h),
                runs: runs
                    .into_iter()
                    .map(|(s, e)| (f64::from(x + s), f64::from(x + e)))
                    .collect(),
            });
        }
        let mut cuts = gutters::line_cuts(&lines);
        if cuts.iter().all(Vec::is_empty) {
            return Ok(det);
        }
        let mut out = Vec::with_capacity(det.lines.len());
        for (b, cuts) in det.lines.iter().zip(&mut cuts) {
            if cuts.is_empty() {
                out.push(b.clone());
                continue;
            }
            cuts.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut left = b.left;
            for &(start, end) in cuts.iter() {
                // The part before the gap ends at its last inked column; the
                // next starts at the first inked column after it.
                let right = ((start / det.sx).floor() as i32 - 1).clamp(left, b.right);
                out.push(DbBox::level(left, b.top, right, b.bottom));
                left = ((end / det.sx).floor() as i32).clamp(left, b.right);
            }
            out.push(DbBox::level(left, b.top, b.right, b.bottom));
        }
        Ok(Detection { lines: out, ..det })
    }

    /// The map columns, left and right inclusive, that `line`'s ink spans
    /// along its rows of the picture ([`gutters::ink_reach`]), over word
    /// spaces but not a gap of [`LINE_GAP`] line heights.
    fn ink_columns(&self, line: &DbBox, sx: f64, sy: f64) -> Result<(i32, i32), OcrError> {
        self.check()?;
        let (x, y, w, h) = self.bounds(line, sx, sy);
        let gap = (LINE_GAP * f64::from(h)).ceil() as i32;
        let (first, end) =
            gutters::ink_reach_windowed(x, x + w, self.width(), h as usize, gap, |from, to| {
                self.gray_band(from, y, to - from, h)
            });
        Ok((
            (f64::from(first) / sx).floor() as i32,
            (f64::from(end) / sx).ceil() as i32 - 1,
        ))
    }

    /// `region` reaching up and down to where the ink in its columns ends,
    /// over the space between lines but not a gap of [`LINE_GAP`] of its
    /// small lines' height: the detector loses the first and last lines of a
    /// block of small text on a map shrunk 4×, as it loses the ends of each
    /// line. Its lines are then also those of the first pass lying wholly in
    /// the rows it reached, each under a third of a band, which its detection
    /// sees whole: one left out would be kept, and a line found again centred
    /// in it dropped as seen.
    fn reach_rows(&self, region: &SmallRegion, det: &Detection) -> Result<SmallRegion, OcrError> {
        self.check()?;
        let mut heights: Vec<f64> = region
            .lines
            .iter()
            .map(|&i| &det.lines[i])
            .filter(|b| is_small_line(b, det.sx, det.sy, det.map_scale))
            .map(|b| f64::from(b.height()) * det.sy)
            .collect();
        if heights.is_empty() {
            return Ok(region.clone());
        }
        heights.sort_by(f64::total_cmp);
        let line_height = heights[heights.len() / 2];
        let (top, end) = gutters::ink_reach_windowed(
            region.y,
            region.y + region.h,
            self.height(),
            region.w as usize,
            (LINE_GAP * line_height).ceil() as i32,
            |from, to| {
                gutters::transpose_band(
                    &self.gray_band(region.x, from, region.w, to - from),
                    region.w as usize,
                    (to - from) as usize,
                )
            },
        );
        let mut lines = region.lines.clone();
        // Banded re-detection drops boxes within `height` of an inner seam
        // across `overlap = SMALL_TEXT_BAND / 3`, so only lines shorter than
        // `overlap / 3` are guaranteed clear of seams in at least one band.
        let seam_safe_height = f64::from(SMALL_TEXT_BAND / 3) / 3.0;
        for (i, b) in det.lines.iter().enumerate() {
            let inside = f64::from(b.height()) * det.sy < seam_safe_height
                && f64::from(b.left) * det.sx >= f64::from(region.x)
                && f64::from(b.top) * det.sy >= f64::from(top)
                && f64::from(b.right + 1) * det.sx <= f64::from(region.x + region.w)
                && f64::from(b.bottom + 1) * det.sy <= f64::from(end);
            if inside && !lines.contains(&i) {
                lines.push(i);
            }
        }
        Ok(SmallRegion {
            x: region.x,
            y: top,
            w: region.w,
            h: end - top,
            lines,
        })
    }

    /// `det`'s lines with the scale each is read at, after detecting again,
    /// at full resolution, the regions [`small_line_regions`] finds around
    /// lines too small to crop from the detection pass. A region's lines
    /// replace those lying wholly inside it; one centred on a line kept from
    /// the first pass is that line seen again. Sorted top to bottom, then
    /// left.
    fn with_small_lines_found(
        &mut self,
        det: &Detection,
    ) -> Result<Vec<(DbBox, f64, f64)>, OcrError> {
        let all: Vec<(DbBox, f64, f64)> = det
            .lines
            .iter()
            .map(|b| (b.clone(), det.sx, det.sy))
            .collect();
        let regions = small_line_regions(
            &det.lines,
            det.sx,
            det.sy,
            self.width(),
            self.height(),
            det.map_scale,
        );
        if regions.is_empty() {
            return Ok(all);
        }
        let mut replaced = vec![false; det.lines.len()];
        let mut found: Vec<DbBox> = Vec::new();
        for region in &regions {
            if region.lines.is_empty() || region.w < 8 || region.h < 8 {
                continue;
            }
            let r = self.reach_rows(region, det)?;
            // Detected at the picture's own scale: a region the detector
            // would shrink again is cut into bands short enough to read as
            // strips. Small lines are well under a third of a band: each is
            // whole, clear of the edges, in at least one band.
            let whole = r.w <= DET_MAX_SIDE && r.h <= DET_MAX_SIDE;
            let band_height = if whole { r.h } else { r.h.min(SMALL_TEXT_BAND) };
            let overlap = if whole { 0 } else { band_height / 3 };
            let mut any = false;
            let mut top = 0;
            loop {
                self.check()?;
                let h = band_height.min(r.h - top);
                let band = Rect {
                    x: r.x as u32,
                    y: (r.y + top) as u32,
                    w: r.w as u32,
                    h: h as u32,
                };
                let d = if r.w <= DET_MAX_SIDE && h <= DET_MAX_SIDE {
                    self.detect_tile(band)?
                } else {
                    self.detect_rows(band)?
                };
                let (y0, y1) = (r.y + top, r.y + top + h);
                for b in d.lines {
                    let found_box = DbBox {
                        left: r.x + (f64::from(b.left) * d.sx).round() as i32,
                        top: y0 + (f64::from(b.top) * d.sy).round() as i32,
                        right: r.x + (f64::from(b.right + 1) * d.sx).round() as i32 - 1,
                        bottom: y0 + (f64::from(b.bottom + 1) * d.sy).round() as i32 - 1,
                        quad: b.quad.map(|q| {
                            std::array::from_fn(|k| {
                                if k % 2 == 0 {
                                    f64::from(r.x) + q[k] * d.sx
                                } else {
                                    f64::from(y0) + q[k] * d.sy
                                }
                            })
                        }),
                        angle: b.angle,
                    };
                    // A line within its own height of a band's inner edge may
                    // be cut there; the overlapping band holds it whole.
                    let margin = found_box.bottom - found_box.top + 1;
                    if top > 0 && found_box.top < y0 + margin {
                        continue;
                    }
                    if top + h < r.h && found_box.bottom > y1 - 1 - margin {
                        continue;
                    }
                    if found.iter().any(|f| centred_in(&found_box, f, 1.0, 1.0)) {
                        continue;
                    }
                    found.push(found_box);
                    any = true;
                }
                if top + h >= r.h {
                    break;
                }
                top += band_height - overlap;
            }
            if any {
                let seam_safe = f64::from(overlap) / 3.0;
                for &i in &r.lines {
                    let b = &det.lines[i];
                    let height = f64::from(b.height()) * det.sy;
                    // In banded regions, preserve lines tall enough to hit the
                    // seam dead zone (`3 * height > overlap`) unless they were
                    // actually re-detected.
                    if whole
                        || height < seam_safe
                        || found.iter().any(|f| centred_in(f, b, det.sx, det.sy))
                    {
                        replaced[i] = true;
                    }
                }
            }
        }
        let kept: Vec<(DbBox, f64, f64)> = all
            .into_iter()
            .zip(replaced)
            .filter(|(_, r)| !r)
            .map(|(line, _)| line)
            .collect();
        found.retain(|f| !kept.iter().any(|(k, kx, ky)| centred_in(f, k, *kx, *ky)));
        let mut lines = kept;
        lines.extend(found.into_iter().map(|b| (b, 1.0, 1.0)));
        let cy_of = |e: &(DbBox, f64, f64)| f64::from(e.0.top + e.0.bottom + 1) / 2.0 * e.2;
        let left_of = |e: &(DbBox, f64, f64)| f64::from(e.0.left) * e.1;
        lines.sort_by(|a, b| {
            cy_of(a)
                .total_cmp(&cy_of(b))
                .then(left_of(a).total_cmp(&left_of(b)))
        });
        Ok(lines)
    }

    /// Reads one detected line: a level line from its padded bounds, any
    /// other as an upright strip along its axis, the way round and with the
    /// recognizer [`read_best_way`] chooses. The angle is the turn that reads
    /// the line upright.
    ///
    /// A level line at least 1.5× taller than wide that reads unsure is read
    /// down its height too, as a column: a short vertical label of two or
    /// three characters is too short for its own axis to be trusted, and
    /// read level its crop is squeezed to 48 px. That reading wins by the
    /// margin any other reading needs, and the line takes the column's angle
    /// and corners.
    fn read_line(&mut self, b: &DbBox, sx: f64, sy: f64) -> Result<Option<LineRead>, OcrError> {
        let crop = match &b.quad {
            None => self.crop_for_rec(b, sx, sy)?.map(Crop::Rect),
            Some(quad) => self.strip_for_rec(quad, sx, sy)?.map(Crop::Strip),
        };
        let Some(crop) = crop else { return Ok(None) };
        let best = self.read_ways(&crop)?;
        if b.quad.is_none()
            && f64::from(b.height()) * sy >= 1.5 * f64::from(b.width()) * sx
            && needs_another_reading(&best.reading)
        {
            let (l, t) = (f64::from(b.left), f64::from(b.top));
            let (r, bottom) = (f64::from(b.right) + 1.0, f64::from(b.bottom) + 1.0);
            let column = rect_along(&[l, t, r, t, r, bottom, l, bottom], 90.0);
            if let Some(strip) = self.strip_for_rec(&column.quad, sx, sy)? {
                let col_crop = Crop::Strip(strip);
                let down = self.read_ways(&col_crop)?;
                if pick_reading(&best.reading, [&down.reading]) == 1 {
                    let q = column.quad;
                    let sampled = match &col_crop {
                        Crop::Strip(strip) => ink::line_ink(strip, Rect::of(strip)),
                        Crop::Rect(_) => unreachable!(),
                    };
                    return Ok(Some(LineRead {
                        angle: if down.turned { -90.0 } else { 90.0 },
                        // Read upside down, the strip's top-left is the far
                        // corner.
                        column: Some(if down.turned {
                            [q[4], q[5], q[6], q[7], q[0], q[1], q[2], q[3]]
                        } else {
                            q
                        }),
                        reading: down.reading,
                        ink: sampled,
                    }));
                }
            }
        }
        let sampled = match &crop {
            Crop::Rect(rect) => ink::line_ink(self.src, *rect),
            Crop::Strip(strip) => ink::line_ink(strip, Rect::of(strip)),
        };
        let angle = if best.turned {
            b.angle + 180.0
        } else {
            b.angle
        };
        Ok(Some(LineRead {
            reading: best.reading,
            angle: if angle > 180.0 { angle - 360.0 } else { angle },
            column: None,
            ink: sampled,
        }))
    }

    /// The best reading of `crop` ([`read_best_way`]).
    fn read_ways(&mut self, crop: &Crop) -> Result<Choice, OcrError> {
        let has_korean = self.engine.korean.is_some() && !self.sessions.korean_failed;
        let (engine, sessions, src, cancel) =
            (self.engine, &mut *self.sessions, self.src, self.cancel);
        read_best_way(
            |turned, korean| recognize(engine, sessions, src, cancel, crop, turned, korean),
            has_korean,
            Some(&mut self.page),
        )
    }

    /// The upright strip, [`REC_HEIGHT`] high, that a line along `quad` (map
    /// pixels) reads from, padded as [`Self::crop_for_rec`] pads in the
    /// line's own frame: 6 % of its length along it, 35 % of its thickness
    /// across. None when the line is under a pixel either way.
    fn strip_for_rec(
        &self,
        quad: &[f64; 8],
        sx: f64,
        sy: f64,
    ) -> Result<Option<RgbImage>, OcrError> {
        self.check()?;
        let (ux, uy) = (quad[2] - quad[0], quad[3] - quad[1]);
        let (vx, vy) = (quad[6] - quad[0], quad[7] - quad[1]);
        let length = distance(0.0, 0.0, ux, uy);
        let thickness = distance(0.0, 0.0, vx, vy);
        if length < 1.0 || thickness < 1.0 {
            return Ok(None);
        }
        let pu = (length * 0.06).ceil() + 1.0;
        let pv = (thickness * 0.35).ceil() + 1.0;
        let (ex, ey) = (ux / length * pu, uy / length * pu);
        let (fx, fy) = (vx / thickness * pv, vy / thickness * pv);
        let padded = [
            (quad[0] - ex - fx) * sx,
            (quad[1] - ey - fy) * sy, // top-left
            (quad[2] + ex - fx) * sx,
            (quad[3] + ey - fy) * sy, // top-right
            (quad[4] + ex + fx) * sx,
            (quad[5] + ey + fy) * sy, // bottom-right
            (quad[6] - ex + fx) * sx,
            (quad[7] - ey + fy) * sy, // bottom-left
        ];
        let along = distance(padded[0], padded[1], padded[2], padded[3]);
        let across = distance(padded[0], padded[1], padded[6], padded[7]);
        if !along.is_finite() || !across.is_finite() || across <= 0.0 {
            return Ok(None);
        }
        const MAX_REC_WIDTH: u32 = 4096;
        let width =
            ((along * f64::from(REC_HEIGHT) / across).round() as u32).clamp(16, MAX_REC_WIDTH);
        Ok(Some(raster::crop_strip(
            self.src, &padded, width, REC_HEIGHT,
        )))
    }

    /// The picture rectangle a level line is read from: its box padded 6 % of
    /// its width at the sides and 35 % of its height above and below, as
    /// detection boxes are tight and clip glyphs. None when too small.
    fn crop_for_rec(&self, b: &DbBox, sx: f64, sy: f64) -> Result<Option<Rect>, OcrError> {
        self.check()?;
        let (w, h) = (self.width(), self.height());
        let pad_x = (f64::from(b.width()) * 0.06).ceil() as i32 + 1;
        let pad_y = (f64::from(b.height()) * 0.35).ceil() as i32 + 1;
        let bx = floor_clamp(f64::from(b.left - pad_x) * sx, 0, w - 1);
        let by = floor_clamp(f64::from(b.top - pad_y) * sy, 0, h - 1);
        let bw = round_clamp(f64::from(b.width() + pad_x * 2) * sx, 1, w - bx);
        let bh = round_clamp(f64::from(b.height() + pad_y * 2) * sy, 1, h - by);
        Ok((bw >= 4 && bh >= 4).then_some(Rect {
            x: bx as u32,
            y: by as u32,
            w: bw as u32,
            h: bh as u32,
        }))
    }
}

/// Reads `crop`, turned 180° when `turned`, by the Korean recognizer when
/// `korean`: resized to [`REC_HEIGHT`] keeping its aspect, then greedy CTC
/// decoding. A Korean recognizer that cannot be loaded reads nothing, so
/// the general one's reading wins, and no later line asks for it.
fn recognize(
    engine: &OcrEngine,
    sessions: &mut Sessions,
    src: &RgbImage,
    cancel: &AtomicBool,
    crop: &Crop,
    turned: bool,
    korean: bool,
) -> Result<Reading, OcrError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(OcrError::Cancelled);
    }
    let (image, rect) = match crop {
        Crop::Rect(rect) => (src, *rect),
        Crop::Strip(strip) => (strip, Rect::of(strip)),
    };
    const MAX_REC_WIDTH: u32 = 4096;
    if rect.w == 0 || rect.h == 0 {
        return Ok(Reading {
            text: String::new(),
            confidence: 0.0,
        });
    }
    let width = ((f64::from(rect.w) * f64::from(REC_HEIGHT) / f64::from(rect.h)).round() as u32)
        .clamp(16, MAX_REC_WIDTH);
    let (session, dict) = if korean {
        let Some((path, dict)) = &engine.korean else {
            return Ok(Reading {
                text: String::new(),
                confidence: 0.0,
            });
        };
        if sessions.korean.is_none() && !sessions.korean_failed {
            match runtime::environment()
                .ok_or(OcrError::RuntimeNotLoaded)
                .and_then(|environment| open_session(&environment, engine.threads, path))
            {
                Ok(session) => sessions.korean = Some(session),
                Err(_) => sessions.korean_failed = true,
            }
        }
        let Some(session) = sessions.korean.as_mut() else {
            return Ok(Reading {
                text: String::new(),
                confidence: 0.0,
            });
        };
        (session, dict)
    } else {
        (&mut sessions.rec, &engine.dict)
    };
    let input = raster::tensor(
        image,
        rect,
        width,
        REC_HEIGHT,
        turned,
        Normalize::RECOGNITION,
    );
    let outputs = infer(session, &input, width, REC_HEIGHT)?;
    let (shape, probabilities) = first_output(&outputs, 0)?;
    let [_, steps, classes] = shape else {
        return Err(OcrError::Inference(ort::Error::new(
            "the recognizer's output is not 1 × steps × classes",
        )));
    };
    let (steps, classes) = (*steps as usize, *classes as usize);
    if probabilities.len() < steps * classes {
        return Err(OcrError::Inference(ort::Error::new(
            "the recognizer's output is smaller than its shape",
        )));
    }
    let (text, confidence) = postprocess::ctc_decode(probabilities, steps, classes, dict, true);
    Ok(Reading { text, confidence })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tilted_line_is_padded_along_its_own_axis() {
        // 100 long and 20 high, turned 30° clockwise.
        let (s, c) = 30f64.to_radians().sin_cos();
        let corners = [
            [0.0, 0.0],
            [100.0 * c, 100.0 * s],
            [100.0 * c - 20.0 * s, 100.0 * s + 20.0 * c],
            [-20.0 * s, 20.0 * c],
        ];
        let p = pad_along(corners);
        let side = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
        // 3 (15 %) more at each end, 1.6 (8 %) above and 2.4 (12 %) below.
        assert!((side(p[0], p[1]) - 106.0).abs() < 1e-9);
        assert!((side(p[0], p[3]) - 24.0).abs() < 1e-9);
        // Still along the line's slant.
        assert!(((p[1][1] - p[0][1]).atan2(p[1][0] - p[0][0]) - 30f64.to_radians()).abs() < 1e-9);
        // Its first corner: 3 back along the line, 1.6 up across it.
        assert!((p[0][0] - (-3.0 * c + 1.6 * s)).abs() < 1e-9);
        assert!((p[0][1] - (-3.0 * s - 1.6 * c)).abs() < 1e-9);
    }

    #[test]
    fn wide_strips_cover_each_column_once_between_their_overlaps() {
        // Each strip owns from the middle of its overlap with the one before
        // to the middle of its overlap with the one after.
        let (tiles, overlap) = strips(960, 5120, Some(480));
        let mut previous_end = 0.0;
        for &(top, height) in &tiles {
            let start = if top == 0 {
                0.0
            } else {
                f64::from(top) + f64::from(overlap) / 2.0
            };
            let end = if top + height == 5120 {
                5120.0
            } else {
                f64::from(top + height) - f64::from(overlap) / 2.0
            };
            assert_eq!(start, previous_end);
            assert!(end > start);
            previous_end = end;
        }
        assert_eq!(previous_end, 5120.0);
    }

    #[test]
    fn strips_always_advance_and_end_at_the_edge() {
        let (tiles, overlap) = strips(1080, 8000, None);
        assert_eq!(overlap, 135);
        assert_eq!(tiles.first(), Some(&(0, 1080)));
        assert!(tiles.windows(2).all(|p| p[1].0 == p[0].0 + 1080 - 135));
        let &(top, height) = tiles.last().unwrap();
        assert_eq!(top + height, 8000);
    }

    #[test]
    fn a_line_belongs_to_the_block_covering_most_of_it() {
        let line = [0.1, 0.1, 0.4, 0.1];
        assert!((intersection_ratio(&line, &[0.0, 0.0, 0.3, 1.0]) - 0.5).abs() < 1e-12);
        assert_eq!(intersection_ratio(&line, &[0.6, 0.0, 0.3, 1.0]), 0.0);
        assert_eq!(
            clamp_unit_rect(&[-0.1, 0.9, 0.5, 0.3]),
            [0.0, 0.9, 0.4, 0.09999999999999998]
        );
    }

    #[test]
    fn the_engine_can_be_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<OcrEngine>();
    }
}
