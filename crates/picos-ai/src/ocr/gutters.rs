//! What the picture's own pixels say about detected lines (DESIGN.md §6.9):
//! column gutters inside a line, empty rows between small lines the detector
//! joined, and how far a small line's ink reaches.
//!
//! The detector reads two columns 24 px apart as one line: its probability
//! stays high across the gutter, so the gutter is found in the picture
//! instead, as a run of empty columns much wider than a word space that other
//! rows have in the same place. Word spaces wander from row to row; gutters
//! and table gaps stay put.

use image::RgbImage;

/// A run at least this many core heights wide may be a gutter; word spaces
/// measure about 0.7.
const CANDIDATE: f64 = 1.2;

/// A gutter only two rows share must be at least this many core heights wide.
const TWO_ROWS: f64 = 1.6;

/// Rows whose centres are within this many core heights can share a gutter;
/// line spacing puts neighbouring rows 2–5 core heights apart.
const REACH: f64 = 6.0;

/// Grey values (integer Rec. 601 luma) of the `width` × `height` region at
/// (`x`, `y`) of `image`, row by row.
pub(crate) fn gray_band(image: &RgbImage, x: u32, y: u32, width: u32, height: u32) -> Vec<u8> {
    let stride = image.width() as usize * 3;
    let raw = image.as_raw();
    let mut out = Vec::with_capacity(width as usize * height as usize);
    for j in y..y + height {
        let row = &raw[j as usize * stride + x as usize * 3..][..width as usize * 3];
        out.extend(row.as_chunks::<3>().0.iter().map(|p| {
            ((299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2])) / 1000) as u8
        }));
    }
    out
}

/// The background grey of `band`, its median, and the least difference from
/// it that is ink: a third of the band's strongest contrast, and at least 24
/// grey levels, so noise is not ink and faint text is. None when nothing in
/// the band is ink.
fn ink_levels(band: &[u8]) -> Option<(i32, i32)> {
    // The median from a histogram: sorting every line's pixels cost buddy
    // half a second on a 12 MP photo.
    let mut histogram = [0usize; 256];
    for &v in band {
        histogram[usize::from(v)] += 1;
    }
    let mut background = 0;
    let mut seen = 0;
    while background < 255 {
        seen += histogram[background];
        if seen > band.len() / 2 {
            break;
        }
        background += 1;
    }
    let background = background as i32;
    let contrast = band
        .iter()
        .map(|&v| (i32::from(v) - background).abs())
        .max()
        .unwrap_or(0);
    let threshold = (contrast / 3).max(24);
    (contrast >= threshold).then_some((background, threshold))
}

/// Runs of columns with no ink in `band` (`width` × `height`), as (first
/// empty column, first inked column after it); runs touching either edge are
/// padding, not gaps. Ink is as [`ink_levels`] has it.
pub(crate) fn ink_free_runs(band: &[u8], width: usize, height: usize) -> Vec<(i32, i32)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let Some((background, threshold)) = ink_levels(band) else {
        return Vec::new();
    };
    let mut inked = vec![false; width];
    for row in band.chunks_exact(width) {
        for (x, &v) in row.iter().enumerate() {
            if (i32::from(v) - background).abs() >= threshold {
                inked[x] = true;
            }
        }
    }
    let mut runs = Vec::new();
    let mut start = None;
    let mut seen_ink = false;
    for (x, &ink) in inked.iter().enumerate() {
        if !ink {
            if start.is_none() && seen_ink {
                start = Some(x as i32);
            }
            continue;
        }
        if let Some(s) = start.take() {
            runs.push((s, x as i32));
        }
        seen_ink = true;
    }
    runs
}

/// A part shorter than this share of the tallest part of a box is an accent,
/// a dot or an underline, and joins the line nearest to it.
const PART_OF_LINE: f64 = 1.0 / 3.0;

/// One text line found in a band of the picture: rows `top` to `end` and
/// columns `left` to `right`, first inked to one past the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineBand {
    pub top: i32,
    pub end: i32,
    pub left: i32,
    pub right: i32,
}

