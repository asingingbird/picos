//! Document layout (DESIGN.md §6.9): PaddleOCR's PicoDet-S CDLA model
//! (`layout_cdla.onnx`) finds blocks of text, titles, captions and the like,
//! which group lines into regions by a learned layout rather than geometry
//! alone.
//!
//! Model input `image`: 1 × 3 × 800 × 608, RGB with ImageNet's mean and std.
//! Outputs: for each of the strides 8, 16, 32 and 64, class scores
//! (1 × N × 10) and box distributions (1 × N × 32: 8 bins for each side).
//! A box is decoded as the expected distance over its side's bins (a softmax)
//! times the stride, from its anchor's centre; then per-class non-maximum
//! suppression.

/// Input width and height.
pub(crate) const INPUT_W: u32 = 608;
pub(crate) const INPUT_H: u32 = 800;

const STRIDES: [usize; 4] = [8, 16, 32, 64];
const BINS: usize = 8;
const CLASSES: usize = 10;
const SCORE_THRESHOLD: f64 = 0.4;
const NMS_IOU: f64 = 0.5;

/// A block the layout model found: its class (0 text, 1 title, 2 figure,
/// 3 figure caption, 4 table, 5 table caption, 6 header, 7 footer,
/// 8 reference, 9 equation), score, and rectangle as fractions of the
/// picture (left, top, width, height).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayoutBlock {
    pub class: usize,
    pub score: f32,
    pub rect: [f64; 4],
}

/// One output of the model: its shape and values.
pub(crate) struct Output<'a> {
    pub shape: &'a [i64],
    pub data: &'a [f32],
}

/// The blocks in the model's `outputs`, after suppression and
/// [`drop_nested`]; none when the outputs are not the eight this model gives.
pub(crate) fn decode(outputs: &[Output<'_>]) -> Vec<LayoutBlock> {
    let mut scores: Vec<&Output<'_>> = Vec::new();
    let mut boxes: Vec<&Output<'_>> = Vec::new();
    for output in outputs {
        match output.shape {
            [_, _, c] if *c as usize == CLASSES => scores.push(output),
            [_, _, c] if *c as usize == 4 * BINS => boxes.push(output),
            _ => {}
        }
    }
    // The largest grid is the finest stride.
    scores.sort_by_key(|o| std::cmp::Reverse(o.shape[1]));
    boxes.sort_by_key(|o| std::cmp::Reverse(o.shape[1]));
    if scores.len() != STRIDES.len() || boxes.len() != STRIDES.len() {
        return Vec::new();
    }
    let mut blocks = Vec::new();
    for ((stride, cls), reg) in STRIDES.into_iter().zip(scores).zip(boxes) {
        let columns = (INPUT_W as usize).div_ceil(stride);
        if cls.shape[1] != reg.shape[1] || cls.shape[1] < 0 {
            continue;
        }
        let n = cls.shape[1] as usize;
        if cls.data.len() < n.saturating_mul(CLASSES) || reg.data.len() < n.saturating_mul(4 * BINS)
        {
            continue;
        }
        for i in 0..n {
            let row = &cls.data[i * CLASSES..(i + 1) * CLASSES];
            let mut best = 0;
            for c in 1..CLASSES {
                if row[c] > row[best] {
                    best = c;
                }
            }
            if !row[best].is_finite() || f64::from(row[best]) < SCORE_THRESHOLD {
                continue;
            }
            let cx = ((i % columns) as f64 + 0.5) * stride as f64;
            let cy = ((i / columns) as f64 + 0.5) * stride as f64;
            let d: [f64; 4] = std::array::from_fn(|side| {
                let bins = &reg.data[i * 4 * BINS + side * BINS..][..BINS];
                // Log-sum-exp stabilized softmax so extreme logits never overflow to NaN.
                let max = bins
                    .iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .fold(f32::NEG_INFINITY, f32::max);
                if !max.is_finite() {
                    return 0.0;
                }
                let exps: [f64; BINS] = std::array::from_fn(|b| {
                    let v = f64::from(bins[b] - max);
                    if v.is_finite() { v.exp() } else { 0.0 }
                });
                let sum: f64 = exps.iter().sum();
                let dist: f64 = if sum > 0.0 && sum.is_finite() {
                    exps.iter()
                        .enumerate()
                        .map(|(b, e)| b as f64 * (e / sum))
                        .sum()
                } else {
                    0.0
                };
                dist * stride as f64
            });
            let (x1, y1) = (
                (cx - d[0]) / f64::from(INPUT_W),
                (cy - d[1]) / f64::from(INPUT_H),
            );
            let (x2, y2) = (
                (cx + d[2]) / f64::from(INPUT_W),
                (cy + d[3]) / f64::from(INPUT_H),
            );
            blocks.push(LayoutBlock {
                class: best,
                score: row[best],
                rect: [x1, y1, x2 - x1, y2 - y1],
            });
        }
    }
    drop_nested(suppress(blocks))
}

/// Per-class non-maximum suppression, the most confident first.
fn suppress(mut blocks: Vec<LayoutBlock>) -> Vec<LayoutBlock> {
    blocks.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut removed = vec![false; blocks.len()];
    let mut kept = Vec::new();
    for i in 0..blocks.len() {
        if removed[i] {
            continue;
        }
        for j in i + 1..blocks.len() {
            if !removed[j]
                && blocks[j].class == blocks[i].class
                && iou(&blocks[i].rect, &blocks[j].rect) > NMS_IOU
            {
                removed[j] = true;
            }
        }
        kept.push(blocks[i].clone());
    }
    kept
}

fn iou(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let iw = ((a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0])).max(0.0);
    let ih = ((a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1])).max(0.0);
    let inter = iw * ih;
    let union = a[2] * a[3] + b[2] * b[3] - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// The share of `a`'s area inside `b`.
