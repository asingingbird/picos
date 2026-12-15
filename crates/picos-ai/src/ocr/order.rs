//! Reading order (DESIGN.md §6.9): regions ordered by cutting them at their
//! widest empty bands, and lines no layout block holds cut into regions the
//! same way.
//!
//! Rectangles are fractions of the picture, (left, top, width, height);
//! `across`, the picture's width over its height, makes gaps across and down
//! compare in pixels.

/// The order to read `regions` in, as indices into it; `regions` come top to
/// bottom, then left to right.
///
/// Where narrow regions stand in columns, the regions crossing their gutter
/// (a heading, a caption across them) are read in turn with the runs between
/// them; otherwise the regions are cut at their widest empty band, rows
/// before columns unless a column gutter is about twice as wide and the two
/// sides stand side by side, sharing a row (a chat's bubbles, left and right,
/// are read down the page in turn; a grid of cards, as far apart both ways,
/// row by row). Regions with no empty band between them go top to bottom,
/// then left.
pub(crate) fn order_regions(regions: &[[f64; 4]], across: f64) -> Vec<usize> {
    cut_regions(regions, (0..regions.len()).collect(), across, 0)
}

fn right(r: &[f64; 4]) -> f64 {
    r[0] + r[2]
}

fn bottom(r: &[f64; 4]) -> f64 {
    r[1] + r[3]
}

fn cut_regions(rects: &[[f64; 4]], regions: Vec<usize>, across: f64, depth: usize) -> Vec<usize> {
    if regions.len() <= 1 || depth > 40 {
        return regions;
    }
    let top_then_left = |a: &usize, b: &usize| {
        let (ra, rb) = (&rects[*a], &rects[*b]);
        ra[1]
            .total_cmp(&rb[1])
            .then(ra[0].total_cmp(&rb[0]))
            .then(a.cmp(b))
    };

    // A gutter between narrow regions (columns), and the regions crossing it
    // (a heading, a caption across the columns): those split the rest into
    // runs read in turn, each cut at the gutter below.
    let left_edge = regions
        .iter()
        .map(|&i| rects[i][0])
        .fold(f64::INFINITY, f64::min);
    let right_edge = regions
        .iter()
        .map(|&i| right(&rects[i]))
        .fold(f64::NEG_INFINITY, f64::max);
    let narrow: Vec<usize> = regions
        .iter()
        .copied()
        .filter(|&i| rects[i][2] < (right_edge - left_edge) / 2.0)
        .collect();
    let gutter = if narrow.len() < 2 {
        None
    } else {
        widest_gap(narrow.iter().map(|&i| (rects[i][0], right(&rects[i]))))
    };
    if let Some((g0, g1)) = gutter {
        let mut crossing: Vec<usize> = regions
            .iter()
            .copied()
            .filter(|&i| rects[i][0] < g1 && right(&rects[i]) > g0)
            .collect();
        crossing.sort_by(top_then_left);
        if !crossing.is_empty() && crossing.len() < regions.len() {
            let rest: Vec<usize> = regions
                .iter()
                .copied()
                .filter(|i| !crossing.contains(i))
                .collect();
            let mut out: Vec<usize> = Vec::with_capacity(regions.len());
            for &spanner in &crossing {
                let above = rects[spanner][1] + rects[spanner][3] / 2.0;
                let run: Vec<usize> = rest
                    .iter()
                    .copied()
                    .filter(|&i| rects[i][1] + rects[i][3] / 2.0 < above && !out.contains(&i))
                    .collect();
                out.extend(cut_regions(rects, run, across, depth + 1));
                out.push(spanner);
            }
            let tail: Vec<usize> = rest.iter().copied().filter(|i| !out.contains(i)).collect();
            out.extend(cut_regions(rects, tail, across, depth + 1));
            return out;
        }
    }

    let row = widest_gap(regions.iter().map(|&i| (rects[i][1], bottom(&rects[i]))));
    let col = widest_gap(regions.iter().map(|&i| (rects[i][0], right(&rects[i]))));
    let row_width = row.map_or(0.0, |(a, b)| b - a);
    let col_width = col.map_or(0.0, |(a, b)| (b - a) * across);
    let split = |cut: f64, end: fn(&[f64; 4]) -> f64| {
        let (before, after): (Vec<usize>, Vec<usize>) =
            regions.iter().partition(|&&i| end(&rects[i]) <= cut);
        let mut out = cut_regions(rects, before, across, depth + 1);
        out.extend(cut_regions(rects, after, across, depth + 1));
        out
    };
    // Columns when their gutter is about twice the row gap or more, and when
    // they stand side by side.
    let cut = col.map_or(0.0, |(a, b)| (a + b) / 2.0);
    let side_by_side = col.is_some()
        && regions.iter().any(|&a| {
            let a = &rects[a];
            right(a) <= cut
                && regions.iter().any(|&b| {
                    rects[b][0] >= cut && a[1] < bottom(&rects[b]) && rects[b][1] < bottom(a)
                })
        });
    if let Some((r0, r1)) = row
        && (!side_by_side || col_width < 1.9 * row_width)
    {
        return split((r0 + r1) / 2.0, bottom);
    }
    if col.is_some() {
        return split(cut, right);
    }
    let mut sorted = regions;
    sorted.sort_by(top_then_left);
    sorted
}