/// The text lines in `band` (one detected box, in source pixels), split at
/// the empty rows between them. A part under [`PART_OF_LINE`] of the tallest
/// joins the part nearer to it, the one below on a tie. Empty when nothing
/// is ink.
pub(crate) fn line_bands(band: &[u8], width: usize, height: usize) -> Vec<LineBand> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let Some((background, threshold)) = ink_levels(band) else {
        return Vec::new();
    };
    let mut parts: Vec<LineBand> = Vec::new();
    let (mut start, mut left, mut right) = (None, width as i32, 0);
    for y in 0..=height {
        let inked = if y < height {
            let row = &band[y * width..(y + 1) * width];
            let ink = |v: &u8| (i32::from(*v) - background).abs() >= threshold;
            row.iter()
                .position(ink)
                .map(|first| (first, row.iter().rposition(ink).unwrap_or(first)))
        } else {
            None
        };
        if let Some((first, last)) = inked {
            start.get_or_insert(y as i32);
            left = left.min(first as i32);
            right = right.max(last as i32 + 1);
        } else if let Some(top) = start.take() {
            parts.push(LineBand {
                top,
                end: y as i32,
                left,
                right,
            });
            left = width as i32;
            right = 0;
        }
    }
    while parts.len() > 1 {
        let tallest = parts.iter().map(|p| p.end - p.top).max().unwrap_or(0);
        let mut shortest: Option<usize> = None;
        for (i, p) in parts.iter().enumerate() {
            let h = p.end - p.top;
            if f64::from(h) < f64::from(tallest) * PART_OF_LINE
                && shortest.is_none_or(|s| h < parts[s].end - parts[s].top)
            {
                shortest = Some(i);
            }
        }
        let Some(shortest) = shortest else { break };
        let p = parts[shortest];
        let above = (shortest > 0).then(|| p.top - parts[shortest - 1].end);
        let below = (shortest + 1 < parts.len()).then(|| parts[shortest + 1].top - p.end);
        let into = match (above, below) {
            (above, Some(below)) if above.is_none_or(|above| below <= above) => shortest + 1,
            _ => shortest - 1,
        };
        let q = parts[into];
        parts[into] = LineBand {
            top: p.top.min(q.top),
            end: p.end.max(q.end),
            left: p.left.min(q.left),
            right: p.right.max(q.right),
        };
        parts.remove(shortest);
    }
    parts
}

/// The columns, first inked to one past the last, that one line's ink spans
/// in `band` (the line's rows across the picture, `width` × `height`),
/// reaching out from its detected columns `left` to `right` over empty runs
/// narrower than `gap`. Ink is as [`ink_levels`] has it in the detected
/// columns; with none there, those columns are the answer.
pub(crate) fn ink_reach(
    band: &[u8],
    width: usize,
    height: usize,
    left: i32,
    right: i32,
    gap: i32,
) -> (i32, i32) {
    let (l, r) = (left as usize, right as usize);
    let part: Vec<u8> = (0..height)
        .flat_map(|y| band[y * width + l..y * width + r].iter().copied())
        .collect();
    let Some((background, threshold)) = ink_levels(&part) else {
        return (left, right);
    };
    let inked = |x: usize| {
        (0..height).any(|y| (i32::from(band[y * width + x]) - background).abs() >= threshold)
    };
    let mut first = left;
    let mut run = 0;
    for x in (0..l).rev() {
        if inked(x) {
            first = x as i32;
            run = 0;
        } else {
            run += 1;
            if run >= gap {
                break;
            }
        }
    }
    let mut end = right;
    run = 0;
    for x in r..width {
        if inked(x) {
            end = x as i32 + 1;
            run = 0;
        } else {
            run += 1;
            if run >= gap {
                break;
            }
        }
    }
    (first, end)
}

/// [`ink_reach`] of the part `start` to `end` along an axis `limit` long,
/// reading only a window of it: `read(from, to)` gives the band of positions
/// `from` to `to` along the axis as columns, `across` high. The window starts
/// eight `gap`s past the part and doubles while the ink may run past its
/// edge: reading a 4,000 px picture's rows for every small line is slow.
pub(crate) fn ink_reach_windowed(
    start: i32,
    end: i32,
    limit: i32,
    across: usize,
    gap: i32,
    mut read: impl FnMut(i32, i32) -> Vec<u8>,
) -> (i32, i32) {
    let mut margin = (8 * gap).max(end - start);
    loop {
        let from = (start - margin).max(0);
        let to = (end + margin).min(limit);
        let (first, last) = ink_reach(
            &read(from, to),
            (to - from) as usize,
            across,
            start - from,
            end - from,
            gap,
        );
        let open = (from > 0 && first < gap) || (to < limit && to - from - last < gap);
        if !open {
            return (first + from, last + from);
        }
        margin *= 2;
    }
}

