//! Paragraph and list-item grouping, ported from buddy's `ocr_chains.dart` and
//! `ocr_screen_controller.dart` (`_ocrToolLines` / `ocrBeginsListItem`).
//!
//! Layout regions (from the layout model or geometric XY-cuts) can still hold
//! several paragraphs, a heading over body text, interleaved columns, dividers,
//! or list items. Each region is cut at its widest empty bands, chained line by
//! line along its reading axis (deskewed for tilted pages, turned for vertical
//! text), rejoined where OCR split a single row, and split before any line that
//! starts with a list marker.

use super::ink::{self, LineInk};
use super::order::{self, GUTTER_LINES};

/// What chaining needs from each recognized line.
pub(crate) struct ChainLine<'a> {
    pub text: &'a str,
    /// Normalized `[left, top, width, height]`.
    pub rect: [f64; 4],
    /// Normalized corners `[x0, y0, x1, y1, x2, y2, x3, y3]` along the line's
    /// axis for non-level lines; `None` for level lines (which `rect` describes).
    pub quad: Option<[f64; 8]>,
    pub angle: f64,
    pub ink: Option<LineInk>,
}

/// Groups `regions` (already in reading order, each holding indices into
/// `lines`) into paragraph/item blocks of indices into `lines`, in reading
/// order. Every line of `lines` appears in exactly one block.
pub(crate) fn group_blocks(
    width: u32,
    height: u32,
    lines: &[ChainLine<'_>],
    regions: &[Vec<usize>],
    rules: &[[f64; 4]],
) -> Vec<Vec<usize>> {
    let w = if width > 0 { f64::from(width) } else { 1.0 };
    let h = if height > 0 { f64::from(height) } else { 1.0 };
    let across = w / h;

    let all_rects: Vec<[f64; 4]> = lines.iter().map(|l| l.rect).collect();
    let all_indices: Vec<usize> = (0..lines.len()).collect();
    let page_lead = order::leading(&all_rects, &all_indices).unwrap_or(0.0);

    let mut placed = vec![false; lines.len()];
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut emit = |chain: Vec<usize>, placed: &mut [bool]| {
        for &i in &chain {
            placed[i] = true;
        }
        for item in split_list_items(chain, lines) {
            if !item.is_empty() {
                blocks.push(item);
            }
        }
    };

    for region in regions {
        let members: Vec<usize> = region
            .iter()
            .copied()
            .filter(|&i| i < lines.len() && !placed[i])
            .collect();
        if members.is_empty() {
            continue;
        }

        let level: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| !vertical(lines[i].angle))
            .collect();
        if !level.is_empty() {
            let tilt = tilt_of(&level, lines);
            let mut chains: Vec<Vec<usize>> = if tilt == 0.0 {
                let lead = order::leading(&all_rects, &level).unwrap_or(page_lead);
                order::xy_cut(&all_rects, level, lead, across / GUTTER_LINES, 0)
                    .into_iter()
                    .flat_map(|block| chains_in(&all_rects, block, lead, lines, rules, across))
                    .collect()
            } else {
                let deskewed: Vec<[f64; 4]> = level
                    .iter()
                    .map(|&i| deskewed_rect(&lines[i], tilt, w, h))
                    .collect();
                let local: Vec<usize> = (0..level.len()).collect();
                let lead = order::leading(&deskewed, &local).unwrap_or(page_lead);
                order::xy_cut(&deskewed, local, lead, 1.0 / GUTTER_LINES, 0)
                    .into_iter()
                    .flat_map(|block| {
                        chains_in_mapped(&deskewed, block, lead, &level, lines, &[], 1.0)
                            .into_iter()
                            .map(|chain| chain.into_iter().map(|k| level[k]).collect())
                    })
                    .collect()
            };
            join_row_pieces(&mut chains, lines, w, h, rules, true);
            for chain in chains {
                emit(chain, &mut placed);
            }
        }

        let columns: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| vertical(lines[i].angle))
            .collect();
        if !columns.is_empty() {
            let turn = turn_of(&columns, lines);
            let turned: Vec<[f64; 4]> = columns
                .iter()
                .map(|&i| turned_rect(&lines[i].rect, turn, w, h))
                .collect();
            let local: Vec<usize> = (0..columns.len()).collect();
            // With no column beside another, each is a chain of its own.
            let lead = order::leading(&turned, &local).unwrap_or(0.0);
            let mut chains: Vec<Vec<usize>> = order::xy_cut(&turned, local, lead, 1.0, 0)
                .into_iter()
                .flat_map(|block| {
                    chains_in_mapped(&turned, block, lead, &columns, lines, &[], 1.0)
                        .into_iter()
                        .map(|chain| chain.into_iter().map(|k| columns[k]).collect())
                })
                .collect();
            // A column OCR split in two is joined along its axis; columns side
            // by side are no row.
            join_row_pieces(&mut chains, lines, w, h, rules, false);
            for chain in chains {
                emit(chain, &mut placed);
            }
        }
    }

    // Lossless even if a region somehow omitted a line.
    for (i, was_placed) in placed.iter().enumerate() {
        if !was_placed {
            blocks.push(vec![i]);
        }
    }

    blocks
}