/// The widest empty band between `spans` (start, end) along one axis, from
/// where one ends to where the next begins; None when they overlap.
/// Equal-width ties prefer the gap closest to the center so evenly spaced rows
/// split into balanced halves rather than hitting the recursion depth cap.
fn widest_gap(spans: impl Iterator<Item = (f64, f64)>) -> Option<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = spans.collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let first_start = spans.first()?.0;
    let last_end = spans
        .iter()
        .map(|&(_, end)| end)
        .fold(f64::NEG_INFINITY, f64::max);
    let center = (first_start + last_end) / 2.0;
    let mut best: Option<(f64, f64)> = None;
    let mut reach = spans.first()?.1;
    for &(start, end) in &spans[1..] {
        if start > reach {
            let width = start - reach;
            let better = match best {
                None => true,
                Some((a, b)) => {
                    let best_width = b - a;
                    if (width - best_width).abs() <= 1e-6 {
                        let mid = (reach + start) / 2.0;
                        let best_mid = (a + b) / 2.0;
                        (mid - center).abs() < (best_mid - center).abs()
                    } else {
                        width > best_width
                    }
                }
            };
            if better {
                best = Some((reach, start));
            }
        }
        reach = reach.max(end);
    }
    best
}

/// How many line heights wide a gutter between columns of level text must
/// be: measured in fractions of the width against fractions of the height,
/// it was 0.45 of a line on a phone screenshot and 1.6 on a desktop one.
pub(crate) const GUTTER_LINES: f64 = 1.6;

/// `lines` cut into blocks in reading order at their widest empty bands: what
/// a layout region would be where the layout model found none. Each column of
/// text stays one block however its rows interleave with a neighbour's, where
/// a scan line by line down the page would break it at every line of the
/// column beside it. Blocks hold indices into `lines`.
pub(crate) fn line_blocks(lines: &[[f64; 4]], across: f64) -> Vec<Vec<usize>> {
    if lines.is_empty() {
        return Vec::new();
    }
    let all: Vec<usize> = (0..lines.len()).collect();
    let lead = leading(lines, &all).unwrap_or(0.0);
    xy_cut(lines, all, lead, across / GUTTER_LINES, 0)
}

/// The nearest line above `b` in its column among `lines`: ending above its
/// middle and overlapping it side to side.
pub(crate) fn line_above(rects: &[[f64; 4]], lines: &[usize], b: usize) -> Option<usize> {
    let rb = &rects[b];
    let mut best: Option<usize> = None;
    for &a in lines {
        let ra = &rects[a];
        if a == b || ra[1] + ra[3] / 2.0 >= rb[1] + rb[3] / 2.0 || bottom(ra) > rb[1] + rb[3] / 2.0
        {
            continue;
        }
        if right(ra).min(right(rb)) <= ra[0].max(rb[0]) {
            continue;
        }
        if best.is_none_or(|best| bottom(ra) > bottom(&rects[best])) {
            best = Some(a);
        }
    }
    best
}

