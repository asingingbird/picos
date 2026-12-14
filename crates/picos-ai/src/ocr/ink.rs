//! Text and background colour read from a line's recognition crop, ported from
//! buddy's `ocr_ink.dart`: lines in clearly different ink or on clearly
//! different backgrounds (a red heading over body text, a chat bubble on a
//! page) are not chained into one paragraph.

use image::RgbImage;

use super::raster::Rect;

/// Text and background RGB colours sampled from a line's crop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineInk {
    pub ink: [u8; 3],
    pub background: [u8; 3],
}

/// Text colours at least this far apart (RGB distance) are different inks:
/// black and red, or black and grey (33 and 117 levels, 145 apart); black in
/// light and in shade (25 and 60 levels, 61 apart) is one.
const INK_APART_SQ: i32 = 100 * 100;

/// Backgrounds at least this far apart (RGB distance) are different surfaces:
/// a chat's blue bubble and the page, a card and the page. Farther than inks
/// must be: a photographed page in light and in shade is one.
const BACKGROUND_APART_SQ: i32 = 150 * 150;

/// Minimum RGB distance from the crop's border median for a pixel to count as
/// ink.
const INK_DISTANCE: usize = 60;

/// Samples the text and background colours of `rect` inside `image`, or `None`
/// when the crop is too small or holds too little ink (< 1 %).
///
/// The crop's 2 px border (padding around the text) is the background; pixels
/// at least [`INK_DISTANCE`] levels from it are ink; the text colour is the
/// per-channel median of the ink's farthest quarter (its cores), so small
/// antialiased black text does not read as mid-grey.
pub(crate) fn line_ink(image: &RgbImage, rect: Rect) -> Option<LineInk> {
    let (w, h) = (rect.w as usize, rect.h as usize);
    if w < 4 || h < 4 {
        return None;
    }
    let raw = image.as_raw();
    let stride = image.width() as usize * 3;
    let x0 = rect.x as usize;
    let y0 = rect.y as usize;

    let mut border = [[0u32; 256]; 3];
    let mut border_count = 0u32;
    for y in 0..h {
        let inner_y = y >= 2 && y < h - 2;
        let row = (y0 + y) * stride + x0 * 3;
        for x in 0..w {
            if inner_y && x >= 2 && x < w - 2 {
                continue;
            }
            let i = row + x * 3;
            border[0][usize::from(raw[i])] += 1;
            border[1][usize::from(raw[i + 1])] += 1;
            border[2][usize::from(raw[i + 2])] += 1;
            border_count += 1;
        }
    }
    let pr = median(&border[0], border_count);
    let pg = median(&border[1], border_count);
    let pb = median(&border[2], border_count);

    let mut distances = vec![0u16; w * h];
    let mut by_distance = [0u32; 443];
    let mut ink_count = 0usize;
    for y in 0..h {
        let row = (y0 + y) * stride + x0 * 3;
        let d_row = y * w;
        for x in 0..w {
            let i = row + x * 3;
            let dr = i32::from(raw[i]) - i32::from(pr);
            let dg = i32::from(raw[i + 1]) - i32::from(pg);
            let db = i32::from(raw[i + 2]) - i32::from(pb);
            let d = f64::from(dr * dr + dg * dg + db * db).sqrt().floor() as usize;
            distances[d_row + x] = d as u16;
            if d < INK_DISTANCE {
                continue;
            }
            by_distance[d.min(442)] += 1;
            ink_count += 1;
        }
    }
    if ink_count * 100 < w * h {
        return None;
    }

    // The distance the farthest quarter of the ink starts at.
    let mut core = 442usize;
    let mut seen = 0usize;
    while core > INK_DISTANCE {
        seen += by_distance[core] as usize;
        if seen * 4 >= ink_count {
            break;
        }
        core -= 1;
    }
    let core = core as u16;

    let mut ink = [[0u32; 256]; 3];
    let mut core_count = 0u32;
    for y in 0..h {
        let row = (y0 + y) * stride + x0 * 3;
        let d_row = y * w;
        for x in 0..w {
            if distances[d_row + x] < core {
                continue;
            }
            let i = row + x * 3;
            ink[0][usize::from(raw[i])] += 1;
            ink[1][usize::from(raw[i + 1])] += 1;
            ink[2][usize::from(raw[i + 2])] += 1;
            core_count += 1;
        }
    }
    Some(LineInk {
        ink: [
            median(&ink[0], core_count),
            median(&ink[1], core_count),
            median(&ink[2], core_count),
        ],
        background: [pr, pg, pb],
    })
}

fn median(histogram: &[u32; 256], count: u32) -> u8 {
    let mut seen = 0u32;
    for (v, &n) in histogram.iter().enumerate() {
        seen += n;
        if seen * 2 > count {
            return v as u8;
        }
    }
    255
}

fn apart(a: Option<[u8; 3]>, b: Option<[u8; 3]>, threshold_sq: i32) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    let dr = i32::from(a[0]) - i32::from(b[0]);
    let dg = i32::from(a[1]) - i32::from(b[1]);
    let db = i32::from(a[2]) - i32::from(b[2]);
    dr * dr + dg * dg + db * db >= threshold_sq
}

/// Whether `a` and `b` are clearly different text colours; never when either
/// is unknown.
pub(crate) fn inks_apart(a: Option<LineInk>, b: Option<LineInk>) -> bool {
    apart(a.map(|i| i.ink), b.map(|i| i.ink), INK_APART_SQ)
}

/// Whether `a` and `b` sit on clearly different backgrounds; never when either
/// is unknown.
pub(crate) fn backgrounds_apart(a: Option<LineInk>, b: Option<LineInk>) -> bool {
    apart(
        a.map(|i| i.background),
        b.map(|i| i.background),
        BACKGROUND_APART_SQ,
    )
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    #[test]
    fn reads_ink_and_background_colours_from_crop() {
        let mut img = RgbImage::from_pixel(40, 20, Rgb([250, 250, 250]));
        for y in 6..14 {
            for x in 8..32 {
                img.put_pixel(x, y, Rgb([200, 30, 30]));
            }
        }
        let sampled = line_ink(&img, Rect::of(&img)).expect("enough ink");
        assert_eq!(sampled.background, [250, 250, 250]);
        assert_eq!(sampled.ink, [200, 30, 30]);
    }

    #[test]
    fn tells_apart_distinct_inks_and_backgrounds_but_tolerates_shading() {
        let black = Some(LineInk {
            ink: [25, 25, 25],
            background: [250, 250, 250],
        });
        let shaded = Some(LineInk {
            ink: [60, 60, 60],
            background: [200, 200, 200],
        });
        let red = Some(LineInk {
            ink: [211, 47, 47],
            background: [250, 250, 250],
        });
        let bubble = Some(LineInk {
            ink: [255, 255, 255],
            background: [30, 120, 240],
        });
        assert!(!inks_apart(black, shaded));
        assert!(!backgrounds_apart(black, shaded));
        assert!(inks_apart(black, red));
        assert!(backgrounds_apart(black, bubble));
        assert!(!inks_apart(black, None));
    }
}
