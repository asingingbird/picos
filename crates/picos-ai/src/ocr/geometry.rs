//! Lines that are not level (DESIGN.md §6.9): the detector returns one region
//! per line at any angle, its minimum-area rectangle gives the line's long
//! axis, and recognition reads an upright strip sampled along it. Which way
//! round a strip reads, and with which recognizer, is left to the
//! recognizer's confidence ([`read_best_way`]).

/// A line's rectangle along its long axis.
///
/// `quad` holds four corners, x then y, of the upright strip it maps to:
/// top-left, top-right, bottom-right, bottom-left. The strip runs along the
/// long axis, whose `angle` is in (-90, 90] degrees, positive clockwise in
/// image coordinates, so a vertical column (90°) starts at its top and its
/// right side is the strip's top edge. `length` is along the axis,
/// `thickness` across it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OcrRect {
    pub quad: [f64; 8],
    pub angle: f64,
    pub length: f64,
    pub thickness: f64,
}

/// The minimum-area rectangle around `points` (x, y pairs).
pub(crate) fn min_area_rect(points: &[f64]) -> OcrRect {
    let hull = convex_hull(
        points
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| (x, y))
            .collect(),
    );
    let mut best = f64::INFINITY;
    let (mut ux, mut uy) = (1.0, 0.0);
    let (mut min_u, mut max_u, mut min_v, mut max_v) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..hull.len() {
        let (ax, ay) = hull[i];
        let (bx, by) = hull[(i + 1) % hull.len()];
        let (dx, dy) = (bx - ax, by - ay);
        let norm = (dx * dx + dy * dy).sqrt();
        if norm == 0.0 && hull.len() > 1 {
            continue;
        }
        let (ex, ey) = if hull.len() == 1 {
            (1.0, 0.0)
        } else {
            (dx / norm, dy / norm)
        };
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut lo2, mut hi2) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(x, y) in &hull {
            let s = x * ex + y * ey;
            let t = -x * ey + y * ex;
            lo = lo.min(s);
            hi = hi.max(s);
            lo2 = lo2.min(t);
            hi2 = hi2.max(t);
        }
        let area = (hi - lo) * (hi2 - lo2);
        if area < best - 1e-9 {
            best = area;
            (ux, uy) = (ex, ey);
            (min_u, max_u, min_v, max_v) = (lo, hi, lo2, hi2);
        }
    }
    // Make u the long axis.
    if max_v - min_v > max_u - min_u {
        let (px, py) = (ux, uy);
        (ux, uy) = (-py, px);
        (min_u, max_u, min_v, max_v) = (min_v, max_v, -max_u, -min_u);
    }
    rect(ux, uy, min_u, max_u, min_v, max_v)
}

/// The rectangle around `points` (x, y pairs) whose long axis lies at `angle`
/// degrees: for a line too short for its own angle to be trusted, which takes
/// its page's.
pub(crate) fn rect_along(points: &[f64], angle: f64) -> OcrRect {
    // Degrees to radians as `angle * π / 180`, two roundings: the same
    // values as the reference, where `to_radians` can differ in the last bit.
    let a = angle * std::f64::consts::PI / 180.0;
    let (ux, uy) = (a.cos(), a.sin());
    let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
    for &[x, y] in points.as_chunks::<2>().0 {
        let s = x * ux + y * uy;
        let t = -x * uy + y * ux;
        min_u = min_u.min(s);
        max_u = max_u.max(s);
        min_v = min_v.min(t);
        max_v = max_v.max(t);
    }
    rect(ux, uy, min_u, max_u, min_v, max_v)
}

/// The rectangle spanning `min_u..max_u` along the axis (ux, uy) and
/// `min_v..max_v` across it, with the axis pointing right or straight down.
fn rect(
    mut ux: f64,
    mut uy: f64,
    mut min_u: f64,
    mut max_u: f64,
    mut min_v: f64,
    mut max_v: f64,
) -> OcrRect {
    if ux < -1e-12 || (ux.abs() <= 1e-12 && uy < 0.0) {
        ux = -ux;
        uy = -uy;
        (min_u, max_u, min_v, max_v) = (-max_u, -min_u, -max_v, -min_v);
    }
    // v is u turned 90° clockwise in image coordinates: (-uy, ux).
    let (vx, vy) = (-uy, ux);
    let (cu, cv) = ((min_u + max_u) / 2.0, (min_v + max_v) / 2.0);
    let (cx, cy) = (ux * cu + vx * cv, uy * cu + vy * cv);
    let (hl, ht) = ((max_u - min_u) / 2.0, (max_v - min_v) / 2.0);
    let quad = [
        cx - ux * hl - vx * ht,
        cy - uy * hl - vy * ht, // top-left
        cx + ux * hl - vx * ht,
        cy + uy * hl - vy * ht, // top-right
        cx + ux * hl + vx * ht,
        cy + uy * hl + vy * ht, // bottom-right
        cx - ux * hl + vx * ht,
        cy - uy * hl + vy * ht, // bottom-left
    ];
    let mut angle = uy.atan2(ux) * 180.0 / std::f64::consts::PI;
    if angle.abs() < 1e-9 {
        angle = 0.0;
    }
    OcrRect {
        quad: quad.map(tidy),
        angle,
        length: tidy(max_u - min_u),
        thickness: tidy(max_v - min_v),
    }
}