fn inside(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let iw = ((a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0])).max(0.0);
    let ih = ((a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1])).max(0.0);
    let area = a[2] * a[3];
    if area <= 0.0 { 0.0 } else { iw * ih / area }
}

/// `blocks` without one lying mostly (70 % or more) inside another, of any
/// class: suppression is per class, so a page photo came back as a text
/// block and a figure block almost alike, and a phone screenshot as a block
/// with two more inside it; lines then went to whichever overlapped them
/// most, a paragraph's first line to one region and the rest to another. Of
/// two such blocks the one kept is a table before text (any text-like class)
/// before a figure or an equation, then the larger.
pub(crate) fn drop_nested(blocks: Vec<LayoutBlock>) -> Vec<LayoutBlock> {
    fn rank(b: &LayoutBlock) -> u8 {
        match b.class {
            4 => 2,     // table
            2 | 9 => 0, // figure, equation
            _ => 1,
        }
    }
    let mut dropped = vec![false; blocks.len()];
    for i in 0..blocks.len() {
        for j in 0..blocks.len() {
            if i == j || dropped[i] || dropped[j] {
                continue;
            }
            let (a, b) = (&blocks[i], &blocks[j]);
            if inside(&a.rect, &b.rect).max(inside(&b.rect, &a.rect)) < 0.7 {
                continue;
            }
            let keep_a = if rank(a) != rank(b) {
                rank(a) > rank(b)
            } else {
                a.rect[2] * a.rect[3] >= b.rect[2] * b.rect[3]
            };
            dropped[if keep_a { j } else { i }] = true;
        }
    }
    blocks
        .into_iter()
        .zip(dropped)
        .filter(|(_, d)| !d)
        .map(|(b, _)| b)
        .collect()
}