/// The usual gap from a line to the line under it, in line heights: the
/// median over each line and the one above it in its column. None when no
/// line has one above it.
pub(crate) fn leading(rects: &[[f64; 4]], lines: &[usize]) -> Option<f64> {
    let mut gaps: Vec<f64> = lines
        .iter()
        .filter_map(|&b| {
            line_above(rects, lines, b).map(|a| {
                let (ra, rb) = (&rects[a], &rects[b]);
                (rb[1] - bottom(ra)).max(0.0) / ((ra[3] + rb[3]) / 2.0)
            })
        })
        .collect();
    gaps.sort_by(f64::total_cmp);
    gaps.get(gaps.len() / 2).copied()
}

/// `lines` cut into blocks in reading order, recursively at the widest empty
/// band across them: a row band at least a line height wide and clearly
/// wider than the usual line spacing `lead`, else a column gutter at least a
/// line height wide; rows first unless a gutter is twice as wide. A width
/// counts `across` heights.
pub(crate) fn xy_cut(
    rects: &[[f64; 4]],
    lines: Vec<usize>,
    lead: f64,
    across: f64,
    depth: usize,
) -> Vec<Vec<usize>> {
    if lines.len() <= 1 || depth > 30 {
        return vec![lines];
    }
    let mut heights: Vec<f64> = lines.iter().map(|&i| rects[i][3]).collect();
    heights.sort_by(f64::total_cmp);
    let unit = heights[heights.len() / 2];
    let row_min = unit * (1.6 * lead).max(1.0);

    let row = widest_gap(lines.iter().map(|&i| (rects[i][1], bottom(&rects[i]))));
    let col = widest_gap(lines.iter().map(|&i| (rects[i][0], right(&rects[i]))));
    let row_width = row.map_or(0.0, |(a, b)| b - a);
    let col_width = col.map_or(0.0, |(a, b)| (b - a) * across);
    let split = |cut: f64, end: fn(&[f64; 4]) -> f64| {
        let (before, after): (Vec<usize>, Vec<usize>) =
            lines.iter().partition(|&&i| end(&rects[i]) <= cut);
        let mut out = xy_cut(rects, before, lead, across, depth + 1);
        out.extend(xy_cut(rects, after, lead, across, depth + 1));
        out
    };
    // Lines left and right of a gutter, each on rows of their own (a chat's
    // bubbles), are read in turn down the page.
    let cut = col.map_or(0.0, |(a, b)| (a + b) / 2.0);
    let side_by_side = col.is_some()
        && lines.iter().any(|&a| {
            let a = &rects[a];
            right(a) <= cut
                && lines.iter().any(|&b| {
                    rects[b][0] >= cut && a[1] < bottom(&rects[b]) && rects[b][1] < bottom(a)
                })
        });
    if let Some((r0, r1)) = row
        && ((col.is_some() && !side_by_side && row_width >= unit)
            || (row_width >= row_min && row_width >= col_width / 2.0))
    {
        return split((r0 + r1) / 2.0, bottom);
    }
    if let Some((c0, c1)) = col
        && col_width >= unit
    {
        return split((c0 + c1) / 2.0, right);
    }
    if let Some((r0, r1)) = row
        && row_width >= row_min
    {
        return split((r0 + r1) / 2.0, bottom);
    }
    vec![lines]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(regions: &[(&str, [f64; 4])], across: f64) -> Vec<String> {
        let rects: Vec<[f64; 4]> = regions.iter().map(|r| r.1).collect();
        order_regions(&rects, across)
            .into_iter()
            .map(|i| regions[i].0.to_owned())
            .collect()
    }

    #[test]
    fn two_columns_a_picture_across_two_more_columns_each_tier_left_then_right() {
        let regions = [
            ("top left", [0.05, 0.05, 0.4, 0.3]),
            ("top right", [0.55, 0.05, 0.4, 0.3]),
            ("bottom left", [0.05, 0.65, 0.4, 0.3]),
            ("bottom right", [0.55, 0.65, 0.4, 0.3]),
        ];
        assert_eq!(
            order(&regions, 1.0),
            ["top left", "top right", "bottom left", "bottom right"]
        );
    }

    #[test]
    fn a_centred_title_over_two_columns_then_each_column_whole() {
        let regions = [
            ("title", [0.2, 0.02, 0.6, 0.05]),
            ("left 1", [0.05, 0.1, 0.4, 0.2]),
            ("right 1", [0.55, 0.1, 0.4, 0.25]),
            ("left 2", [0.05, 0.32, 0.4, 0.2]),
            ("right 2", [0.55, 0.37, 0.4, 0.2]),
        ];
        assert_eq!(
            order(&regions, 1.0),
            ["title", "left 1", "left 2", "right 1", "right 2"]
        );
    }

    #[test]
    fn a_grid_of_cards_as_far_apart_both_ways_reads_row_by_row() {
        let regions = [
            ("a", [0.05, 0.05, 0.4, 0.2]),
            ("b", [0.5, 0.05, 0.4, 0.2]),
            ("c", [0.05, 0.3, 0.4, 0.2]),
            ("d", [0.5, 0.3, 0.4, 0.2]),
        ];
        assert_eq!(order(&regions, 1.0), ["a", "b", "c", "d"]);
    }

    #[test]
    fn gaps_across_are_measured_in_pixels() {
        // On a phone screenshot, 0.1 of the width is less than 0.05 of the
        // height: the row cut comes first.
        let regions = [
            ("a", [0.05, 0.05, 0.4, 0.2]),
            ("b", [0.55, 0.05, 0.4, 0.2]),
            ("c", [0.05, 0.3, 0.4, 0.2]),
            ("d", [0.55, 0.3, 0.4, 0.2]),
        ];
        assert_eq!(order(&regions, 0.45), ["a", "b", "c", "d"]);
        assert_eq!(order(&regions, 3.0), ["a", "c", "b", "d"]);
    }

    #[test]
    fn a_chats_bubbles_left_and_right_read_in_turn_down_the_page() {
        let regions = [
            ("left 1", [0.05, 0.05, 0.4, 0.1]),
            ("right 1", [0.55, 0.17, 0.4, 0.1]),
            ("left 2", [0.05, 0.29, 0.4, 0.1]),
            ("right 2", [0.55, 0.41, 0.4, 0.1]),
        ];
        assert_eq!(
            order(&regions, 1.0),
            ["left 1", "right 1", "left 2", "right 2"]
        );
    }

    #[test]
    fn two_interleaved_columns_of_lines_are_two_blocks() {
        // Four lines a column, the right column's rows half a row lower, on a
        // 1080 × 400 picture.
        let (w, h) = (1080.0, 400.0);
        let mut lines = Vec::new();
        for row in 0..4 {
            let row = f64::from(row);
            lines.push([40.0 / w, (40.0 + 40.0 * row) / h, 260.0 / w, 24.0 / h]);
            lines.push([600.0 / w, (60.0 + 40.0 * row) / h, 270.0 / w, 24.0 / h]);
        }
        assert_eq!(
            line_blocks(&lines, w / h),
            [vec![0, 2, 4, 6], vec![1, 3, 5, 7]]
        );
    }

    #[test]
    fn paragraphs_split_where_the_gap_is_clearly_wider_than_their_leading() {
        // Two paragraphs of three lines, 10 px apart within, 40 px between.
        let lines: Vec<[f64; 4]> = [0.0, 30.0, 60.0, 120.0, 150.0, 180.0]
            .iter()
            .map(|&top| [0.1, top / 400.0, 0.6, 20.0 / 400.0])
            .collect();
        assert_eq!(line_blocks(&lines, 1.0), [vec![0, 1, 2], vec![3, 4, 5]]);
    }

    #[test]
    fn widest_gap_splits_evenly_spaced_spans_near_center() {
        let spans: Vec<(f64, f64)> = (0..50)
            .map(|i| (f64::from(i) * 0.02, f64::from(i) * 0.02 + 0.01))
            .collect();
        let (a, b) = widest_gap(spans.into_iter()).unwrap();
        let mid = (a + b) / 2.0;
        assert!(
            (mid - 0.5).abs() < 0.05,
            "expected balanced midpoint near 0.5, got {mid}"
        );
    }
}
