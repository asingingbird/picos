//! The detector's probability map turned into line boxes, and the
//! recognizer's output turned into text (DESIGN.md §6.9).
//!
//! [`db_boxes`] thresholds the DB map, takes its connected components and
//! groups them into lines: level rows, or rectangles along a line's own axis
//! when it is not level. There is no score filter and no unclip: crops pad
//! instead. buddy measured a PaddleOCR-style filter on a component's mean
//! score and dropped it: at 0.4 to 0.6 dense small text read 50–75 % instead
//! of 99.6 %, because its components score low on a shrunk map, where the
//! small-text pass needs them. Coordinates are in the map's pixels; the
//! engine scales them back to the picture.

use super::geometry::{OcrRect, min_area_rect, rect_along};
use super::gutters::LineBand;

/// A detected line in map pixels: its axis-aligned bounds (inclusive), and
/// for a line that is not level its `quad` and `angle`, as [`OcrRect`] has
/// them. A level line has no quad and is read from its bounds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DbBox {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub quad: Option<[f64; 8]>,
    pub angle: f64,
}

impl DbBox {
    pub fn level(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
            quad: None,
            angle: 0.0,
        }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left + 1
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top + 1
    }

    pub fn cy(&self) -> f64 {
        f64::from(self.top + self.bottom) / 2.0
    }

    /// The level box around both.
    pub fn merge(&self, o: &DbBox) -> DbBox {
        DbBox::level(
            self.left.min(o.left),
            self.top.min(o.top),
            self.right.max(o.right),
            self.bottom.max(o.bottom),
        )
    }

    /// Its corners, x then y: its quad, or its bounds' outer corners.
    fn corners(&self) -> [f64; 8] {
        self.quad.unwrap_or_else(|| {
            let (l, t) = (f64::from(self.left), f64::from(self.top));
            let (r, b) = (f64::from(self.right) + 1.0, f64::from(self.bottom) + 1.0);
            [l, t, r, t, r, b, l, b]
        })
    }
}

/// Components on one row merge into a line when they overlap by at least
/// this share of the smaller height...
const ROW_OVERLAP: f64 = 0.5;

/// ...and lie at most this many median component heights apart.
const GAP_FACTOR: f64 = 1.2;

/// Line boxes from a DB probability map: `prob` is row-major `w` × `h`,
/// values 0 to 1, binarized above `thresh`. Each 4-connected component of at
/// least `min_area` pixels is a character or word; [`lines_from`] groups them
/// into lines, so recognition reads a whole line rather than its pieces.
pub(crate) fn db_boxes(
    prob: &[f32],
    w: usize,
    h: usize,
    thresh: f64,
    min_area: usize,
) -> Vec<DbBox> {
    // 0: background, 1: ink not yet visited, 2: visited. Bytes, not bools of
    // a wider type: a 960 × 960 map is a megabyte.
    let mut mask: Vec<u8> = prob[..w * h]
        .iter()
        .map(|&p| u8::from(f64::from(p) > thresh))
        .collect();
    let mut blobs = Vec::new();
    let mut outlines: Vec<Vec<f64>> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut row_min = vec![w; h];
    let mut row_max = vec![usize::MAX; h];
    let mut rows: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if mask[start] != 1 {
            continue;
        }
        let (mut min_x, mut min_y) = (start % w, start / w);
        let (mut max_x, mut max_y) = (min_x, min_y);
        let mut area = 0;
        stack.clear();
        stack.push(start);
        rows.clear();
        mask[start] = 2;
        while let Some(cur) = stack.pop() {
            let (cx, cy) = (cur % w, cur / w);
            area += 1;
            if row_max[cy] == usize::MAX {
                rows.push(cy);
            }
            row_min[cy] = row_min[cy].min(cx);
            row_max[cy] = if row_max[cy] == usize::MAX {
                cx
            } else {
                row_max[cy].max(cx)
            };
            min_x = min_x.min(cx);
            max_x = max_x.max(cx);
            min_y = min_y.min(cy);
            max_y = max_y.max(cy);
            // The four neighbours.
            let neighbours = [
                (cx > 0).then(|| cur - 1),
                (cx + 1 < w).then(|| cur + 1),
                (cy > 0).then(|| cur - w),
                (cy + 1 < h).then(|| cur + w),
            ];
            for next in neighbours.into_iter().flatten() {
                if mask[next] == 1 {
                    mask[next] = 2;
                    stack.push(next);
                }
            }
        }
        if area >= min_area {
            blobs.push(DbBox::level(
                min_x as i32,
                min_y as i32,
                max_x as i32,
                max_y as i32,
            ));
            // The corners of each row's outermost pixels: enough for the
            // component's minimum-area rectangle.
            let mut outline = Vec::with_capacity(rows.len() * 8);
            for &y in &rows {
                let (lo, hi, y) = (row_min[y] as f64, row_max[y] as f64 + 1.0, y as f64);
                outline.extend_from_slice(&[lo, y, hi, y, lo, y + 1.0, hi, y + 1.0]);
            }
            outlines.push(outline);
        }
        for &y in &rows {
            row_min[y] = w;
            row_max[y] = usize::MAX;
        }
    }
    if blobs.is_empty() {
        return Vec::new();
    }
    lines_from(&blobs, &outlines, w as i32, h as i32)
}

/// A page whose long lines lie within this many degrees of level is level:
/// pixel noise measured up to 0.6° on upright screenshots.
const LEVEL_PAGE: f64 = 1.0;

/// On a level page, a long line at least this far off level is read along its
/// own axis (a tilted label, a vertical column); nearer ones read level.
const OFF_LEVEL: f64 = 3.0;

/// Whether a component is long enough for its own angle to be trusted.
fn is_long(r: &OcrRect) -> bool {
    r.length >= 4.0 * r.thickness && r.length >= 40.0
}