fn right(r: &[f64; 4]) -> f64 {
    r[0] + r[2]
}

fn bottom(r: &[f64; 4]) -> f64 {
    r[1] + r[3]
}

/// The angle `indices` lie at, as a page photographed off level: their median
/// taken within 90° of level when at least two thirds agree within 2°; else, or
/// within 0.5° of level, 0.
fn tilt_of(indices: &[usize], lines: &[ChainLine<'_>]) -> f64 {
    let mut angles: Vec<f64> = indices
        .iter()
        .map(|&i| (lines[i].angle + 90.0).rem_euclid(180.0) - 90.0)
        .collect();
    angles.sort_by(f64::total_cmp);
    let median = angles[angles.len() / 2];
    if median.abs() < 0.5 {
        return 0.0;
    }
    let agree = angles
        .iter()
        .filter(|&&a| (a - median).abs() <= 2.0)
        .count();
    if agree * 3 >= indices.len() * 2 {
        median
    } else {
        0.0
    }
}

/// `line` in pixels, rotated by `-tilt` degrees so a tilted page lies level.
fn deskewed_rect(line: &ChainLine<'_>, tilt: f64, w: f64, h: f64) -> [f64; 4] {
    let r = &line.rect;
    let corners = line.quad.unwrap_or([
        r[0],
        r[1],
        right(r),
        r[1],
        right(r),
        bottom(r),
        r[0],
        bottom(r),
    ]);
    let (s, c) = (-tilt).to_radians().sin_cos();
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for k in (0..8).step_by(2) {
        let (x, y) = (corners[k] * w, corners[k + 1] * h);
        let (tx, ty) = (x * c - y * s, x * s + y * c);
        min_x = min_x.min(tx);
        max_x = max_x.max(tx);
        min_y = min_y.min(ty);
        max_y = max_y.max(ty);
    }
    [min_x, min_y, max_x - min_x, max_y - min_y]
}

/// Whether a line reads along the picture's height (within 45° of ±90°).
fn vertical(angle: f64) -> bool {
    let quarter = ((angle.rem_euclid(360.0) / 90.0).round() as i32).rem_euclid(4);
    quarter % 2 == 1
}

/// Which way vertical lines read: 1 (down, columns right to left) unless most
/// read up (3, as on a book spine).
fn turn_of(indices: &[usize], lines: &[ChainLine<'_>]) -> i32 {
    let up = indices
        .iter()
        .filter(|&&i| ((lines[i].angle.rem_euclid(360.0) / 90.0).round() as i32).rem_euclid(4) == 3)
        .count();
    if up * 2 > indices.len() { 3 } else { 1 }
}

/// `rect` in pixels, turned by `turn` quarters so vertical columns read left to
/// right and the next column lies below.
fn turned_rect(r: &[f64; 4], turn: i32, w: f64, h: f64) -> [f64; 4] {
    let (x0, x1) = (r[0] * w, right(r) * w);
    let (y0, y1) = (r[1] * h, bottom(r) * h);
    if turn == 3 {
        [-y1, x0, y1 - y0, x1 - x0]
    } else {
        [y0, -x1, y1 - y0, x1 - x0]
    }
}

/// Chains one block of indices into `rects` (where `rects[i]` belongs to
/// `lines[i]`).
fn chains_in(
    rects: &[[f64; 4]],
    block: Vec<usize>,
    lead: f64,
    lines: &[ChainLine<'_>],
    walls: &[[f64; 4]],
    across: f64,
) -> Vec<Vec<usize>> {
    let identity: Vec<usize> = (0..lines.len()).collect();
    chains_in_mapped(rects, block, lead, &identity, lines, walls, across)
}

/// Chains one block of local indices into `rects`, looking up original line
/// attributes (ink/background) through `orig[local_idx]`.
fn chains_in_mapped(
    rects: &[[f64; 4]],
    mut block: Vec<usize>,
    lead: f64,
    orig: &[usize],
    lines: &[ChainLine<'_>],
    walls: &[[f64; 4]],
    across: f64,
) -> Vec<Vec<usize>> {
    block.sort_by(|&a, &b| {
        rects[a][1]
            .total_cmp(&rects[b][1])
            .then(rects[a][0].total_cmp(&rects[b][0]))
    });
    let mut chain_of = vec![0usize; rects.len()];
    let mut followed = vec![false; rects.len()];
    let mut chains: Vec<Vec<usize>> = Vec::new();
    for k in 0..block.len() {
        let line = block[k];
        let above = order::line_above(rects, &block[..k], line);
        let target = if let Some(a) = above
            && !followed[a]
            && may_continue(
                &rects[a],
                &rects[line],
                lines[orig[a]].ink,
                lines[orig[line]].ink,
                lead,
            )
            && !walled_across(&rects[a], &rects[line], walls, across)
        {
            followed[a] = true;
            chain_of[a]
        } else {
            let idx = chains.len();
            chains.push(Vec::new());
            idx
        };
        chains[target].push(line);
        chain_of[line] = target;
    }
    chains
}

/// Whether `b` may continue `a`: under it within the spacing `lead` allows,
/// overlapping side to side, similar height, same ink and background.
fn may_continue(
    a: &[f64; 4],
    b: &[f64; 4],
    ink_a: Option<LineInk>,
    ink_b: Option<LineInk>,
    lead: f64,
) -> bool {
    let h = (a[3] + b[3]) / 2.0;
    if b[1] - bottom(a) > (1.3 * lead).max(1.2) * h {
        return false;
    }
    if b[1] < a[1] + a[3] / 2.0 {
        return false;
    }
    if right(a).min(right(b)) <= a[0].max(b[0]) {
        return false;
    }
    alike(a[3], b[3], ink_a, ink_b)
}

fn alike(ha: f64, hb: f64, ink_a: Option<LineInk>, ink_b: Option<LineInk>) -> bool {
    let max_h = ha.max(hb);
    if max_h <= 0.0 || ha.min(hb) / max_h < 0.6 {
        return false;
    }
    !ink::inks_apart(ink_a, ink_b) && !ink::backgrounds_apart(ink_a, ink_b)
}

/// Whether a level wall lies between `a` and `b` below it, clear of both by a
/// tenth of a line, across at least half of where they overlap.
fn walled_across(a: &[f64; 4], b: &[f64; 4], walls: &[[f64; 4]], across: f64) -> bool {
    let left_edge = a[0].max(b[0]);
    let right_edge = right(a).min(right(b));
    if right_edge <= left_edge {
        return false;
    }
    let clear = 0.1 * (a[3] + b[3]) / 2.0;
    for w in walls {
        if w[2] * across < w[3] {
            continue;
        }
        if w[1] < bottom(a) + clear || bottom(w) > b[1] - clear {
            continue;
        }
        let span = right_edge.min(right(w)) - left_edge.max(w[0]);
        if span >= (right_edge - left_edge) / 2.0 {
            return true;
        }
    }
    false
}

/// Whether an upright wall lies between `l` and `r` on its right, clear of both
/// by a tenth of a line, across at least half of where their rows overlap.
fn walled_between(l: &[f64; 4], r: &[f64; 4], walls: &[[f64; 4]], across: f64) -> bool {
    let top_edge = l[1].max(r[1]);
    let bottom_edge = bottom(l).min(bottom(r));
    if bottom_edge <= top_edge {
        return false;
    }
    let clear = 0.1 * l[3].min(r[3]) / across;
    for w in walls {
        if w[3] < w[2] * across {
            continue;
        }
        if w[0] < right(l) + clear || right(w) > r[0] - clear {
            continue;
        }
        let span = bottom_edge.min(bottom(w)) - top_edge.max(w[1]);
        if span >= (bottom_edge - top_edge) / 2.0 {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy)]
struct Axis {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    thick: f64,
}

fn axis_of(line: &ChainLine<'_>, w: f64, h: f64) -> Axis {
    if let Some(q) = line.quad {
        let side = |a: usize, b: usize| ((q[a] - q[b]) * w).hypot((q[a + 1] - q[b + 1]) * h);
        return Axis {
            x0: (q[0] + q[6]) / 2.0 * w,
            y0: (q[1] + q[7]) / 2.0 * h,
            x1: (q[2] + q[4]) / 2.0 * w,
            y1: (q[3] + q[5]) / 2.0 * h,
            thick: (side(0, 6) + side(2, 4)) / 2.0,
        };
    }
    let r = &line.rect;
    let mid = (r[1] + r[3] / 2.0) * h;
    Axis {
        x0: r[0] * w,
        y0: mid,
        x1: right(r) * w,
        y1: mid,
        thick: r[3] * h,
    }
}

fn continues_along(before: Axis, next: Axis) -> bool {
    let t = before.thick.min(next.thick);
    if t <= 0.0 || t < 0.6 * before.thick.max(next.thick) {
        return false;
    }
    let len = (before.x1 - before.x0).hypot(before.y1 - before.y0);
    if len <= 0.0 {
        return false;
    }
    let (ux, uy) = ((before.x1 - before.x0) / len, (before.y1 - before.y0) / len);
    let (dx, dy) = (next.x0 - before.x1, next.y0 - before.y1);
    let along = dx * ux + dy * uy;
    let off = (dx * uy - dy * ux).abs();
    along >= -0.25 * t && along <= t && off <= 0.4 * t
}

fn slant_between(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// Rejoins pieces of a single line OCR split horizontally (or along a curve),
/// ported from buddy's `_joinRowPieces` and `_joinHead`.
fn join_row_pieces(
    chains: &mut Vec<Vec<usize>>,
    lines: &[ChainLine<'_>],
    w: f64,
    h: f64,
    walls: &[[f64; 4]],
    rows: bool,
) {
    let across = w / h;
    let mut chain_of = vec![0usize; lines.len()];
    let mut members: Vec<usize> = Vec::new();
    for (ci, chain) in chains.iter().enumerate() {
        for &li in chain {
            chain_of[li] = ci;
            members.push(li);
        }
    }
    let mut ordered = members.clone();
    ordered.sort_by(|&a, &b| lines[a].rect[0].total_cmp(&lines[b].rect[0]));

    for piece in ordered {
        let own = chain_of[piece];
        let lone = chains[own].len() == 1;
        if rows && !lone && chains[own].first() == Some(&piece) {
            join_head(
                own,
                piece,
                &members,
                chains,
                &mut chain_of,
                lines,
                across,
                walls,
            );
            continue;
        }
        if !lone && chains[own].last() != Some(&piece) {
            continue;
        }
        let start = axis_of(&lines[piece], w, h);
        let mut left: Option<usize> = None;
        let mut nearest = f64::INFINITY;
        for &l in &members {
            if chain_of[l] == own {
                continue;
            }
            let end = axis_of(&lines[l], w, h);
            let rl = &lines[l].rect;
            let rp = &lines[piece].rect;
            let on_row = rows
                && lone
                && right(rl) <= rp[0]
                && bottom(rl).min(bottom(rp)) - rl[1].max(rp[1]) >= 0.6 * rl[3].max(rp[3])
                && (rp[0] - right(rl)) * across <= rl[3].min(rp[3])
                && alike(rl[3], rp[3], lines[l].ink, lines[piece].ink);
            let slant = slant_between(lines[l].angle, lines[piece].angle);
            let along_axis = slant <= 45.0
                && (lone || slant > 3.0)
                && continues_along(end, start)
                && !ink::inks_apart(lines[l].ink, lines[piece].ink);
            if !on_row && !along_axis {
                continue;
            }
            if walled_between(rl, rp, walls, across) {
                continue;
            }
            let gap = (start.x0 - end.x1).hypot(start.y0 - end.y1);
            if gap < nearest {
                nearest = gap;
                left = Some(l);
            }
        }
        let Some(left) = left else {
            continue;
        };
        chains[own].retain(|&x| x != piece);
        let target = chain_of[left];
        if let Some(pos) = chains[target].iter().position(|&x| x == left) {
            chains[target].insert(pos + 1, piece);
        } else {
            chains[target].push(piece);
        }
        chain_of[piece] = target;
    }
    chains.retain(|c| !c.is_empty());
}

#[allow(clippy::too_many_arguments)]
fn join_head(
    own: usize,
    head: usize,
    members: &[usize],
    chains: &mut [Vec<usize>],
    chain_of: &mut [usize],
    lines: &[ChainLine<'_>],
    across: f64,
    walls: &[[f64; 4]],
) {
    let next = chains[own][1];
    let rh = &lines[head].rect;
    let rn = &lines[next].rect;
    let mut left: Option<usize> = None;
    let mut nearest = f64::INFINITY;
    for &l in members {
        if chains[chain_of[l]].len() != 1 || right(&lines[l].rect) > rh[0] {
            continue;
        }
        let rl = &lines[l].rect;
        let gap = (rh[0] - right(rl)) * across;
        if bottom(rl).min(bottom(rh)) - rl[1].max(rh[1]) < 0.6 * rl[3].max(rh[3])
            || gap > rl[3].min(rh[3])
            || !alike(rl[3], rh[3], lines[l].ink, lines[head].ink)
            || right(rn).min(right(rl)) <= rn[0].max(rl[0])
            || walled_between(rl, rh, walls, across)
            || gap >= nearest
        {
            continue;
        }
        nearest = gap;
        left = Some(l);
    }
    let Some(left) = left else {
        return;
    };
    chains[chain_of[left]].clear();
    chains[own].insert(0, left);
    chain_of[left] = own;
}

/// Splits one chain before each line that begins a list item.
fn split_list_items(chain: Vec<usize>, lines: &[ChainLine<'_>]) -> Vec<Vec<usize>> {
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    for line in chain {
        if blocks.is_empty() || begins_list_item(lines[line].text) {
            blocks.push(vec![line]);
        } else {
            blocks.last_mut().expect("non-empty").push(line);
        }
    }
    blocks
}

/// Whether `text` begins with a list marker, ported from buddy's
/// `ocrBeginsListItem`:
/// - a dash, asterisk, or en-dash followed by whitespace (`- item`, `* item`)
/// - a bullet (`•`, `·`, `・`, `●`, `○`, `■`, `□`, `◆`, `◇`, `▪`, `▫`, `►`, `▸`, `‣`, `⁃`)
/// - a 1–3 digit number with stop or bracket (`1.`, `12)`, `(3)`, `（4）`, `5、`, not `1.5` or `2024.`)
/// - a circled number (`①`..`⑳`)
/// - a Chinese ordinal (`一、`..`三、`)
/// - an ASCII letter and closing parenthesis plus space (`a) `, `b） `)
pub(crate) fn begins_list_item(text: &str) -> bool {
    let s = text.trim_start();
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };

    // [-*–]\s
    if matches!(first, '-' | '*' | '\u{2013}') {
        return chars.next().is_some_and(char::is_whitespace);
    }

    // [•·・●○■□◆◇▪▫►▸‣⁃] or circled numbers [\u2460-\u2473]
    if matches!(
        first,
        '•' | '·'
            | '・'
            | '●'
            | '○'
            | '■'
            | '□'
            | '◆'
            | '◇'
            | '▪'
            | '▫'
            | '►'
            | '▸'
            | '‣'
            | '⁃'
            | '\u{2460}'..='\u{2473}'
    ) {
        return true;
    }

    // [(（]?\d{1,3}[.)）、．](?!\d)  |  [(（]\d{1,3}[)）]
    let (has_open, after_open) = if matches!(first, '(' | '（') {
        (true, chars.as_str())
    } else {
        (false, s)
    };
    let digits = after_open.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        let mut after_digits = after_open[digits..].chars();
        if let Some(delim) = after_digits.next() {
            if has_open && matches!(delim, ')' | '）') {
                return true;
            }
            if matches!(delim, '.' | ')' | '）' | '、' | '．') {
                return !after_digits.next().is_some_and(|c| c.is_ascii_digit());
            }
        }
    }

    // [一二三四五六七八九十]{1,3}、
    let mut cjk_ord = s.chars().peekable();
    let mut ord_count = 0usize;
    while cjk_ord.peek().is_some_and(|c| {
        matches!(
            c,
            '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
        )
    }) {
        cjk_ord.next();
        ord_count += 1;
        if ord_count > 3 {
            break;
        }
    }
    if (1..=3).contains(&ord_count) && cjk_ord.next() == Some('、') {
        return true;
    }

    // [A-Za-z][)）]\s
    if first.is_ascii_alphabetic()
        && matches!(chars.next(), Some(')' | '）'))
        && chars.next().is_some_and(char::is_whitespace)
    {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line<'a>(text: &'a str, x: f64, y: f64, w: f64, h: f64) -> ChainLine<'a> {
        ChainLine {
            text,
            rect: [x, y, w, h],
            quad: None,
            angle: 0.0,
            ink: None,
        }
    }

    fn grouped<'a>(lines: &[ChainLine<'a>]) -> Vec<Vec<&'a str>> {
        let region: Vec<usize> = (0..lines.len()).collect();
        group_blocks(1000, 1000, lines, &[region], &[])
            .into_iter()
            .map(|b| b.into_iter().map(|i| lines[i].text).collect())
            .collect()
    }

    #[test]
    fn splits_two_paragraphs_with_a_blank_line_inside_one_region() {
        let lines = [
            line("first 0", 0.1, 0.10, 0.6, 0.02),
            line("first 1", 0.1, 0.15, 0.6, 0.02),
            line("first 2", 0.1, 0.20, 0.6, 0.02),
            line("second 0", 0.1, 0.29, 0.6, 0.02),
            line("second 1", 0.1, 0.34, 0.6, 0.02),
        ];
        assert_eq!(
            grouped(&lines),
            vec![
                vec!["first 0", "first 1", "first 2"],
                vec!["second 0", "second 1"],
            ]
        );
    }

    #[test]
    fn splits_two_columns_and_a_spanning_heading_inside_one_region() {
        let lines = [
            line("Title across", 0.05, 0.05, 0.8, 0.04),
            line("left 0", 0.05, 0.10, 0.3, 0.02),
            line("right 0", 0.55, 0.11, 0.3, 0.02),
            line("left 1", 0.05, 0.125, 0.3, 0.02),
            line("right 1", 0.55, 0.135, 0.3, 0.02),
            line("left 2", 0.05, 0.15, 0.3, 0.02),
            line("right 2", 0.55, 0.16, 0.3, 0.02),
        ];
        assert_eq!(
            grouped(&lines),
            vec![
                vec!["Title across"],
                vec!["left 0", "left 1", "left 2"],
                vec!["right 0", "right 1", "right 2"],
            ]
        );
    }

    #[test]
    fn splits_on_distinct_ink_or_divider_rule() {
        let mut lines = [
            line("Warning", 0.1, 0.10, 0.4, 0.02),
            line("Keep out of reach", 0.1, 0.125, 0.4, 0.02),
            line("of children.", 0.1, 0.15, 0.4, 0.02),
        ];
        lines[0].ink = Some(LineInk {
            ink: [211, 47, 47],
            background: [255, 255, 255],
        });
        lines[1].ink = Some(LineInk {
            ink: [32, 32, 32],
            background: [255, 255, 255],
        });
        lines[2].ink = lines[1].ink;
        assert_eq!(
            grouped(&lines),
            vec![vec!["Warning"], vec!["Keep out of reach", "of children."]]
        );

        // A horizontal rule between line 1 and line 2 breaks the paragraph.
        let plain = [
            line("above", 0.1, 0.10, 0.5, 0.02),
            line("below", 0.1, 0.135, 0.5, 0.02),
        ];
        let wall = [0.05, 0.126, 0.6, 0.002];
        let region = vec![0, 1];
        let blocks: Vec<Vec<&str>> = group_blocks(1000, 1000, &plain, &[region], &[wall])
            .into_iter()
            .map(|b| b.into_iter().map(|i| plain[i].text).collect())
            .collect();
        assert_eq!(blocks, vec![vec!["above"], vec!["below"]]);
    }

    #[test]
    fn splits_list_items_and_keeps_wrapped_lines_with_their_item() {
        let lines = [
            line("• A long item that wraps", 0.1, 0.10, 0.6, 0.02),
            line("onto a second line", 0.1, 0.125, 0.4, 0.02),
            line("• Next item", 0.1, 0.15, 0.4, 0.02),
            line("1. Open the lid.", 0.1, 0.175, 0.4, 0.02),
            line("2. Fill the tank.", 0.1, 0.20, 0.4, 0.02),
        ];
        assert_eq!(
            grouped(&lines),
            vec![
                vec!["• A long item that wraps", "onto a second line"],
                vec!["• Next item"],
                vec!["1. Open the lid."],
                vec!["2. Fill the tank."],
            ]
        );
    }

    #[test]
    fn recognizes_list_markers_without_splitting_prose() {
        for item in [
            "- item",
            "* item",
            "– item",
            "• item",
            "・項目",
            "● item",
            "1. item",
            "12) item",
            "(3) item",
            "（4）項目",
            "5、项目",
            "⑥ item",
            "三、项目",
            "a) item",
        ] {
            assert!(begins_list_item(item), "expected list marker: {item}");
        }
        for prose in [
            "Prices rose",
            "1.5 percent",
            "-3 in June",
            "2024. A year",
            "A. Smith",
            "and - not this",
        ] {
            assert!(!begins_list_item(prose), "expected prose: {prose}");
        }
    }
}