/// Rounds away floating-point noise, so an axis-aligned rectangle comes back
/// as exactly its own corners.
fn tidy(v: f64) -> f64 {
    let r = v.round();
    if (v - r).abs() < 1e-9 { r } else { v }
}

/// Andrew's monotone chain; collinear points are dropped.
fn convex_hull(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    if p.len() < 3 {
        return p;
    }
    fn cross(o: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    }
    let mut lower: Vec<(f64, f64)> = Vec::with_capacity(p.len());
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<(f64, f64)> = Vec::with_capacity(p.len());
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// One recognized reading of a line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub text: String,
    pub confidence: f64,
}

/// A reading at least this sure is kept without reading the line another way.
/// Measured in buddy: right way round 0.97–1.00, the wrong way at most 0.87.
const SURE_ENOUGH: f64 = 0.9;

/// Another reading must beat the first by this much to replace it.
const MARGIN: f64 = 0.1;

/// A reading's confidence, counting one with no visible characters as none:
/// PP-OCRv6 reads a Korean line as one confident space.
fn sureness(r: &Reading) -> f64 {
    if super::trim(&r.text).is_empty() {
        0.0
    } else {
        r.confidence
    }
}

/// Whether `first` is unsure enough to read the line another way round.
pub(crate) fn needs_another_reading(first: &Reading) -> bool {
    sureness(first) < SURE_ENOUGH
}

/// Which reading to keep: 0 for `first`, i for `others[i - 1]`. Another
/// reading wins only when it beats `first` by [`MARGIN`] (the most confident
/// of those that do).
pub(crate) fn pick_reading<'a>(
    first: &Reading,
    others: impl IntoIterator<Item = &'a Reading>,
) -> usize {
    let mut best = 0;
    let mut best_confidence = sureness(first) + MARGIN;
    for (i, other) in others.into_iter().enumerate() {
        if sureness(other) >= best_confidence {
            best = i + 1;
            best_confidence = sureness(other);
        }
    }
    best
}

/// What one picture's lines have shown so far about how it reads, so later
/// lines are read fewer ways and alike: without it every line OCR was unsure
/// of was read up to four ways, an icon's junk among them, and a Korean
/// picture read each line by the general recognizer first.
#[derive(Debug, Default)]
pub(crate) struct PageSense {
    /// Lines whose first reading was sure, upright.
    sure_upright: usize,
    /// Lines a reading turned 180° won.
    turned_wins: usize,
    /// Lines the Korean recognizer won, with Hangul, when it was not the
    /// first to read.
    korean_wins: usize,
}

impl PageSense {
    /// Sure upright lines with none won turned after which a page is upright.
    pub const SETTLED: usize = 8;

    /// Whether lines are still read turned 180°: until [`Self::SETTLED`]
    /// lines read surely upright and none read better turned.
    fn try_turned(&self) -> bool {
        self.turned_wins > 0 || self.sure_upright < Self::SETTLED
    }

    /// Whether lines are read by the Korean recognizer first: once it won one.
    fn korean_first(&self) -> bool {
        self.korean_wins > 0
    }
}

/// The reading [`read_best_way`] keeps, and how it was made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub reading: Reading,
    pub turned: bool,
    pub korean: bool,
}

