//! Frames, table rules and box borders outside the text, ported from buddy's
//! `ocr_rules.dart`: thin straight lines found directly in the picture's
//! pixels so a divider or box edge ends a paragraph flow.

use image::RgbImage;

/// How far a rule's pixels stand from both sides of it, in levels of luma.
const CONTRAST: i32 = 25;

/// Larger pictures are averaged down to this many pixels on the longer side.
const DEFAULT_WORK_SIZE: u32 = 1600;

/// The picture's walls, as normalized `[left, top, width, height]`: thin
/// straight lines, level or upright, at least 6 % of the picture's width (or
/// height) and 40 working pixels long.
pub(crate) fn detect_rules(picture: &RgbImage) -> Vec<[f64; 4]> {
    detect_rules_at(picture, DEFAULT_WORK_SIZE)
}

fn detect_rules_at(picture: &RgbImage, work_size: u32) -> Vec<[f64; 4]> {
    let (luma, w, h) = working_luma(picture, work_size);
    if w < 8 || h < 8 {
        return Vec::new();
    }
    let mut turned = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            turned[x * h + y] = luma[row + x];
        }
    }
    let wf = w as f64;
    let hf = h as f64;
    let mut out = Vec::new();
    for (left, top, right, bottom) in level_lines(&luma, w, h) {
        out.push([
            left as f64 / wf,
            top as f64 / hf,
            (right - left) as f64 / wf,
            (bottom - top) as f64 / hf,
        ]);
    }
    for (top, left, bottom, right) in level_lines(&turned, h, w) {
        out.push([
            left as f64 / wf,
            top as f64 / hf,
            (right - left) as f64 / wf,
            (bottom - top) as f64 / hf,
        ]);
    }
    out
}

/// `rules` without those that are text: a wall lying mostly (30 % or more)
/// inside the boxes of recognized `lines`, as a row of dense strokes can read
/// as a line.
pub(crate) fn rules_outside_text(rules: Vec<[f64; 4]>, lines: &[[f64; 4]]) -> Vec<[f64; 4]> {
    rules
        .into_iter()
        .filter(|r| inside_share(r, lines) < 0.3)
        .collect()
}

fn inside_share(r: &[f64; 4], lines: &[[f64; 4]]) -> f64 {
    let area = r[2] * r[3];
    if area <= 0.0 {
        return 1.0;
    }
    let mut inside = 0.0;
    for l in lines {
        let w = (r[0] + r[2]).min(l[0] + l[2]) - r[0].max(l[0]);
        let h = (r[1] + r[3]).min(l[1] + l[3]) - r[1].max(l[1]);
        if w > 0.0 && h > 0.0 {
            inside += w * h;
        }
    }
    inside / area
}

fn working_luma(picture: &RgbImage, work_size: u32) -> (Vec<u8>, usize, usize) {
    let (pw, ph) = (picture.width() as usize, picture.height() as usize);
    if pw == 0 || ph == 0 {
        return (Vec::new(), 0, 0);
    }
    let scale = (f64::from(work_size) / (pw.max(ph) as f64)).min(1.0);
    let w = ((pw as f64 * scale).round() as usize).max(1);
    let h = ((ph as f64 * scale).round() as usize).max(1);
    let mut sums = vec![0.0f64; w * h];
    let mut counts = vec![0u32; w * h];
    let cell_x: Vec<usize> = (0..pw)
        .map(|x| ((x as f64 * scale).floor() as usize).min(w - 1))
        .collect();
    let raw = picture.as_raw();
    for y in 0..ph {
        let row = ((y as f64 * scale).floor() as usize).min(h - 1) * w;
        let src_row = y * pw * 3;
        for (x, &cx) in cell_x.iter().enumerate() {
            let i = src_row + x * 3;
            let cell = row + cx;
            sums[cell] += 0.299 * f64::from(raw[i])
                + 0.587 * f64::from(raw[i + 1])
                + 0.114 * f64::from(raw[i + 2]);
            counts[cell] += 1;
        }
    }
    let luma = sums
        .into_iter()
        .zip(counts)
        .map(|(s, c)| {
            if c == 0 {
                0
            } else {
                (s / f64::from(c)).round().clamp(0.0, 255.0) as u8
            }
        })
        .collect();
    (luma, w, h)
}

/// Level lines in `luma` (`w` × `h`) as `(left, top, right, bottom)` in
/// working pixels.
fn level_lines(luma: &[u8], w: usize, h: usize) -> Vec<(usize, usize, usize, usize)> {
    let min_length = ((w as f64 * 0.06).ceil() as usize).max(40);
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for y in 2..h.saturating_sub(2) {
        let far = y >= 3 && y + 3 < h;
        let mut start: Option<usize> = None;
        let mut last = 0usize;
        for x in 0..=w {
            let mut on = false;
            if x < w {
                let i = y * w + x;
                let v = i32::from(luma[i]);
                let max_d = if far { 3 } else { 2 };
                for d in 2..=max_d {
                    let dp = v - i32::from(luma[i - d * w]);
                    let dq = v - i32::from(luma[i + d * w]);
                    if (dp >= CONTRAST && dq >= CONTRAST) || (dp <= -CONTRAST && dq <= -CONTRAST) {
                        on = true;
                        break;
                    }
                }
            }
            if on {
                if let Some(s) = start {
                    if x - last > 3 {
                        if last - s + 1 >= min_length {
                            runs.push((y, s, last));
                        }
                        start = Some(x);
                    }
                } else {
                    start = Some(x);
                }
                last = x;
            }
        }
        if let Some(s) = start
            && last - s + 1 >= min_length
        {
            runs.push((y, s, last));
        }
    }

    // Runs on neighbouring rows that overlap along the line are one line.
    let mut merged: Vec<(usize, usize, usize, usize)> = Vec::new(); // (y0, y1, x0, x1)
    for (y, x0, x1) in runs {
        let mut joined = false;
        for entry in merged.iter_mut().rev() {
            let (m0, m1, b0, b1) = *entry;
            if y - m1 > 2 {
                continue;
            }
            if x1.min(b1) <= x0.max(b0) {
                continue;
            }
            *entry = (m0, y, x0.min(b0), x1.max(b1));
            joined = true;
            break;
        }
        if !joined {
            merged.push((y, y, x0, x1));
        }
    }
    merged
        .into_iter()
        .map(|(y0, y1, x0, x1)| (x0, y0, x1 + 1, y1 + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    #[test]
    fn finds_horizontal_and_vertical_dividers_and_drops_those_inside_text() {
        let mut img = RgbImage::from_pixel(200, 100, Rgb([255, 255, 255]));
        // Horizontal rule across y = 50, x = 20..180.
        for x in 20..180 {
            img.put_pixel(x, 50, Rgb([180, 180, 180]));
        }
        // Vertical rule down x = 100, y = 10..90.
        for y in 10..90 {
            img.put_pixel(100, y, Rgb([180, 180, 180]));
        }
        let rules = detect_rules(&img);
        assert_eq!(rules.len(), 2, "{rules:?}");
        assert!(rules.iter().any(|r| r[2] > 0.7 && r[3] < 0.05));
        assert!(rules.iter().any(|r| r[3] > 0.7 && r[2] < 0.05));

        // A text line covering the horizontal rule drops it while keeping the vertical one.
        let kept = rules_outside_text(rules, &[[0.05, 0.45, 0.9, 0.1]]);
        assert_eq!(kept.len(), 1);
        assert!(kept[0][3] > 0.7);
    }
}