/// `band` (`width` × `height`) turned so its rows are columns, for
/// [`ink_reach`] to measure rows.
pub(crate) fn transpose_band(band: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; band.len()];
    for y in 0..height {
        for x in 0..width {
            out[x * height + y] = band[y * width + x];
        }
    }
    out
}

/// A detected line in source pixels, with its [`ink_free_runs`] in x.
#[derive(Clone, Debug)]
pub(crate) struct GutterLine {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub runs: Vec<(f64, f64)>,
}

/// A visual row's empty runs, with its centre and the height of its text
/// core (the detector's box) as the unit of every rule.
#[derive(Clone, Debug)]
pub(crate) struct GutterRow {
    pub cy: f64,
    pub height: f64,
    pub gaps: Vec<(f64, f64)>,
}

/// For each of `lines`, the runs inside it that are gutters.
///
/// Lines side by side, overlapping vertically by at least half the shorter,
/// form one visual row, and the space between them is a gap of that row too:
/// cells the detector kept apart in other rows then line up a gap it bridged
/// in this one. Only gaps inside a line are cut.
pub(crate) fn line_cuts(lines: &[GutterLine]) -> Vec<Vec<(f64, f64)>> {
    let cy = |i: usize| (lines[i].top + lines[i].bottom) / 2.0;
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|&a, &b| cy(a).total_cmp(&cy(b)));
    let bounds = |row: &[usize]| {
        let top = row
            .iter()
            .map(|&j| lines[j].top)
            .fold(f64::INFINITY, f64::min);
        let bottom = row
            .iter()
            .map(|&j| lines[j].bottom)
            .fold(f64::NEG_INFINITY, f64::max);
        (top, bottom)
    };
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in order {
        if let Some(row) = rows.last_mut() {
            let (top, bottom) = bounds(row);
            let line = &lines[i];
            let overlap = bottom.min(line.bottom) - top.max(line.top);
            let shorter = (bottom - top).min(line.bottom - line.top);
            if shorter > 0.0 && overlap >= 0.5 * shorter {
                row.push(i);
                continue;
            }
        }
        rows.push(vec![i]);
    }
    let gutter_rows: Vec<GutterRow> = rows
        .iter_mut()
        .map(|row| {
            row.sort_by(|&a, &b| lines[a].left.total_cmp(&lines[b].left));
            let mut gaps: Vec<(f64, f64)> = row
                .iter()
                .flat_map(|&i| lines[i].runs.iter().copied())
                .collect();
            let mut right = lines[row[0]].right;
            for &i in &row[1..] {
                if lines[i].left > right {
                    gaps.push((right, lines[i].left));
                }
                right = right.max(lines[i].right);
            }
            let mut heights: Vec<f64> = row
                .iter()
                .map(|&i| lines[i].bottom - lines[i].top)
                .collect();
            heights.sort_by(f64::total_cmp);
            let (top, bottom) = bounds(row);
            GutterRow {
                cy: (top + bottom) / 2.0,
                height: heights[heights.len() / 2],
                gaps,
            }
        })
        .collect();
    let cuts = gutter_cuts(&gutter_rows);
    let mut out = vec![Vec::new(); lines.len()];
    for (row, row_cuts) in rows.iter().zip(&cuts) {
        for &(start, end) in row_cuts {
            for &i in row {
                if lines[i].left < start && end < lines[i].right {
                    out[i].push((start, end));
                }
            }
        }
    }
    out
}