/// Groups components into lines. The page angle is the median angle of the
/// long components within 45° of level. A level page groups rows of level
/// boxes, apart from long components clearly off level, which are lines of
/// their own along their axis. On a tilted page components are grouped in
/// the frame turned by the page angle, and each line keeps the rectangle of
/// its components; a line too short for its own angle takes the page's.
fn lines_from(blobs: &[DbBox], outlines: &[Vec<f64>], w: i32, h: i32) -> Vec<DbBox> {
    let rects: Vec<OcrRect> = outlines.iter().map(|o| min_area_rect(o)).collect();
    let mut angles: Vec<f64> = rects
        .iter()
        .filter(|r| is_long(r) && r.angle.abs() <= 45.0)
        .map(|r| r.angle)
        .collect();
    angles.sort_by(f64::total_cmp);
    let page = angles.get(angles.len() / 2).copied().unwrap_or(0.0);

    let mut lines;
    if page.abs() < LEVEL_PAGE {
        let aside: Vec<bool> = rects
            .iter()
            .map(|r| is_long(r) && r.angle.abs() >= OFF_LEVEL)
            .collect();
        let level: Vec<DbBox> = blobs
            .iter()
            .zip(&aside)
            .filter(|(_, aside)| !**aside)
            .map(|(b, _)| b.clone())
            .collect();
        lines = if level.is_empty() {
            Vec::new()
        } else {
            group_into_lines(&level)
                .into_iter()
                .map(|(line, _)| line)
                .collect()
        };
        lines.extend(
            rects
                .iter()
                .zip(&aside)
                .filter(|(_, aside)| **aside)
                .map(|(r, _)| along_axis(r, w, h)),
        );
    } else {
        // A long component clearly off the page's angle (a vertical column on
        // a tilted page) is a line of its own along its axis, as on a level
        // page: grouped by rows in the page's frame, neighbouring columns
        // merged into one "line" that read as nothing.
        let off_page: Vec<bool> = rects
            .iter()
            .map(|r| is_long(r) && angles_apart(r.angle, page) >= OFF_LEVEL)
            .collect();
        let on_page: Vec<usize> = (0..outlines.len()).filter(|&i| !off_page[i]).collect();
        // Every other outline turned by -page, so the page's lines lie level.
        let (s, c) = (-page * std::f64::consts::PI / 180.0).sin_cos();
        let turned: Vec<DbBox> = on_page
            .iter()
            .map(|&i| {
                let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
                let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
                for &[px, py] in outlines[i].as_chunks::<2>().0 {
                    let x = px * c - py * s;
                    let y = px * s + py * c;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
                DbBox::level(
                    min_x.floor() as i32,
                    min_y.floor() as i32,
                    max_x.ceil() as i32 - 1,
                    max_y.ceil() as i32 - 1,
                )
            })
            .collect();
        lines = Vec::new();
        if !turned.is_empty() {
            for (_, members) in group_into_lines(&turned) {
                let points: Vec<f64> = members
                    .iter()
                    .flat_map(|&k| outlines[on_page[k]].iter().copied())
                    .collect();
                let mut r = min_area_rect(&points);
                if !is_long(&r) && r.angle.abs() <= 45.0 {
                    r = rect_along(&points, page);
                }
                lines.push(along_axis(&r, w, h));
            }
        }
        lines.extend(
            rects
                .iter()
                .zip(&off_page)
                .filter(|(_, off)| **off)
                .map(|(r, _)| along_axis(r, w, h)),
        );
    }
    lines.sort_by(reading_order);
    lines
}

/// How far apart two line angles are, in degrees: lines have no direction,
/// so 0 to 90.
fn angles_apart(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 180.0;
    if d > 90.0 { 180.0 - d } else { d }
}

/// Top to bottom by middle, then left to right.
pub(crate) fn reading_order(a: &DbBox, b: &DbBox) -> std::cmp::Ordering {
    a.cy().total_cmp(&b.cy()).then(a.left.cmp(&b.left))
}

/// The box of a line read along `r`: its bounds, its quad and its angle.
fn along_axis(r: &OcrRect, w: i32, h: i32) -> DbBox {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &[x, y] in r.quad.as_chunks::<2>().0 {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    DbBox {
        left: (min_x.floor() as i32).clamp(0, w - 1),
        top: (min_y.floor() as i32).clamp(0, h - 1),
        right: (max_x.ceil() as i32 - 1).clamp(0, w - 1),
        bottom: (max_y.ceil() as i32 - 1).clamp(0, h - 1),
        quad: Some(r.quad),
        angle: r.angle,
    }
}

/// One line seen by two overlapping strips as `a` and `b`, in a `w` × `h`
/// picture: read along the longer view's axis, around both views. The longer
/// view's corners alone would leave the rest of a turned line (a column of a
/// tall screenshot) unread. Two level views give their union.
pub(crate) fn merge_line_views(a: &DbBox, b: &DbBox, w: i32, h: i32) -> DbBox {
    fn length(x: &DbBox) -> f64 {
        x.quad.map_or(-1.0, |q| distance(q[0], q[1], q[2], q[3]))
    }
    let axis = if length(b) > length(a) { b } else { a };
    if axis.quad.is_none() {
        return a.merge(b);
    }
    let mut points = a.corners().to_vec();
    points.extend_from_slice(&b.corners());
    along_axis(&rect_along(&points, axis.angle), w, h)
}

/// Components on one row merged into lines: in the same band (overlapping by
/// at least [`ROW_OVERLAP`] of the smaller height) and near (at most
/// [`GAP_FACTOR`] median heights apart). Greedy, in reading order. Each line
/// comes with the indices of its components.
fn group_into_lines(blobs: &[DbBox]) -> Vec<(DbBox, Vec<usize>)> {
    let mut heights: Vec<i32> = blobs.iter().map(DbBox::height).collect();
    heights.sort_unstable();
    let max_gap = f64::from(heights[heights.len() / 2]) * GAP_FACTOR;

    let mut sorted: Vec<usize> = (0..blobs.len()).collect();
    sorted.sort_by(|&a, &b| reading_order(&blobs[a], &blobs[b]));

    let mut lines: Vec<DbBox> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    for index in sorted {
        let b = &blobs[index];
        let mut merged = false;
        for (line, group) in lines.iter_mut().zip(members.iter_mut()) {
            let overlap = vertical_overlap(b, line);
            let min_h = f64::from(b.height().min(line.height()));
            if min_h <= 0.0 || overlap / min_h < ROW_OVERLAP {
                continue;
            }
            let gap = if b.left > line.right {
                b.left - line.right
            } else if line.left > b.right {
                line.left - b.right
            } else {
                0
            };
            if f64::from(gap) <= max_gap {
                *line = line.merge(b);
                group.push(index);
                merged = true;
                break;
            }
        }
        if !merged {
            lines.push(b.clone());
            members.push(vec![index]);
        }
    }
    let mut out: Vec<(DbBox, Vec<usize>)> = lines.into_iter().zip(members).collect();
    out.sort_by(|a, b| reading_order(&a.0, &b.0));
    out
}

fn vertical_overlap(a: &DbBox, b: &DbBox) -> f64 {
    f64::from((a.bottom.min(b.bottom) - a.top.max(b.top) + 1).max(0))
}

/// Lines at least this many map pixels high crop precisely from the
/// detection pass; shorter ones can lose a quarter of their height to
/// rounding.
const SMALL_MAP_HEIGHT: f64 = 6.0;

/// Screenshots up to 2,880 px, shrunk at most this much for detection, read
/// small text well from the map; a 12 MP photo, shrunk 4×, does not.
const SMALL_TEXT_SHRINK: f64 = 3.0;

/// The height of `b`'s text across its own axis: the box's height for a
/// level line, the distance between its first and last corners for a tilted
/// or vertical one, whose bounds are as tall as it is long, or slanted.
pub(crate) fn text_thickness(b: &DbBox) -> f64 {
    b.quad
        .map_or(f64::from(b.height()), |q| distance(q[0], q[1], q[6], q[7]))
}

/// The distance between two points, as `sqrt(dx² + dy²)` (not `hypot`, whose
/// last bit can differ from the reference's).
pub(crate) fn distance(x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    (dx * dx + dy * dy).sqrt()
}

/// `v` rounded down (or to nearest, or up) to a whole pixel and kept within
/// `lo..=hi`: how every box is turned into source pixels.
pub(crate) fn floor_clamp(v: f64, lo: i32, hi: i32) -> i32 {
    (v.floor() as i64).clamp(i64::from(lo), i64::from(hi)) as i32
}

/// [`floor_clamp`], rounding to the nearest pixel (half away from zero).
pub(crate) fn round_clamp(v: f64, lo: i32, hi: i32) -> i32 {
    (v.round() as i64).clamp(i64::from(lo), i64::from(hi)) as i32
}

/// [`floor_clamp`], rounding up.
pub(crate) fn ceil_clamp(v: f64, lo: i32, hi: i32) -> i32 {
    (v.ceil() as i64).clamp(i64::from(lo), i64::from(hi)) as i32
}

/// The source-pixel rectangle, left, top, width and height, a detected line
/// is drawn in: `b` padded by 15 % of its text's height at the sides, 8 %
/// above and 12 % below (a larger bottom pad made neighbouring paragraphs
/// overlap). The text's height is [`text_thickness`]: a vertical column
/// padded by its length would be five times as wide as its text, over the
/// columns beside it. None when too small.
pub(crate) fn line_rect(
    b: &DbBox,
    sx: f64,
    sy: f64,
    img_w: i32,
    img_h: i32,
) -> Option<(i32, i32, i32, i32)> {
    let t = text_thickness(b);
    let pad_x = (t * 0.15).ceil() as i32 + 1;
    let pad_top = (t * 0.08).ceil() as i32 + 1;
    let pad_bottom = (t * 0.12).ceil() as i32 + 1;
    let bx = floor_clamp(f64::from(b.left - pad_x) * sx, 0, img_w - 1);
    let by = floor_clamp(f64::from(b.top - pad_top) * sy, 0, img_h - 1);
    let bw = round_clamp(f64::from(b.width() + pad_x * 2) * sx, 1, img_w - bx);
    let bh = round_clamp(
        f64::from(b.height() + pad_top + pad_bottom) * sy,
        1,
        img_h - by,
    );
    (bw >= 4 && bh >= 4).then_some((bx, by, bw, bh))
}

/// Whether `b` is a small line on its map: level, under [`SMALL_MAP_HEIGHT`]
/// map pixels, on a map shrunk more than [`SMALL_TEXT_SHRINK`]. `map_scale`
/// is how many of `b`'s pixels one map pixel took, when `b` is in source
/// pixels already (a picture detected in strips); 1 for a box in map pixels.
pub(crate) fn is_small_line(b: &DbBox, sx: f64, sy: f64, map_scale: f64) -> bool {
    sx.max(sy) * map_scale > SMALL_TEXT_SHRINK
        && b.quad.is_none()
        && f64::from(b.height()) < SMALL_MAP_HEIGHT * map_scale
}

/// `lines` with each small line ([`is_small_line`]) widened to the map
/// columns, left and right inclusive, that `reach` finds its ink spans, and
/// pieces of one line that then overlap joined. The detector loses the faint
/// ends of small text on a map shrunk 4×, or reads a line in pieces; what
/// [`small_line_regions`] detects again must hold it whole. Sorted in reading
/// order.
pub(crate) fn reach_small_lines<E>(
    lines: Vec<DbBox>,
    sx: f64,
    sy: f64,
    mut reach: impl FnMut(&DbBox) -> Result<(i32, i32), E>,
    map_scale: f64,
) -> Result<Vec<DbBox>, E> {
    let small = |b: &DbBox| is_small_line(b, sx, sy, map_scale);
    if !lines.iter().any(small) {
        return Ok(lines);
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut small_lines = Vec::new();
    for b in lines {
        if !small(&b) {
            out.push(b);
            continue;
        }
        let (left, right) = reach(&b)?;
        small_lines.push(DbBox::level(
            b.left.min(left),
            b.top,
            b.right.max(right),
            b.bottom,
        ));
    }
    // Two small lines sharing columns and half the shorter one's rows are
    // pieces of one line.
    'join: loop {
        for i in 0..small_lines.len() {
            for j in i + 1..small_lines.len() {
                let (a, b) = (&small_lines[i], &small_lines[j]);
                let rows = a.bottom.min(b.bottom) - a.top.max(b.top) + 1;
                let columns = a.right.min(b.right) - a.left.max(b.left) + 1;
                if columns > 0 && rows * 2 >= a.height().min(b.height()) {
                    small_lines[i] = a.merge(b);
                    small_lines.remove(j);
                    continue 'join;
                }
            }
        }
        break;
    }
    out.extend(small_lines);
    out.sort_by(reading_order);
    Ok(out)
}

/// A box tilted this many degrees or more is not tried for joined lines: the
/// detector tilts a block of lines of different lengths by a degree or two,
/// and a column of vertical text has empty rows between its characters.
const JOINED_MAX_ANGLE: f64 = 10.0;

/// Whether `b` may be several small lines the detector joined: tilted under
/// [`JOINED_MAX_ANGLE`], at least [`SMALL_MAP_HEIGHT`] high on a map shrunk
/// more than [`SMALL_TEXT_SHRINK`]. The picture's empty rows
/// ([`super::gutters::line_bands`]) say whether it is.
pub(crate) fn may_hold_small_lines(b: &DbBox, sx: f64, sy: f64, map_scale: f64) -> bool {
    sx.max(sy) * map_scale > SMALL_TEXT_SHRINK
        && b.angle.abs() < JOINED_MAX_ANGLE
        && f64::from(b.height()) >= SMALL_MAP_HEIGHT * map_scale
}

/// A part of a tilted box spanning less than this share of its width is a
/// neighbour's corner inside the box's bounds, not a line of its own.
const TILTED_PART_WIDTH: f64 = 0.4;

/// A line is at least this many times wider than tall; a column of vertical
/// text cut at its empty rows gives characters about as wide as tall.
const LINE_ASPECT: i32 = 2;

/// `b` (map pixels) cut into the lines `bands` holds, as level boxes with the
/// box's columns. `b` alone when `bands` is one line; when more than one part
/// is under [`LINE_ASPECT`] times as wide as tall (a paragraph's last line
/// may be one word); or when `b` is tilted and a part spans under
/// [`TILTED_PART_WIDTH`] of its `width` source columns. `bands` are spans of
/// source rows counted from row `top`, at `sy` source rows a map row.
pub(crate) fn split_box_at_bands(
    b: DbBox,
    bands: &[LineBand],
    top: i32,
    width: i32,
    sy: f64,
) -> Vec<DbBox> {
    if bands.len() < 2 {
        return vec![b];
    }
    let narrow = bands
        .iter()
        .filter(|band| band.right - band.left < LINE_ASPECT * (band.end - band.top))
        .count();
    if narrow > 1 {
        return vec![b];
    }
    if b.quad.is_some()
        && bands
            .iter()
            .any(|band| f64::from(band.right - band.left) < f64::from(width) * TILTED_PART_WIDTH)
    {
        return vec![b];
    }
    bands
        .iter()
        .map(|band| {
            DbBox::level(
                b.left,
                floor_clamp(f64::from(top + band.top) / sy, b.top, b.bottom),
                b.right,
                floor_clamp(f64::from(top + band.end - 1) / sy, b.top, b.bottom),
            )
        })
        .collect()
}

/// A region of the picture, in source pixels, to detect again at full
/// resolution, and the indices of the lines lying wholly inside it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SmallRegion {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub lines: Vec<usize>,
}

/// Regions of the picture to detect again at full resolution: around level
/// lines under [`SMALL_MAP_HEIGHT`] map pixels on a map shrunk more than
/// [`SMALL_TEXT_SHRINK`], padded by two of their heights and merged where
/// they touch. Each lists the lines lying wholly inside it, which its own
/// detection replaces.
pub(crate) fn small_line_regions(
    lines: &[DbBox],
    sx: f64,
    sy: f64,
    width: i32,
    height: i32,
    map_scale: f64,
) -> Vec<SmallRegion> {
    if sx.max(sy) * map_scale <= SMALL_TEXT_SHRINK {
        return Vec::new();
    }
    let mut rects: Vec<[i32; 4]> = lines
        .iter()
        .filter(|b| is_small_line(b, sx, sy, map_scale))
        .map(|b| {
            let pad = 2 * b.height();
            [
                floor_clamp(f64::from(b.left - pad) * sx, 0, width),
                floor_clamp(f64::from(b.top - pad) * sy, 0, height),
                ceil_clamp(f64::from(b.right + pad + 1) * sx, 0, width),
                ceil_clamp(f64::from(b.bottom + pad + 1) * sy, 0, height),
            ]
        })
        .collect();
    // Merge regions that touch until none do.
    'merge: loop {
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let (a, b) = (rects[i], rects[j]);
                if a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3] {
                    continue;
                }
                rects[i] = [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ];
                rects.remove(j);
                continue 'merge;
            }
        }
        break;
    }
    rects
        .into_iter()
        .map(|r| SmallRegion {
            x: r[0],
            y: r[1],
            w: r[2] - r[0],
            h: r[3] - r[1],
            lines: lines
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    f64::from(b.left) * sx >= f64::from(r[0])
                        && f64::from(b.top) * sy >= f64::from(r[1])
                        && f64::from(b.right + 1) * sx <= f64::from(r[2])
                        && f64::from(b.bottom + 1) * sy <= f64::from(r[3])
                })
                .map(|(i, _)| i)
                .collect(),
        })
        .collect()
}