/// The reading of one line to keep, made by `read(turned, korean)` (the crop
/// as cropped or turned 180°, by the general or the Korean recognizer).
///
/// The first read uses the Korean recognizer once `page` has seen it win a
/// line and `has_korean`; else the general one. A sure first read is the only
/// one. Otherwise the line is read turned 180° with the same recognizer while
/// `page` still tries that, and by the other recognizer too when both are
/// there, turned as well when that is unsure. [`pick_reading`] keeps another
/// reading only when it beats the first by its margin. What the line showed is
/// added to `page`.
///
/// buddy also lets the user's chosen source language (Korean) pick the
/// Korean recognizer first; that choice belongs to its Translate feature, so
/// picos starts every picture with the general one.
pub(crate) fn read_best_way<E>(
    mut read: impl FnMut(bool, bool) -> Result<Reading, E>,
    has_korean: bool,
    mut page: Option<&mut PageSense>,
) -> Result<Choice, E> {
    let first_korean = page.as_ref().is_some_and(|p| p.korean_first()) && has_korean;
    let try_turned = page.as_ref().is_none_or(|p| p.try_turned());
    let first = read(false, first_korean)?;
    let unsure = needs_another_reading(&first);
    let mut made = vec![Choice {
        reading: first,
        turned: false,
        korean: first_korean,
    }];
    if unsure {
        if try_turned {
            let reading = read(true, first_korean)?;
            made.push(Choice {
                reading,
                turned: true,
                korean: first_korean,
            });
        }
        // The other recognizer: Korean while the page reads with the general
        // one first; the general one once the page reads Korean first, whose
        // pictures carry Chinese, Japanese and Latin-only lines too.
        if has_korean {
            let other = !first_korean;
            let reading = read(false, other)?;
            let again = try_turned && needs_another_reading(&reading);
            made.push(Choice {
                reading,
                turned: false,
                korean: other,
            });
            if again {
                let reading = read(true, other)?;
                made.push(Choice {
                    reading,
                    turned: true,
                    korean: other,
                });
            }
        }
    } else if let Some(page) = page.as_deref_mut() {
        page.sure_upright += 1;
    }
    let pick = pick_reading(&made[0].reading, made[1..].iter().map(|m| &m.reading));
    let best = made.swap_remove(pick);
    if let Some(page) = page {
        if best.turned {
            page.turned_wins += 1;
        }
        // Only Hangul makes a page Korean: the Korean recognizer can also win
        // a Latin line, and read first it takes the page's 0s for o.
        if best.korean && !first_korean && has_hangul(&best.reading.text) {
            page.korean_wins += 1;
        }
    }
    Ok(best)
}