/// For each row, the gaps it splits at.
///
/// A gap at least [`CANDIDATE`] core heights wide is a candidate. Candidates
/// in rows whose centres are within [`REACH`] core heights, overlapping by at
/// least half the narrower one, line up; a chain of them is one gutter. A
/// gutter splits every row it crosses when it spans three rows, or two with a
/// gap at least [`TWO_ROWS`] core heights wide. A row nothing lines up with
/// never splits.
pub(crate) fn gutter_cuts(rows: &[GutterRow]) -> Vec<Vec<(f64, f64)>> {
    let nodes: Vec<(usize, f64, f64)> = rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.gaps
                .iter()
                .filter(|(start, end)| end - start >= CANDIDATE * row.height)
                .map(move |&(s, e)| (r, s, e))
        })
        .collect();
    let mut cuts = vec![Vec::new(); rows.len()];
    if nodes.len() < 2 {
        return cuts;
    }
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        let mut i = i;
        while parent[i] != root {
            (parent[i], i) = (root, parent[i]);
        }
        root
    }
    for a in 0..nodes.len() {
        for b in a + 1..nodes.len() {
            let (ra, sa, ea) = nodes[a];
            let (rb, sb, eb) = nodes[b];
            if ra == rb {
                continue;
            }
            let unit = rows[ra].height.max(rows[rb].height);
            if (rows[ra].cy - rows[rb].cy).abs() > REACH * unit {
                continue;
            }
            let overlap = ea.min(eb) - sa.max(sb);
            if overlap < 0.5 * (ea - sa).min(eb - sb) {
                continue;
            }
            let (root_a, root_b) = (find(&mut parent, a), find(&mut parent, b));
            parent[root_a] = root_b;
        }
    }
    // How many rows each gutter spans.
    let roots: Vec<usize> = (0..nodes.len()).map(|n| find(&mut parent, n)).collect();
    for (n, &(row, start, end)) in nodes.iter().enumerate() {
        let mut shared: Vec<usize> = nodes
            .iter()
            .zip(&roots)
            .filter(|(_, root)| **root == roots[n])
            .map(|(node, _)| node.0)
            .collect();
        shared.sort_unstable();
        shared.dedup();
        let shared = shared.len();
        if shared >= 3 || (shared == 2 && end - start >= TWO_ROWS * rows[row].height) {
            cuts[row].push((start, end));
        }
    }
    cuts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `width` × `height` white band with ink in columns `from..=to` of
    /// each span, rows 2 to `height - 3`.
    fn band(width: usize, height: usize, ink: &[(usize, usize)], shade: u8) -> Vec<u8> {
        let mut band = vec![255; width * height];
        for &(from, to) in ink {
            for y in 2..height - 2 {
                band[y * width + from..=y * width + to].fill(shade);
            }
        }
        band
    }

    #[test]
    fn gray_band_reads_a_region_as_integer_luma() {
        let image = RgbImage::from_fn(30, 9, |x, y| {
            image::Rgb([(x * 8) as u8, (y * 25) as u8, ((x * y) % 256) as u8])
        });
        let expected: Vec<u8> = (2..7)
            .flat_map(|y| {
                (4..24).map(move |x| (299 * x * 8 + 587 * y * 25 + 114 * ((x * y) % 256)) / 1000)
            })
            .map(|v| v as u8)
            .collect();
        assert_eq!(gray_band(&image, 4, 2, 20, 5), expected);
    }

    #[test]
    fn ink_free_runs_finds_the_empty_runs_between_ink_not_at_the_edges() {
        let b = band(100, 14, &[(10, 30), (35, 50), (70, 90)], 0);
        assert_eq!(ink_free_runs(&b, 100, 14), [(31, 35), (51, 70)]);
    }

    #[test]
    fn faint_ink_still_counts_as_ink() {
        let b = band(60, 14, &[(5, 20), (40, 55)], 200);
        assert_eq!(ink_free_runs(&b, 60, 14), [(21, 40)]);
    }

    #[test]
    fn a_band_with_no_ink_has_no_runs() {
        assert!(ink_free_runs(&band(40, 10, &[], 0), 40, 10).is_empty());
    }

    /// A `width`-wide band with ink in the rows `rows` (first, last), in
    /// every third column from 4 to `width - 5`, as glyph strokes are: text
    /// inks a small share of its box, and the median grey is the paper.
    fn rows_band(width: usize, height: usize, rows: &[(usize, usize)], shade: u8) -> Vec<u8> {
        let mut band = vec![255; width * height];
        for &(from, to) in rows {
            for y in from..=to {
                for x in (4..width - 4).step_by(3) {
                    band[y * width + x] = shade;
                }
            }
        }
        band
    }

    fn rows_of(bands: &[LineBand]) -> Vec<(i32, i32)> {
        bands.iter().map(|b| (b.top, b.end)).collect()
    }

    #[test]
    fn four_close_lines_are_four_bands_from_first_ink_to_last() {
        let b = rows_band(200, 100, &[(3, 16), (27, 40), (51, 64), (75, 88)], 0);
        assert_eq!(
            rows_of(&line_bands(&b, 200, 100)),
            [(3, 17), (27, 41), (51, 65), (75, 89)]
        );
    }

    #[test]
    fn each_band_spans_its_own_inked_columns() {
        // A long line over a short last line.
        let mut b = vec![255; 120 * 40];
        for (from, to, left, right) in [(2, 15, 10, 110), (24, 37, 10, 40)] {
            for y in from..=to {
                for x in (left..=right).step_by(2) {
                    b[y * 120 + x] = 0;
                }
            }
        }
        let columns: Vec<_> = line_bands(&b, 120, 40)
            .iter()
            .map(|b| (b.left, b.right))
            .collect();
        assert_eq!(columns, [(10, 111), (10, 41)]);
    }

    #[test]
    fn an_accent_above_or_an_underline_below_stays_with_its_line() {
        // An accent 3 rows tall a row above a 14-row line; an underline 2
        // rows tall below the next line.
        let b = rows_band(120, 60, &[(2, 4), (6, 19), (30, 43), (46, 47)], 0);
        assert_eq!(rows_of(&line_bands(&b, 120, 60)), [(2, 20), (30, 48)]);
    }

    #[test]
    fn a_mark_as_far_from_the_line_above_as_below_joins_the_one_below() {
        let b = rows_band(120, 44, &[(2, 15), (19, 21), (25, 38)], 0);
        assert_eq!(rows_of(&line_bands(&b, 120, 44)), [(2, 16), (19, 39)]);
    }

    #[test]
    fn one_line_with_no_empty_row_inside_is_one_band() {
        let b = rows_band(120, 30, &[(3, 25)], 0);
        assert_eq!(rows_of(&line_bands(&b, 120, 30)), [(3, 26)]);
    }

    #[test]
    fn lines_of_different_heights_split_when_each_is_a_third_of_the_tallest() {
        // 14 rows, then 8 rows (lowercase without ascenders).
        let b = rows_band(120, 40, &[(2, 15), (24, 31)], 0);
        assert_eq!(rows_of(&line_bands(&b, 120, 40)), [(2, 16), (24, 32)]);
        // A 30-row heading over a 14-row line.
        let heading = rows_band(120, 70, &[(2, 31), (44, 57)], 0);
        assert_eq!(rows_of(&line_bands(&heading, 120, 70)), [(2, 32), (44, 58)]);
    }

    #[test]
    fn faint_lines_split_as_dark_ones_do() {
        let b = rows_band(120, 50, &[(3, 16), (27, 40)], 200);
        assert_eq!(rows_of(&line_bands(&b, 120, 50)), [(3, 17), (27, 41)]);
    }

    #[test]
    fn a_band_with_no_ink_is_no_line() {
        assert!(line_bands(&rows_band(40, 20, &[], 0), 40, 20).is_empty());
    }

    /// One 14-row line across a `width`-column band: words (first, last
    /// column), strokes in every other column.
    fn words(width: usize, spans: &[(usize, usize)], shade: u8) -> Vec<u8> {
        let mut b = vec![255; width * 14];
        for &(from, to) in spans {
            for y in 2..12 {
                for x in (from..=to).step_by(2) {
                    b[y * width + x] = shade;
                }
            }
        }
        b
    }

    #[test]
    fn ink_reaches_over_word_spaces_to_where_the_line_ends() {
        // Words 6 columns apart; the detector saw only the middle word.
        let b = words(400, &[(40, 80), (86, 140), (146, 200), (206, 250)], 0);
        assert_eq!(ink_reach(&b, 400, 14, 146, 201, 17), (40, 251));
    }

    #[test]
    fn ink_reach_stops_at_a_gap_as_wide_as_gap() {
        // A 17-column gap on the left, a 30-column gutter on the right.
        let b = words(400, &[(20, 60), (78, 140), (146, 200), (231, 300)], 0);
        assert_eq!(ink_reach(&b, 400, 14, 146, 201, 17), (78, 201));
    }

    #[test]
    fn pieces_of_one_line_reach_the_same_ends() {
        let b = words(400, &[(40, 80), (86, 140), (146, 200), (206, 250)], 0);
        assert_eq!(
            ink_reach(&b, 400, 14, 40, 81, 17),
            ink_reach(&b, 400, 14, 206, 251, 17)
        );
    }

    #[test]
    fn faint_ink_is_ink_measured_against_the_detected_part() {
        let b = words(400, &[(40, 80), (86, 140), (146, 200)], 200);
        assert_eq!(ink_reach(&b, 400, 14, 86, 141, 17), (40, 201));
    }

    #[test]
    fn a_part_with_no_ink_keeps_its_columns() {
        let b = words(400, &[(300, 340)], 0);
        assert_eq!(ink_reach(&b, 400, 14, 100, 150, 17), (100, 150));
    }

    #[test]
    fn ink_reaching_the_edge_ends_there() {
        // Strokes in even columns: the last is 398.
        let b = words(400, &[(0, 80), (86, 399)], 0);
        assert_eq!(ink_reach(&b, 400, 14, 86, 141, 17), (0, 399));
    }

    /// Columns `from` to `to` of `band`, `width` wide and 14 high.
    fn slice(band: &[u8], width: usize, from: i32, to: i32) -> Vec<u8> {
        let (from, to) = (from as usize, to as usize);
        (0..14)
            .flat_map(|y| band[y * width + from..y * width + to].iter().copied())
            .collect()
    }

    #[test]
    fn windowed_reach_matches_reading_the_whole_band_in_one_small_window() {
        let b = words(2000, &[(900, 940), (946, 1000), (1006, 1050)], 0);
        let mut windows = Vec::new();
        let reach = ink_reach_windowed(946, 1001, 2000, 14, 17, |from, to| {
            windows.push((from, to));
            slice(&b, 2000, from, to)
        });
        assert_eq!(reach, ink_reach(&b, 2000, 14, 946, 1001, 17));
        assert_eq!(reach, (900, 1051));
        assert_eq!(windows.len(), 1);
        assert!(windows[0].1 - windows[0].0 < 400);
    }

    #[test]
    fn windowed_reach_widens_while_the_ink_runs_to_the_windows_edge() {
        // One line across the whole band, words 6 columns apart.
        let spans: Vec<_> = (0..1990).step_by(50).map(|x| (x, x + 43)).collect();
        let b = words(2000, &spans, 0);
        let mut windows = Vec::new();
        let reach = ink_reach_windowed(1000, 1044, 2000, 14, 17, |from, to| {
            windows.push((from, to));
            slice(&b, 2000, from, to)
        });
        assert_eq!(reach, ink_reach(&b, 2000, 14, 1000, 1044, 17));
        assert!(windows.len() > 1);
        assert_eq!(windows.last(), Some(&(0, 2000)));
    }

    #[test]
    fn windowed_reach_widens_on_either_side_alone() {
        // A line from the band's start ending at the detected part, then a
        // line far to the right of it.
        let left: Vec<(usize, usize)> = (0..1040).step_by(50).map(|x| (x, x + 43)).collect();
        let right: Vec<(usize, usize)> = (960..1990).step_by(50).map(|x| (x, x + 43)).collect();
        for (spans, start, end) in [(left, 1000, 1044), (right, 960, 1004)] {
            let b = words(2000, &spans, 0);
            let reach = ink_reach_windowed(start, end, 2000, 14, 17, |from, to| {
                slice(&b, 2000, from, to)
            });
            assert_eq!(reach, ink_reach(&b, 2000, 14, start, end, 17));
        }
    }

    #[test]
    fn transposed_rows_become_columns() {
        assert_eq!(
            transpose_band(&[1, 2, 3, 4, 5, 6], 3, 2),
            [1, 4, 2, 5, 3, 6]
        );
    }

    #[test]
    fn a_block_of_lines_reaches_up_and_down_over_the_gaps_between_them() {
        // Five 12-row lines 8 rows apart in a 40-column band; the middle three
        // were found. Turned, ink_reach measures rows.
        let mut b = vec![255; 40 * 120];
        for top in [10, 30, 50, 70, 90] {
            for y in top..top + 12 {
                for x in (2..38).step_by(2) {
                    b[y * 40 + x] = 0;
                }
            }
        }
        assert_eq!(
            ink_reach(&transpose_band(&b, 40, 120), 120, 40, 30, 82, 14),
            (10, 102)
        );
    }

    fn line(left: f64, right: f64, top: f64, runs: &[(f64, f64)]) -> GutterLine {
        GutterLine {
            left,
            right,
            top,
            bottom: top + 10.0,
            runs: runs.to_vec(),
        }
    }

    #[test]
    fn separate_cells_in_other_rows_line_a_merged_rows_gap_up() {
        // Row 1 reads "2 $3.50" as one line; rows 2-4 have the two cells as
        // separate lines, 24 px apart at the same place.
        let mut lines = vec![
            line(0.0, 60.0, 0.0, &[]),
            line(100.0, 200.0, 0.0, &[(115.0, 139.0)]),
        ];
        for top in [40.0, 80.0, 120.0] {
            lines.extend([
                line(0.0, 60.0, top, &[]),
                line(100.0, 114.0, top, &[]),
                line(139.0, 200.0, top, &[]),
            ]);
        }
        let cuts = line_cuts(&lines);
        assert_eq!(cuts[1], [(115.0, 139.0)]);
        assert!(cuts.iter().enumerate().all(|(i, c)| i == 1 || c.is_empty()));
    }

    #[test]
    fn lines_side_by_side_need_nothing_cut() {
        let lines: Vec<_> = [0.0, 40.0, 80.0]
            .iter()
            .flat_map(|&top| [line(0.0, 60.0, top, &[]), line(90.0, 200.0, top, &[])])
            .collect();
        assert!(line_cuts(&lines).iter().all(Vec::is_empty));
    }

    /// Rows 10 px high and 40 px apart; word gaps are 4–6 px, gutters 18.
    fn row(cy: f64, gaps: &[(f64, f64)]) -> GutterRow {
        GutterRow {
            cy,
            height: 10.0,
            gaps: gaps.to_vec(),
        }
    }

    const WORDS: [(f64, f64); 2] = [(30.0, 34.0), (60.0, 66.0)];

    #[test]
    fn three_rows_sharing_a_gutter_all_split_there() {
        let cuts = gutter_cuts(&[
            row(0.0, &[WORDS[0], WORDS[1], (100.0, 118.0)]),
            row(40.0, &[(45.0, 50.0), (101.0, 119.0)]),
            row(80.0, &[(20.0, 25.0), (99.0, 117.0), (140.0, 145.0)]),
        ]);
        assert_eq!(
            cuts,
            [
                vec![(100.0, 118.0)],
                vec![(101.0, 119.0)],
                vec![(99.0, 117.0)]
            ]
        );
    }

    #[test]
    fn word_gaps_never_cut_even_when_they_line_up() {
        let cuts = gutter_cuts(&[row(0.0, &WORDS), row(40.0, &WORDS), row(80.0, &WORDS)]);
        assert!(cuts.iter().all(Vec::is_empty));
    }

    #[test]
    fn a_single_row_never_splits() {
        assert!(gutter_cuts(&[row(0.0, &[(100.0, 130.0)])])[0].is_empty());
    }

    #[test]
    fn two_rows_split_only_at_a_wide_gutter() {
        let wide = gutter_cuts(&[row(0.0, &[(100.0, 118.0)]), row(40.0, &[(101.0, 119.0)])]);
        assert_eq!(wide, [vec![(100.0, 118.0)], vec![(101.0, 119.0)]]);
        // 13 px is a candidate (≥ 12) but too narrow for two rows (16).
        let narrow = gutter_cuts(&[row(0.0, &[(100.0, 113.0)]), row(40.0, &[(101.0, 114.0)])]);
        assert!(narrow.iter().all(Vec::is_empty));
    }

    #[test]
    fn staggered_gaps_do_not_line_up() {
        let cuts = gutter_cuts(&[
            row(0.0, &[(100.0, 118.0)]),
            row(40.0, &[(130.0, 148.0)]),
            row(80.0, &[(160.0, 178.0)]),
        ]);
        assert!(cuts.iter().all(Vec::is_empty));
    }

    #[test]
    fn rows_far_apart_do_not_support_each_other() {
        let cuts = gutter_cuts(&[row(0.0, &[(100.0, 118.0)]), row(70.0, &[(101.0, 119.0)])]);
        assert!(cuts.iter().all(Vec::is_empty));
    }
}