/// The block of `blocks` (rectangles as fractions of the picture) that a
/// line at `line` no block holds continues: one ending directly above it, no
/// farther than the line's own height, overlapping it across by at least half
/// its width; the nearest. The layout model often leaves a paragraph's last
/// line out of its block. Not a block below it: a sentence's last line just
/// above the next block belongs with the lines above it.
pub(crate) fn block_continued(line: &[f64; 4], blocks: &[[f64; 4]]) -> Option<usize> {
    let mut best = None;
    let mut nearest = f64::INFINITY;
    for (k, b) in blocks.iter().enumerate() {
        let across = (line[0] + line[2]).min(b[0] + b[2]) - line[0].max(b[0]);
        if across < line[2] / 2.0 {
            continue;
        }
        let gap = line[1] - (b[1] + b[3]);
        if gap < 0.0 || gap > line[3] || gap >= nearest {
            continue;
        }
        nearest = gap;
        best = Some(k);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(class: usize, rect: [f64; 4], score: f32) -> LayoutBlock {
        LayoutBlock { class, score, rect }
    }

    #[test]
    fn a_block_inside_another_of_its_class_goes_and_the_larger_stays() {
        let outer = block(8, [0.05, 0.24, 0.86, 0.35], 0.9);
        let inner = block(8, [0.05, 0.24, 0.86, 0.11], 0.95);
        assert_eq!(drop_nested(vec![inner, outer.clone()]), [outer]);
    }

    #[test]
    fn of_a_text_block_and_a_figure_almost_alike_the_text_stays() {
        let figure = block(2, [0.146, 0.129, 0.82, 0.723], 0.95);
        let text = block(0, [0.147, 0.129, 0.813, 0.718], 0.6);
        assert_eq!(drop_nested(vec![figure, text.clone()]), [text]);
    }

    #[test]
    fn a_title_inside_a_text_block_goes_and_a_table_keeps_text_inside_it() {
        let body = block(0, [0.05, 0.2, 0.9, 0.4], 0.9);
        let title = block(1, [0.05, 0.3, 0.9, 0.1], 0.9);
        assert_eq!(drop_nested(vec![title, body.clone()]), [body]);
        let table = block(4, [0.1, 0.5, 0.8, 0.3], 0.5);
        let cell = block(0, [0.12, 0.55, 0.3, 0.05], 0.9);
        assert_eq!(drop_nested(vec![cell, table.clone()]), [table]);
    }

    #[test]
    fn blocks_that_only_touch_or_overlap_a_little_both_stay() {
        let a = block(0, [0.1, 0.1, 0.8, 0.2], 0.9);
        let b = block(1, [0.1, 0.28, 0.8, 0.2], 0.9);
        assert_eq!(drop_nested(vec![a.clone(), b.clone()]), [a, b]);
    }

    const ABOVE: [f64; 4] = [0.1, 0.2, 0.6, 0.3];

    #[test]
    fn a_line_just_under_a_block_across_it_continues_it() {
        assert_eq!(block_continued(&[0.1, 0.51, 0.4, 0.02], &[ABOVE]), Some(0));
    }

    #[test]
    fn a_line_farther_than_its_height_below_beside_or_above_continues_nothing() {
        assert_eq!(block_continued(&[0.1, 0.53, 0.4, 0.02], &[ABOVE]), None);
        assert_eq!(block_continued(&[0.75, 0.51, 0.2, 0.02], &[ABOVE]), None);
        // A sentence's end just over the next block stays with the lines
        // above it.
        assert_eq!(block_continued(&[0.1, 0.17, 0.4, 0.02], &[ABOVE]), None);
    }

    #[test]
    fn of_two_blocks_above_a_line_it_continues_the_nearer() {
        let nearer = [0.1, 0.52, 0.6, 0.1];
        assert_eq!(
            block_continued(&[0.1, 0.63, 0.4, 0.02], &[ABOVE, nearer]),
            Some(1)
        );
    }

    #[test]
    fn decoding_places_a_box_around_its_anchor_by_its_expected_distances() {
        // One confident anchor at stride 8, column 3, row 2 of a 76-wide grid:
        // centre (28, 20). Each side's bins put all weight on bin 2: 16 px.
        let grid = |stride: usize| {
            INPUT_W.div_ceil(stride as u32) as usize * INPUT_H.div_ceil(stride as u32) as usize
        };
        let sizes: Vec<usize> = STRIDES.iter().map(|&s| grid(s)).collect();
        let mut scores: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n * CLASSES]).collect();
        let mut boxes: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n * 4 * BINS]).collect();
        let anchor = 2 * 76 + 3;
        scores[0][anchor * CLASSES + 1] = 0.8;
        for side in 0..4 {
            for b in 0..BINS {
                boxes[0][anchor * 4 * BINS + side * BINS + b] = if b == 2 { 50.0 } else { 0.0 };
            }
        }
        let shapes: Vec<[i64; 3]> = sizes
            .iter()
            .flat_map(|&n| {
                [
                    [1, n as i64, CLASSES as i64],
                    [1, n as i64, (4 * BINS) as i64],
                ]
            })
            .collect();
        let outputs: Vec<Output<'_>> = (0..4)
            .flat_map(|s| {
                [
                    Output {
                        shape: &shapes[2 * s],
                        data: &scores[s],
                    },
                    Output {
                        shape: &shapes[2 * s + 1],
                        data: &boxes[s],
                    },
                ]
            })
            .collect();
        let blocks = decode(&outputs);
        assert_eq!(blocks.len(), 1);
        assert_eq!((blocks[0].class, blocks[0].score), (1, 0.8));
        let expected = [12.0 / 608.0, 4.0 / 800.0, 32.0 / 608.0, 32.0 / 800.0];
        for (got, want) in blocks[0].rect.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{:?}", blocks[0].rect);
        }
    }

    #[test]
    fn decoding_handles_extreme_logits_and_mismatched_shapes() {
        let grid = |stride: usize| {
            INPUT_W.div_ceil(stride as u32) as usize * INPUT_H.div_ceil(stride as u32) as usize
        };
        let sizes: Vec<usize> = STRIDES.iter().map(|&s| grid(s)).collect();
        let mut scores: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n * CLASSES]).collect();
        let mut boxes: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n * 4 * BINS]).collect();
        let anchor = 2 * 76 + 3;
        scores[0][anchor * CLASSES + 1] = 0.9;
        // Extreme logits (> 710) would overflow unstabilized f64::exp() to Inf/NaN.
        for side in 0..4 {
            for b in 0..BINS {
                boxes[0][anchor * 4 * BINS + side * BINS + b] = if b == 3 { 1000.0 } else { 0.0 };
            }
        }
        let shapes: Vec<[i64; 3]> = sizes
            .iter()
            .flat_map(|&n| {
                [
                    [1, n as i64, CLASSES as i64],
                    [1, n as i64, (4 * BINS) as i64],
                ]
            })
            .collect();
        let outputs: Vec<Output<'_>> = (0..4)
            .flat_map(|s| {
                [
                    Output {
                        shape: &shapes[2 * s],
                        data: &scores[s],
                    },
                    Output {
                        shape: &shapes[2 * s + 1],
                        data: &boxes[s],
                    },
                ]
            })
            .collect();
        let blocks = decode(&outputs);
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].rect.iter().all(|v| v.is_finite()));

        // Mismatched/truncated data lengths must skip safely without panicking.
        let bad_shape = [1i64, 100, CLASSES as i64];
        let bad_reg_shape = [1i64, 50, (4 * BINS) as i64];
        let mut bad_outputs = outputs;
        bad_outputs[0] = Output {
            shape: &bad_shape,
            data: &scores[0][..10],
        };
        bad_outputs[1] = Output {
            shape: &bad_reg_shape,
            data: &boxes[0][..10],
        };
        assert!(decode(&bad_outputs).is_empty());
    }
}