/// Whether `text` holds a Hangul syllable or letter.
fn has_hangul(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32, 0xac00..=0xd7a3 | 0x1100..=0x11ff | 0x3130..=0x318f))
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    /// The row-extreme pixel corners of a filled rotated rectangle.
    fn rectangle_pixels(cx: f64, cy: f64, length: f64, thickness: f64, degrees: f64) -> Vec<f64> {
        let a = degrees.to_radians();
        let (ux, uy) = (a.cos(), a.sin());
        let mut rows: Vec<(i64, i64, i64)> = Vec::new();
        let mut s = -length / 2.0;
        while s <= length / 2.0 {
            let mut t = -thickness / 2.0;
            while t <= thickness / 2.0 {
                let x = (cx + ux * s - uy * t).floor() as i64;
                let y = (cy + uy * s + ux * t).floor() as i64;
                match rows.iter_mut().find(|r| r.0 == y) {
                    Some(r) => {
                        r.1 = r.1.min(x);
                        r.2 = r.2.max(x);
                    }
                    None => rows.push((y, x, x)),
                }
                t += 0.25;
            }
            s += 0.25;
        }
        rows.iter()
            .flat_map(|&(y, lo, hi)| {
                let (y, lo, hi) = (y as f64, lo as f64, hi as f64);
                [lo, y, hi + 1.0, y, lo, y + 1.0, hi + 1.0, y + 1.0]
            })
            .collect()
    }

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not within {tolerance} of {expected}"
        );
    }

    #[test]
    fn an_axis_aligned_rectangle_is_itself_at_0() {
        let r = min_area_rect(&[10.0, 20.0, 50.0, 20.0, 50.0, 30.0, 10.0, 30.0]);
        assert_eq!(r.angle, 0.0);
        assert_eq!(r.length, 40.0);
        assert_eq!(r.thickness, 10.0);
        // Top-left, top-right, bottom-right, bottom-left of the upright strip.
        assert_eq!(r.quad, [10.0, 20.0, 50.0, 20.0, 50.0, 30.0, 10.0, 30.0]);
    }

    #[test]
    fn a_tilted_rectangle_reads_its_angle_and_sides() {
        for degrees in [6.0, -6.0, 15.0, 45.0, -30.0] {
            let r = min_area_rect(&rectangle_pixels(200.0, 150.0, 160.0, 16.0, degrees));
            close(r.angle, degrees, 0.8);
            close(r.length, 161.0, 2.0);
            close(r.thickness, 17.0, 2.0);
        }
    }

    #[test]
    fn a_vertical_column_points_down_at_90_its_top_first() {
        let r = min_area_rect(&rectangle_pixels(100.0, 200.0, 160.0, 20.0, 90.0));
        close(r.angle, 90.0, 0.5);
        // The strip starts at the column's top: the first corner is above the
        // centre, and the strip's top edge is the column's right side.
        assert!(r.quad[1] < 200.0 - 70.0);
        assert!(r.quad[0] > 100.0);
    }

    #[test]
    fn taller_than_wide_measures_along_the_long_side() {
        let r = min_area_rect(&[0.0, 0.0, 10.0, 0.0, 10.0, 30.0, 0.0, 30.0]);
        assert_eq!((r.length, r.thickness, r.angle), (30.0, 10.0, 90.0));
    }

    fn reading(text: &str, confidence: f64) -> Reading {
        Reading {
            text: text.to_owned(),
            confidence,
        }
    }

    #[test]
    fn a_sure_first_reading_is_kept_without_asking_for_more() {
        assert!(!needs_another_reading(&reading("Exit", 0.97)));
        assert!(needs_another_reading(&reading("tixE", 0.89)));
    }

    #[test]
    fn another_reading_wins_only_by_a_clear_margin() {
        let first = reading("pɐq", 0.70);
        assert_eq!(pick_reading(&first, &[reading("bad", 0.79)]), 0);
        assert_eq!(pick_reading(&first, &[reading("bad", 0.81)]), 1);
        assert_eq!(
            pick_reading(&first, &[reading("x", 0.85), reading("bad", 0.99)]),
            2
        );
    }

    /// A reader answering from `answers`, keyed "general" / "general turned"
    /// / "korean" / "korean turned", recording each read it is asked for.
    fn reader<'a>(
        answers: &'a [(&'a str, f64)],
        asked: &'a mut Vec<String>,
    ) -> impl FnMut(bool, bool) -> Result<Reading, Infallible> + 'a {
        move |turned, korean| {
            let key = format!(
                "{}{}",
                if korean { "korean" } else { "general" },
                if turned { " turned" } else { "" }
            );
            let confidence = answers
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(0.0, |(_, c)| *c);
            asked.push(key.clone());
            Ok(Reading {
                text: key,
                confidence,
            })
        }
    }

    fn best(answers: &[(&str, f64)], has_korean: bool) -> (Choice, Vec<String>) {
        let mut asked = Vec::new();
        let Ok(choice) = read_best_way(reader(answers, &mut asked), has_korean, None);
        (choice, asked)
    }

    /// A page that has already seen the Korean recognizer win a line.
    fn korean_page() -> PageSense {
        PageSense {
            korean_wins: 1,
            ..PageSense::default()
        }
    }

    #[test]
    fn once_eight_lines_read_surely_upright_unsure_lines_are_not_read_turned() {
        let mut page = PageSense::default();
        for _ in 0..PageSense::SETTLED {
            let mut asked = Vec::new();
            let _ = read_best_way(
                reader(&[("general", 0.99)], &mut asked),
                true,
                Some(&mut page),
            );
        }
        let mut asked = Vec::new();
        let _ = read_best_way(
            reader(&[("general", 0.5), ("korean", 0.5)], &mut asked),
            true,
            Some(&mut page),
        );
        assert_eq!(asked, ["general", "korean"]);
    }

    #[test]
    fn a_line_won_turned_keeps_lines_read_turned() {
        let mut page = PageSense::default();
        let mut asked = Vec::new();
        let answers = [("general", 0.5), ("general turned", 0.99)];
        let _ = read_best_way(reader(&answers, &mut asked), false, Some(&mut page));
        for _ in 0..PageSense::SETTLED {
            let mut asked = Vec::new();
            let _ = read_best_way(
                reader(&[("general", 0.99)], &mut asked),
                false,
                Some(&mut page),
            );
        }
        let mut asked = Vec::new();
        let _ = read_best_way(
            reader(&[("general", 0.5)], &mut asked),
            false,
            Some(&mut page),
        );
        assert_eq!(asked, ["general", "general turned"]);
    }

    #[test]
    fn once_korean_wins_a_line_in_hangul_later_lines_read_korean_first() {
        for (won, switched) in [("김치찌개", true), ("Menu", false)] {
            let mut page = PageSense::default();
            let _ = read_best_way(
                |_turned, korean| {
                    Ok::<_, Infallible>(if korean {
                        reading(won, 0.97)
                    } else {
                        reading("???", 0.5)
                    })
                },
                true,
                Some(&mut page),
            );
            let mut asked = Vec::new();
            let answers = [("general", 0.5), ("korean", 0.97)];
            let _ = read_best_way(reader(&answers, &mut asked), true, Some(&mut page));
            assert_eq!(
                asked[0],
                if switched { "korean" } else { "general" },
                "{won}"
            );
        }
    }

    #[test]
    fn a_sure_first_reading_is_the_only_read() {
        let (choice, asked) = best(&[("general", 0.98)], true);
        assert_eq!(choice.reading.text, "general");
        assert_eq!(asked, ["general"]);
    }

    #[test]
    fn an_unsure_line_reads_turned_and_that_wins_by_a_clear_margin() {
        let (choice, asked) = best(&[("general", 0.6), ("general turned", 0.99)], false);
        assert_eq!(
            (choice.reading.text.as_str(), choice.turned, choice.korean),
            ("general turned", true, false)
        );
        assert_eq!(asked, ["general", "general turned"]);
    }

    #[test]
    fn an_unsure_line_is_read_by_the_korean_recognizer_too() {
        let answers = [("general", 0.5), ("general turned", 0.4), ("korean", 0.96)];
        let (choice, asked) = best(&answers, true);
        assert_eq!(
            (choice.reading.text.as_str(), choice.turned, choice.korean),
            ("korean", false, true)
        );
        assert_eq!(asked, ["general", "general turned", "korean"]);
    }

    #[test]
    fn an_unsure_korean_reading_is_tried_turned_as_well() {
        let answers = [
            ("general", 0.5),
            ("general turned", 0.45),
            ("korean", 0.5),
            ("korean turned", 0.97),
        ];
        let (choice, asked) = best(&answers, true);
        assert_eq!(choice.reading.text, "korean turned");
        assert_eq!(asked.len(), 4);
    }

    #[test]
    fn a_blank_first_reading_is_no_reading_however_sure() {
        // PP-OCRv6 reads a Korean line as one confident space.
        let mut asked = Vec::new();
        let Ok(choice) = read_best_way(
            |turned, korean| {
                let key = format!(
                    "{}{}",
                    if korean { "korean" } else { "general" },
                    if turned { " turned" } else { "" }
                );
                asked.push(key.clone());
                Ok::<_, Infallible>(match key.as_str() {
                    "general" => reading(" ", 0.99),
                    "korean" => reading("설정", 0.6),
                    _ => reading("", 0.0),
                })
            },
            true,
            None,
        );
        assert_eq!(choice.reading.text, "설정");
        assert!(asked.iter().any(|k| k == "korean"));
        assert!(needs_another_reading(&reading("  ", 1.0)));
    }

    #[test]
    fn without_the_korean_files_it_never_asks_for_them() {
        let (_, asked) = best(&[("general", 0.5)], false);
        assert!(asked.iter().all(|k| !k.starts_with("korean")));
    }

    #[test]
    fn on_a_korean_page_an_unsure_korean_line_is_read_by_the_general_one_too() {
        let answers = [("korean", 0.2), ("korean turned", 0.1), ("general", 0.97)];
        let mut page = korean_page();
        let mut asked = Vec::new();
        let Ok(choice) = read_best_way(reader(&answers, &mut asked), true, Some(&mut page));
        assert_eq!(
            (choice.reading.text.as_str(), choice.turned, choice.korean),
            ("general", false, false)
        );
        assert_eq!(asked, ["korean", "korean turned", "general"]);
    }

    #[test]
    fn a_korean_page_reads_with_the_korean_recognizer_first() {
        let mut page = korean_page();
        let mut asked = Vec::new();
        let Ok(choice) = read_best_way(
            reader(&[("korean", 0.95)], &mut asked),
            true,
            Some(&mut page),
        );
        assert_eq!(choice.reading.text, "korean");
        assert_eq!(asked, ["korean"]);
    }

    #[test]
    fn another_recognizer_must_beat_the_first_by_the_margin() {
        let answers = [
            ("general", 0.5),
            ("general turned", 0.3),
            ("korean", 0.55),
            ("korean turned", 0.2),
        ];
        assert_eq!(best(&answers, true).0.reading.text, "general");
    }
}