/// Greedy CTC decoding of a `t` × `c` grid, row-major; class 0 is the blank.
/// Repeats collapse and blanks drop; each surviving class `k` writes
/// `dict[k]`. The confidence is the mean value of the emitted characters,
/// each taken at the first step of its run, as PaddleOCR reports it; 0 when
/// nothing is emitted.
///
/// With `probabilities` each row must sum to 1, as the recognizer's softmax
/// output does. A value above one half is then the row's largest, so the scan
/// stops there: most steps are blanks and stop at once, where a full scan of
/// 18,710 classes cost buddy 3.6 ms a line. The result is the full scan's.
pub(crate) fn ctc_decode(
    grid: &[f32],
    t: usize,
    c: usize,
    dict: &[String],
    probabilities: bool,
) -> (String, f64) {
    // A margin above one half for the float32 rounding in a row's sum.
    let certain = if probabilities { 0.5001 } else { f64::INFINITY };
    let mut text = String::new();
    let mut sum = 0.0;
    let mut emitted = 0;
    let mut prev = usize::MAX;
    for row in grid.chunks_exact(c).take(t) {
        let mut best = 0;
        let mut best_v = f64::from(row[0]);
        let mut k = 1;
        while k < c && best_v <= certain {
            let v = f64::from(row[k]);
            if v > best_v {
                best_v = v;
                best = k;
            }
            k += 1;
        }
        if best != 0 && best != prev && best < dict.len() {
            text.push_str(&dict[best]);
            sum += best_v;
            emitted += 1;
        }
        prev = best;
    }
    let confidence = if emitted == 0 {
        0.0
    } else {
        sum / f64::from(emitted)
    };
    (text, confidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(classes: &[&str]) -> Vec<String> {
        classes.iter().map(|&s| s.to_owned()).collect()
    }

    fn one_hot(classes: &[usize], c: usize) -> Vec<f32> {
        classes
            .iter()
            .flat_map(|&k| (0..c).map(move |i| if i == k { 1.0 } else { 0.0 }))
            .collect()
    }

    /// Rows of 4 classes where class `k` has probability `p` and the others
    /// share the rest.
    fn rows(steps: &[(usize, f32)]) -> Vec<f32> {
        steps
            .iter()
            .flat_map(|&(k, p)| (0..4).map(move |i| if i == k { p } else { (1.0 - p) / 3.0 }))
            .collect()
    }

    #[test]
    fn ctc_collapses_repeats_and_drops_blanks() {
        let d = dict(&["<blank>", "a", "b", "c"]);
        assert_eq!(
            ctc_decode(&one_hot(&[1, 1, 0, 2, 2], 4), 5, 4, &d, false).0,
            "ab"
        );
        // A blank between two of one character keeps both.
        assert_eq!(ctc_decode(&one_hot(&[1, 0, 1], 4), 3, 4, &d, false).0, "aa");
        assert_eq!(ctc_decode(&one_hot(&[0, 0], 4), 2, 4, &d, false).0, "");
    }

    #[test]
    fn ctc_confidence_averages_the_first_step_of_each_emitted_run() {
        let d = dict(&["<blank>", "a", "b", "c"]);
        let (text, confidence) = ctc_decode(
            &rows(&[(0, 0.9), (1, 0.8), (1, 0.7), (0, 0.9), (2, 0.6)]),
            5,
            4,
            &d,
            true,
        );
        assert_eq!(text, "ab");
        assert!((confidence - 0.7).abs() < 1e-6);
        assert_eq!(
            ctc_decode(&rows(&[(0, 0.9), (0, 0.95)]), 2, 4, &d, true),
            (String::new(), 0.0)
        );
    }

    /// A small deterministic generator for the randomized comparisons.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        fn below(&mut self, n: u64) -> usize {
            (self.next() % n) as usize
        }

        fn unit(&mut self) -> f64 {
            self.next() as f64 / f64::from(1u32 << 31)
        }
    }

    /// The plain argmax decoding the early stop must agree with.
    fn ctc_reference(grid: &[f32], t: usize, c: usize, dict: &[String]) -> String {
        let mut out = String::new();
        let mut prev = usize::MAX;
        for i in 0..t {
            let mut best = 0;
            for k in 1..c {
                if grid[i * c + k] > grid[i * c + best] {
                    best = k;
                }
            }
            if best != 0 && best != prev && best < dict.len() {
                out.push_str(&dict[best]);
            }
            prev = best;
        }
        out
    }

    #[test]
    fn ctc_on_probability_rows_stops_early_with_the_full_scans_result() {
        let mut random = Lcg(11);
        for _ in 0..50 {
            let t = 1 + random.below(80);
            let c = 5 + random.below(36);
            let d: Vec<String> = std::iter::once("<blank>".to_owned())
                .chain((1..c - 2).map(|k| format!("c{k}")))
                .collect();
            let mut grid = Vec::with_capacity(t * c);
            for _ in 0..t {
                // A softmax row: mostly one confident class, sometimes a flat
                // row where no class passes one half.
                let logits: Vec<f64> = (0..c)
                    .map(|_| random.unit() * if random.below(2) == 0 { 12.0 } else { 1.0 })
                    .collect();
                let top = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let exps: Vec<f64> = logits.iter().map(|v| (v - top).exp()).collect();
                let sum: f64 = exps.iter().sum();
                grid.extend(exps.iter().map(|e| (e / sum) as f32));
            }
            assert_eq!(
                ctc_decode(&grid, t, c, &d, true).0,
                ctc_reference(&grid, t, c, &d)
            );
        }
    }

    #[test]
    fn ctc_equals_the_reference_on_grids_with_ties() {
        let mut random = Lcg(7);
        for _ in 0..50 {
            let t = 1 + random.below(80);
            let c = 5 + random.below(36);
            let d: Vec<String> = std::iter::once("<blank>".to_owned())
                .chain((1..c - 2).map(|k| format!("c{k}")))
                .collect();
            // Coarse values make ties common, which is where argmax order
            // matters.
            let grid: Vec<f32> = (0..t * c).map(|_| random.below(6) as f32 / 5.0).collect();
            assert_eq!(
                ctc_decode(&grid, t, c, &d, false).0,
                ctc_reference(&grid, t, c, &d)
            );
        }
    }

    fn map_of_rects(w: usize, h: usize, rects: &[[usize; 4]]) -> Vec<f32> {
        let mut m = vec![0.0; w * h];
        for r in rects {
            for y in r[1]..=r[3] {
                for x in r[0]..=r[2] {
                    m[y * w + x] = 1.0;
                }
            }
        }
        m
    }

    #[test]
    fn near_components_on_one_row_merge_and_rows_stay_apart() {
        // Row 1: two words 2 px apart; row 2: one word.
        let map = map_of_rects(30, 12, &[[0, 1, 4, 3], [7, 1, 11, 3], [0, 8, 5, 10]]);
        let boxes = db_boxes(&map, 30, 12, 0.3, 2);
        assert_eq!(boxes.len(), 2);
        assert_eq!((boxes[0].left, boxes[0].right), (0, 11));
        assert_eq!((boxes[1].left, boxes[1].right), (0, 5));
    }

    #[test]
    fn far_apart_components_on_one_row_do_not_merge() {
        let map = map_of_rects(60, 8, &[[0, 1, 3, 3], [50, 1, 53, 3]]);
        assert_eq!(db_boxes(&map, 60, 8, 0.3, 2).len(), 2);
    }

    /// A probability map with filled rotated rectangles: centre, length,
    /// thickness and angle in degrees.
    fn map_with(w: usize, h: usize, rects: &[(f64, f64, f64, f64, f64)]) -> Vec<f32> {
        let mut m = vec![0.0; w * h];
        for &(cx, cy, length, thick, degrees) in rects {
            let (s, c) = degrees.to_radians().sin_cos();
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                    if (dx * c + dy * s).abs() <= length / 2.0
                        && (-dx * s + dy * c).abs() <= thick / 2.0
                    {
                        m[y * w + x] = 1.0;
                    }
                }
            }
        }
        m
    }

    #[test]
    fn a_page_tilted_6_gives_one_tilted_line_per_row() {
        let rects: Vec<_> = [60.0, 120.0, 180.0]
            .iter()
            .map(|&cy| (210.0, cy, 300.0, 10.0, 6.0))
            .collect();
        let boxes = db_boxes(&map_with(420, 260, &rects), 420, 260, 0.2, 8);
        assert_eq!(boxes.len(), 3);
        for b in &boxes {
            assert!(b.quad.is_some());
            assert!((b.angle - 6.0).abs() <= 0.8, "{}", b.angle);
        }
    }

    #[test]
    fn tilted_words_of_one_line_merge_along_the_page_angle() {
        let a = 6f64.to_radians();
        let mut rects = Vec::new();
        for cy in [60.0, 120.0, 180.0] {
            for s in [-100.0, 0.0, 100.0] {
                rects.push((210.0 + s * a.cos(), cy + s * a.sin(), 92.0, 10.0, 6.0));
            }
        }
        let boxes = db_boxes(&map_with(420, 260, &rects), 420, 260, 0.2, 8);
        assert_eq!(boxes.len(), 3);
        for b in &boxes {
            assert!((b.angle - 6.0).abs() <= 0.8, "{}", b.angle);
            // Each spans its three words.
            assert!(b.right - b.left > 280);
        }
    }

    #[test]
    fn a_vertical_column_on_a_level_page_is_its_own_line_along_its_axis() {
        let map = map_with(
            300,
            260,
            &[
                (110.0, 40.0, 180.0, 10.0, 0.0),
                (110.0, 80.0, 180.0, 10.0, 0.0),
                (110.0, 120.0, 180.0, 10.0, 0.0),
                (260.0, 130.0, 200.0, 12.0, 90.0),
            ],
        );
        let boxes = db_boxes(&map, 300, 260, 0.2, 8);
        assert_eq!(boxes.len(), 4);
        let columns: Vec<_> = boxes.iter().filter(|b| b.quad.is_some()).collect();
        assert_eq!(columns.len(), 1);
        assert!((columns[0].angle - 90.0).abs() <= 0.5);
    }

    #[test]
    fn vertical_columns_on_a_tilted_page_are_lines_of_their_own() {
        let mut rects = vec![(210.0, 40.0, 300.0, 10.0, 4.0)];
        rects.extend(
            [150.0, 180.0, 210.0]
                .iter()
                .map(|&cx| (cx, 240.0, 240.0, 12.0, 94.0)),
        );
        let boxes = db_boxes(&map_with(420, 420, &rects), 420, 420, 0.2, 8);
        assert_eq!(boxes.len(), 4);
        let columns: Vec<_> = boxes
            .iter()
            .filter(|b| (b.angle.abs() - 90.0).abs() < 10.0)
            .collect();
        assert_eq!(columns.len(), 3);
        for c in columns {
            assert!(c.right - c.left < 40, "one column wide");
        }
    }

    #[test]
    fn a_short_line_on_a_tilted_page_takes_the_page_angle() {
        let mut rects: Vec<_> = [60.0, 120.0, 180.0]
            .iter()
            .map(|&cy| (210.0, cy, 300.0, 10.0, 6.0))
            .collect();
        // A short word whose own shape says 0°.
        rects.push((200.0, 250.0, 22.0, 12.0, 0.0));
        let boxes = db_boxes(&map_with(420, 300, &rects), 420, 300, 0.2, 8);
        assert_eq!(boxes.len(), 4);
        assert!((boxes[3].angle - 6.0).abs() <= 0.8, "{}", boxes[3].angle);
    }

    #[test]
    fn near_level_lines_keep_axis_aligned_boxes() {
        let rects: Vec<_> = [40.0, 90.0, 140.0]
            .iter()
            .map(|&cy| (210.0, cy, 300.0, 10.0, 0.6))
            .collect();
        let boxes = db_boxes(&map_with(420, 200, &rects), 420, 200, 0.2, 8);
        assert_eq!(boxes.len(), 3);
        for b in &boxes {
            assert_eq!((b.quad, b.angle), (None, 0.0));
        }
    }

    #[test]
    fn a_single_tall_glyph_stays_in_its_level_line() {
        // A "1" just after the word.
        let map = map_with(
            300,
            100,
            &[
                (80.0, 50.0, 120.0, 10.0, 0.0),
                (150.0, 48.0, 14.0, 4.0, 90.0),
            ],
        );
        let boxes = db_boxes(&map, 300, 100, 0.2, 8);
        assert_eq!(boxes.len(), 1);
        assert!(boxes[0].quad.is_none());
    }

    #[test]
    fn a_level_line_pads_by_its_height() {
        assert_eq!(
            line_rect(&DbBox::level(10, 20, 109, 39), 1.0, 1.0, 1000, 1000),
            Some((6, 17, 108, 27))
        );
    }

    #[test]
    fn a_vertical_column_pads_by_its_width_across_not_its_length() {
        let column = DbBox {
            quad: Some([120.0, 50.0, 120.0, 450.0, 100.0, 450.0, 100.0, 50.0]),
            angle: 90.0,
            ..DbBox::level(100, 50, 119, 449)
        };
        assert_eq!(text_thickness(&column), 20.0);
        assert_eq!(
            line_rect(&column, 1.0, 1.0, 1000, 1000),
            Some((96, 47, 28, 407))
        );
    }

    #[test]
    fn a_tilted_line_pads_by_its_thickness_not_its_slanted_bounds() {
        // 400 long and 21 thick at about 10 degrees: its bounds are 89 high.
        let line = DbBox {
            quad: Some([3.6, 0.0, 397.5, 69.5, 393.9, 89.2, 0.0, 20.7]),
            angle: 10.0,
            ..DbBox::level(0, 0, 397, 88)
        };
        assert!((text_thickness(&line) - 21.0).abs() < 0.05);
        let (_, _, w, h) = line_rect(&line, 1.0, 1.0, 1000, 1000).unwrap();
        assert_eq!((w, h), (398 + 2 * 5, 89 + 3 + 4));
    }

    #[test]
    fn a_line_rect_scales_to_the_picture_and_stays_inside_it() {
        assert_eq!(
            line_rect(&DbBox::level(0, 0, 9, 9), 4.0, 4.0, 30, 30),
            Some((0, 0, 30, 30))
        );
    }

    #[test]
    fn a_turned_line_two_strips_saw_in_pieces_is_read_around_both() {
        let piece = |top: f64, bottom: f64| {
            let r = rect_along(&[40.0, top, 60.0, top, 60.0, bottom, 40.0, bottom], 90.0);
            DbBox {
                quad: Some(r.quad),
                angle: r.angle,
                ..DbBox::level(40, top.floor() as i32, 59, bottom.ceil() as i32 - 1)
            }
        };
        let merged = merge_line_views(&piece(0.0, 120.0), &piece(100.0, 300.0), 100, 400);
        assert_eq!(
            (merged.left, merged.top, merged.right, merged.bottom),
            (40, 0, 59, 299)
        );
        let q = merged.quad.unwrap();
        assert!(
            ((q[2] - q[0]).hypot(q[3] - q[1]) - 300.0).abs() < 0.5,
            "both pieces, top to bottom"
        );
        assert_eq!(merged.angle, 90.0);

        let level = merge_line_views(
            &DbBox::level(0, 10, 50, 20),
            &DbBox::level(40, 12, 120, 22),
            200,
            100,
        );
        assert_eq!(level, DbBox::level(0, 10, 120, 22));
    }

    #[test]
    fn a_line_in_source_pixels_is_small_by_the_map_it_was_found_on() {
        let line = DbBox::level(100, 100, 400, 114);
        assert!(!is_small_line(&line, 1.0, 1.0, 1.0));
        assert!(is_small_line(&line, 1.0, 1.0, 4.0));
        assert!(!is_small_line(&line, 1.0, 1.0, 2.0), "not shrunk 3x");
        assert!(
            small_line_regions(std::slice::from_ref(&line), 1.0, 1.0, 2000, 2000, 1.0).is_empty()
        );
        assert_eq!(
            small_line_regions(&[line], 1.0, 1.0, 2000, 2000, 4.0),
            [SmallRegion {
                x: 70,
                y: 70,
                w: 361,
                h: 75,
                lines: vec![0]
            }]
        );
        let joined = DbBox::level(0, 0, 400, 29);
        assert!(!may_hold_small_lines(&joined, 1.0, 1.0, 1.0));
        assert!(may_hold_small_lines(&joined, 1.0, 1.0, 4.0));
        assert!(
            !may_hold_small_lines(&DbBox::level(0, 0, 400, 19), 1.0, 1.0, 4.0),
            "one small line, five map pixels"
        );
    }

    #[test]
    fn a_box_at_least_a_small_line_high_on_a_map_shrunk_past_3x_may_hold_lines() {
        assert!(may_hold_small_lines(
            &DbBox::level(10, 50, 90, 66),
            4.0,
            4.0,
            1.0
        ));
        assert!(may_hold_small_lines(
            &DbBox::level(10, 50, 90, 55),
            4.0,
            4.0,
            1.0
        ));
        // A paragraph of many lines is taller than wide.
        assert!(may_hold_small_lines(
            &DbBox::level(10, 50, 60, 150),
            4.0,
            4.0,
            1.0
        ));
        assert!(!may_hold_small_lines(
            &DbBox::level(10, 50, 90, 66),
            3.0,
            3.0,
            1.0
        ));
        assert!(may_hold_small_lines(
            &DbBox::level(10, 50, 90, 66),
            1.0,
            3.5,
            1.0
        ));
        assert!(!may_hold_small_lines(
            &DbBox::level(10, 50, 90, 54),
            4.0,
            4.0,
            1.0
        ));
    }

    fn tilted(angle: f64) -> DbBox {
        DbBox {
            quad: Some([10.0, 50.0, 90.0, 52.0, 90.0, 66.0, 10.0, 64.0]),
            angle,
            ..DbBox::level(10, 50, 90, 66)
        }
    }

    #[test]
    fn a_box_tilted_under_10_may_hold_lines_a_steeper_one_not() {
        assert!(may_hold_small_lines(&tilted(1.5), 4.0, 4.0, 1.0));
        assert!(may_hold_small_lines(&tilted(-9.9), 4.0, 4.0, 1.0));
        assert!(!may_hold_small_lines(&tilted(10.0), 4.0, 4.0, 1.0));
        assert!(!may_hold_small_lines(&tilted(-30.0), 4.0, 4.0, 1.0));
    }

    fn band(top: i32, end: i32, left: i32, right: i32) -> LineBand {
        LineBand {
            top,
            end,
            left,
            right,
        }
    }

    fn rows_of(boxes: &[DbBox]) -> Vec<(i32, i32, i32, i32)> {
        boxes
            .iter()
            .map(|b| (b.left, b.top, b.right, b.bottom))
            .collect()
    }

    #[test]
    fn each_band_of_source_rows_becomes_a_level_part_with_the_boxs_columns() {
        // A box from map row 50 to 70 (source rows 200 to 283 at 4×) holding
        // four 13-row lines.
        let parts = split_box_at_bands(
            DbBox::level(10, 50, 90, 70),
            &[
                band(0, 13, 0, 320),
                band(24, 37, 0, 320),
                band(48, 61, 0, 320),
                band(72, 84, 0, 320),
            ],
            200,
            324,
            4.0,
        );
        assert_eq!(
            rows_of(&parts),
            [
                (10, 50, 90, 53),
                (10, 56, 90, 59),
                (10, 62, 90, 65),
                (10, 68, 90, 70)
            ]
        );
        assert!(parts.iter().all(|p| p.quad.is_none()));
    }

    #[test]
    fn parts_stay_inside_the_box() {
        let parts = split_box_at_bands(
            DbBox::level(10, 50, 90, 60),
            &[band(0, 20, 0, 320), band(30, 60, 0, 320)],
            196,
            324,
            4.0,
        );
        assert_eq!(
            parts.iter().map(|b| (b.top, b.bottom)).collect::<Vec<_>>(),
            [(50, 53), (56, 60)]
        );
    }

    #[test]
    fn one_band_leaves_the_box_as_it_is() {
        let b = tilted(1.5);
        assert_eq!(
            split_box_at_bands(b.clone(), &[band(4, 30, 0, 320)], 200, 324, 4.0),
            [b]
        );
    }

    #[test]
    fn a_tilted_box_splits_only_when_every_part_spans_40_percent_of_its_width() {
        let b = DbBox {
            quad: Some([10.0, 50.0, 90.0, 52.0, 90.0, 70.0, 10.0, 68.0]),
            angle: 1.5,
            ..DbBox::level(10, 50, 90, 70)
        };
        // Ragged lines, the shortest 45 % of the box: lines.
        assert_eq!(
            split_box_at_bands(
                b.clone(),
                &[band(0, 13, 0, 300), band(24, 37, 20, 166)],
                200,
                324,
                4.0
            )
            .len(),
            2
        );
        // A neighbour's corner in the bounds of a tilted line: not a line.
        assert_eq!(
            split_box_at_bands(
                b.clone(),
                &[band(0, 40, 0, 300), band(50, 62, 250, 320)],
                200,
                324,
                4.0
            ),
            [b]
        );
    }

    #[test]
    fn a_column_of_vertical_text_cut_into_characters_stays_whole() {
        let b = DbBox::level(10, 50, 16, 90);
        let bands = [band(0, 14, 0, 14), band(18, 32, 0, 15), band(36, 50, 0, 14)];
        assert_eq!(split_box_at_bands(b.clone(), &bands, 200, 28, 4.0), [b]);
    }

    #[test]
    fn one_part_about_as_wide_as_tall_is_no_column() {
        // A paragraph's last line can be one word.
        let parts = split_box_at_bands(
            DbBox::level(10, 50, 90, 70),
            &[band(0, 13, 0, 320), band(24, 37, 0, 20)],
            200,
            324,
            4.0,
        );
        assert_eq!(parts.len(), 2);
    }

    fn reached(lines: Vec<DbBox>, scale: f64, reach: (i32, i32)) -> Vec<(i32, i32, i32, i32)> {
        let Ok(lines) = reach_small_lines(
            lines,
            scale,
            scale,
            |_| Ok::<_, std::convert::Infallible>(reach),
            1.0,
        );
        rows_of(&lines)
    }

    #[test]
    fn a_small_line_takes_the_columns_its_ink_reaches_others_stay() {
        let lines = vec![
            DbBox::level(40, 100, 60, 103),
            DbBox::level(40, 120, 60, 131),
        ];
        assert_eq!(
            reached(lines, 4.0, (10, 90)),
            [(10, 100, 90, 103), (40, 120, 60, 131)]
        );
    }

    #[test]
    fn nothing_reaches_on_a_map_shrunk_3x_or_less() {
        assert_eq!(
            reached(vec![DbBox::level(40, 100, 60, 103)], 3.0, (10, 90)),
            [(40, 100, 60, 103)]
        );
    }

    #[test]
    fn a_reach_never_narrows_the_box() {
        assert_eq!(
            reached(vec![DbBox::level(40, 100, 60, 103)], 4.0, (45, 50)),
            [(40, 100, 60, 103)]
        );
    }

    #[test]
    fn pieces_of_one_line_that_now_overlap_become_one_line() {
        let lines = vec![
            DbBox::level(20, 100, 30, 103),
            DbBox::level(60, 101, 70, 104),
        ];
        assert_eq!(reached(lines, 4.0, (10, 90)), [(10, 100, 90, 104)]);
    }

    #[test]
    fn lines_on_other_rows_stay_apart_however_far_they_reach() {
        let lines = vec![
            DbBox::level(20, 100, 30, 103),
            DbBox::level(20, 106, 30, 109),
        ];
        assert_eq!(
            reached(lines, 4.0, (10, 90)),
            [(10, 100, 90, 103), (10, 106, 90, 109)]
        );
    }

    #[test]
    fn no_small_line_regions_unless_the_map_shrank_more_than_3x() {
        assert!(
            small_line_regions(&[DbBox::level(10, 10, 60, 13)], 3.0, 3.0, 1000, 1000, 1.0)
                .is_empty()
        );
    }

    #[test]
    fn lines_tall_enough_on_the_map_need_no_region() {
        assert!(
            small_line_regions(&[DbBox::level(10, 10, 60, 16)], 4.0, 4.0, 4000, 4000, 1.0)
                .is_empty()
        );
        // Six map pixels is tall enough; five is not.
        assert!(!is_small_line(&DbBox::level(10, 10, 60, 15), 4.0, 4.0, 1.0));
        assert!(is_small_line(&DbBox::level(10, 10, 60, 14), 4.0, 4.0, 1.0));
    }

    #[test]
    fn tilted_lines_are_left_to_their_own_crops() {
        let line = DbBox {
            quad: Some([10.0, 10.0, 60.0, 10.0, 60.0, 13.0, 10.0, 13.0]),
            angle: 1.0,
            ..DbBox::level(10, 10, 60, 13)
        };
        assert!(small_line_regions(&[line], 4.0, 4.0, 4000, 4000, 1.0).is_empty());
    }

    #[test]
    fn nearby_small_lines_share_a_region_and_a_far_one_has_its_own() {
        let regions = small_line_regions(
            &[
                DbBox::level(100, 300, 340, 303), // 4 map px high
                DbBox::level(100, 306, 330, 309),
                DbBox::level(100, 312, 250, 317), // 6 high: readable, but inside
                DbBox::level(100, 500, 200, 520), // outside
                DbBox::level(800, 900, 860, 903),
            ],
            4.0,
            4.0,
            4000,
            4000,
            1.0,
        );
        assert_eq!(regions.len(), 2);
        // The small lines padded by two of their 4 px heights, scaled by 4.
        assert_eq!(
            (regions[0].x, regions[0].y, regions[0].w, regions[0].h),
            (368, 1168, 1028, 104)
        );
        assert_eq!(regions[0].lines, [0, 1, 2]);
        assert_eq!(regions[1].lines, [4]);
    }

    #[test]
    fn a_line_reaching_out_of_a_region_keeps_its_own_box() {
        let regions = small_line_regions(
            &[
                DbBox::level(100, 300, 340, 303),
                DbBox::level(20, 296, 250, 301), // starts left of the region
                DbBox::level(120, 296, 600, 301), // ends right of it
                DbBox::level(120, 285, 250, 296), // starts above it
            ],
            4.0,
            4.0,
            4000,
            4000,
            1.0,
        );
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].lines, [0]);
    }

    #[test]
    fn small_line_regions_stay_inside_the_picture() {
        let regions = small_line_regions(&[DbBox::level(0, 0, 50, 3)], 4.0, 4.0, 300, 200, 1.0);
        let r = &regions[0];
        assert_eq!((r.x, r.y), (0, 0));
        assert!(r.x + r.w <= 300 && r.y + r.h <= 200);
    }
}
