//! Stitching (DESIGN.md §6.7): two or more images joined into one, side by
//! side, one above another, or in a grid.
//!
//! [`plan`] lays the images out from their sizes alone, so the UI can show
//! the layout and the output size without decoding anything; [`stitch`]
//! makes the pixels from the same plan, so both always agree.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use image::{DynamicImage, ImageBuffer, Rgb, Rgba};
use moxcms::ColorProfile;
use serde::{Deserialize, Serialize};

use crate::color::ToSrgb;
use crate::edit::{self, Filter, MAX_PIXELS, MAX_SIDE, Op};
use crate::render::Decoded;
use crate::{Error, Result};

/// Most pixels between neighboring images: far past any sensible gap, and
/// small enough that gaps alone never overflow a size.
pub const MAX_SPACING: u32 = 4096;

/// Most pixels around the images, for the same reasons as [`MAX_SPACING`].
pub const MAX_PADDING: u32 = 4096;

/// How the images are arranged, in the order given. Serializes with a
/// `kind` tag, e.g. `{"kind":"grid","columns":3}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Layout {
    /// Left to right, in one row.
    Horizontal,
    /// Top to bottom, in one column.
    Vertical,
    /// Row by row, `columns` images to a row, so the last row may be
    /// short. More columns than images make one row.
    Grid { columns: u32 },
}

/// Where an image smaller than its row, column, or cell sits in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    /// At the top or the left.
    Start,
    /// In the middle, a pixel nearer the start when the room left is odd.
    Center,
    /// At the bottom or the right.
    End,
}

/// What fills the space no image covers. Travels as the string the user
/// picked: `#rrggbb`, or `transparent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Background {
    /// An opaque color, as red, green, and blue.
    Color([u8; 3]),
    Transparent,
}

impl FromStr for Background {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text.as_bytes() {
            b"transparent" => Ok(Self::Transparent),
            [b'#', digits @ ..]
                if digits.len() == 6 && digits.iter().all(u8::is_ascii_hexdigit) =>
            {
                let [_, red, green, blue] = u32::from_str_radix(&text[1..], 16)
                    .map_err(|_| Error::InvalidEdit("a background is not #rrggbb"))?
                    .to_be_bytes();
                Ok(Self::Color([red, green, blue]))
            }
            _ => Err(Error::InvalidEdit(
                "a background is neither #rrggbb nor transparent",
            )),
        }
    }
}

impl TryFrom<String> for Background {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl fmt::Display for Background {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Color([red, green, blue]) => write!(formatter, "#{red:02x}{green:02x}{blue:02x}"),
            Self::Transparent => formatter.write_str("transparent"),
        }
    }
}

impl From<Background> for String {
    fn from(background: Background) -> Self {
        background.to_string()
    }
}

/// How [`plan`] and [`stitch`] join images (DESIGN.md §6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StitchOptions {
    pub layout: Layout,
    /// Pixels between neighboring images, up to [`MAX_SPACING`].
    pub spacing: u32,
    /// Pixels around all the images, up to [`MAX_PADDING`].
    pub padding: u32,
    pub background: Background,
    pub align: Align,
    /// Scales every image, keeping its proportions, to the smallest height
    /// (horizontal) or width (vertical and grid) among them, so they line
    /// up and none is enlarged. Serialized as `match`.
    pub r#match: bool,
    /// How `match` resamples (DESIGN.md §6.3).
    pub filter: Filter,
}

/// Where one image goes in the output, and the size it is drawn at there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The output's size and each image's [`Placement`], in input order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub placements: Vec<Placement>,
}

/// Lays out images of `sizes` (width, height) as `options` say, without
/// their pixels. Fails for fewer than two images, an empty one, a grid of
/// no columns, spacing or padding past their limits, or an output past
/// the limits of §6.2 ([`MAX_SIDE`], [`MAX_PIXELS`]).
///
/// Every layout is a grid: a horizontal one has a column per image and a
/// vertical one a single column. Each column is as wide as its widest
/// image and each row as tall as its tallest, and `align` places smaller
/// images inside their cell on both axes.
pub fn plan(sizes: &[(u32, u32)], options: &StitchOptions) -> Result<Plan> {
    if sizes.len() < 2 {
        return Err(Error::InvalidEdit("stitching needs two or more images"));
    }
    if sizes
        .iter()
        .any(|&(width, height)| width == 0 || height == 0)
    {
        return Err(Error::InvalidEdit("an image to stitch has no pixels"));
    }
    if options.spacing > MAX_SPACING || options.padding > MAX_PADDING {
        return Err(Error::InvalidEdit("the spacing or padding is too large"));
    }
    let columns = match options.layout {
        Layout::Horizontal => sizes.len(),
        Layout::Vertical => 1,
        Layout::Grid { columns: 0 } => {
            return Err(Error::InvalidEdit("a grid needs at least one column"));
        }
        Layout::Grid { columns } => sizes.len().min(columns as usize),
    };
    let sizes = if options.r#match {
        Cow::Owned(matched(sizes, matches!(options.layout, Layout::Horizontal)))
    } else {
        Cow::Borrowed(sizes)
    };

    let mut widths = vec![0; columns];
    let mut heights = vec![0; sizes.len().div_ceil(columns)];
    for (index, &(width, height)) in sizes.iter().enumerate() {
        let (row, column) = (index / columns, index % columns);
        widths[column] = widths[column].max(width);
        heights[row] = heights[row].max(height);
    }
    let width = extent(&widths, options);
    let height = extent(&heights, options);
    if width > u64::from(MAX_SIDE) || height > u64::from(MAX_SIDE) || width * height > MAX_PIXELS {
        return Err(Error::InvalidEdit("the stitched image would be too large"));
    }

    // Both sides fit in `MAX_SIDE`, so every sum below fits in a `u32`.
    let lefts = starts(&widths, options);
    let tops = starts(&heights, options);
    let offset = |room: u32, length: u32| match options.align {
        Align::Start => 0,
        Align::Center => (room - length) / 2,
        Align::End => room - length,
    };
    let placements = sizes
        .iter()
        .enumerate()
        .map(|(index, &(width, height))| {
            let (row, column) = (index / columns, index % columns);
            Placement {
                x: lefts[column] + offset(widths[column], width),
                y: tops[row] + offset(heights[row], height),
                width,
                height,
            }
        })
        .collect();
    Ok(Plan {
        width: width as u32,
        height: height as u32,
        placements,
    })
}

/// `sizes` scaled, keeping their proportions, to the smallest height among
/// them (`by_height`) or the smallest width, rounded to the nearest pixel
/// and never below one.
fn matched(sizes: &[(u32, u32)], by_height: bool) -> Vec<(u32, u32)> {
    // `side · to / from`, rounded half up. `to` is at most `from`, so the
    // result is at most `side`, and the product stays below 2⁶⁴ − 2³¹.
    let scale = |side: u32, from: u32, to: u32| {
        let scaled = (u64::from(side) * u64::from(to) + u64::from(from / 2)) / u64::from(from);
        (scaled as u32).max(1)
    };
    if by_height {
        let target = sizes.iter().map(|&(_, height)| height).min().unwrap_or(1);
        sizes
            .iter()
            .map(|&(width, height)| (scale(width, height, target), target))
            .collect()
    } else {
        let target = sizes.iter().map(|&(width, _)| width).min().unwrap_or(1);
        sizes
            .iter()
            .map(|&(width, height)| (target, scale(height, width, target)))
            .collect()
    }
}

/// The length of a side holding `lengths` with the spacing between them
/// and the padding at both ends. Saturates rather than overflowing, as
/// anything that large is refused anyway.
fn extent(lengths: &[u32], options: &StitchOptions) -> u64 {
    let gaps = u64::from(options.spacing).saturating_mul(lengths.len() as u64 - 1);
    lengths
        .iter()
        .fold(2 * u64::from(options.padding), |total, &length| {
            total.saturating_add(u64::from(length))
        })
        .saturating_add(gaps)
}

/// Where each of `lengths` starts along a side laid out as [`extent`]
/// measures it.
fn starts(lengths: &[u32], options: &StitchOptions) -> Vec<u32> {
    let mut at = options.padding;
    lengths
        .iter()
        .map(|&length| {
            let start = at;
            at += length + options.spacing;
            start
        })
        .collect()
}

/// Joins `images`, in order, where [`plan`] puts them, scaling with
/// `options.filter` only those it draws at another size.
///
/// The output is 8-bit RGB, or RGBA when the background is transparent or
/// an image has alpha. An image keeps its own transparency: the background
/// only fills what no image covers. When every image carries the same ICC
/// profile, or none does, the output carries it and the colors as they
/// are. Otherwise each image is converted to sRGB from its profile (none
/// is sRGB), as the viewer shows it, and the output carries an sRGB
/// profile.
pub fn stitch(images: Vec<Decoded>, options: &StitchOptions) -> Result<Decoded> {
    let sizes: Vec<_> = images
        .iter()
        .map(|decoded| (decoded.image.width(), decoded.image.height()))
        .collect();
    let mut iter = images.into_iter();
    stitch_stream(&sizes, options, |_| {
        Ok(iter.next().expect("sizes matches images length"))
    })
}

/// Joins images decoded one at a time by `decode` from their planned
/// `sizes`, so memory holds only the output canvas and one decoded image
/// at a time rather than all inputs at once.
pub fn stitch_stream(
    sizes: &[(u32, u32)],
    options: &StitchOptions,
    mut decode: impl FnMut(usize) -> Result<Decoded>,
) -> Result<Decoded> {
    let plan = plan(sizes, options)?;
    let mut canvas: Option<Canvas> = None;
    let mut same_profile = true;
    let mut first_profile: Option<Vec<u8>> = None;

    for (index, &place) in plan.placements.iter().enumerate() {
        let decoded = decode(index)?;
        let has_alpha =
            options.background == Background::Transparent || decoded.image.color().has_alpha();
        let canvas = match &mut canvas {
            Some(existing) => {
                if has_alpha {
                    existing.ensure_rgba();
                }
                existing
            }
            None => canvas.insert(Canvas::new(
                plan.width,
                plan.height,
                options.background,
                has_alpha,
            )),
        };

        if index == 0 {
            first_profile = decoded.icc_profile.clone();
        } else if same_profile && decoded.icc_profile != first_profile {
            same_profile = false;
            if let Some(profile) = first_profile.as_deref() {
                canvas.convert_placements_to_srgb(&plan.placements[..index], profile);
            }
        }

        let to_srgb = !same_profile;
        canvas.blit(
            decoded.image,
            decoded.icc_profile.as_deref().filter(|_| to_srgb),
            place,
            options.filter,
        )?;
    }

    let icc_profile = if same_profile {
        first_profile
    } else {
        // moxcms writes its own sRGB profile; without one, the output
        // would be taken as sRGB all the same.
        ColorProfile::new_srgb().encode().ok()
    };
    let image = canvas
        .expect("plan requires at least two images")
        .into_image();
    Ok(Decoded { image, icc_profile })
}

enum Canvas {
    Rgb(ImageBuffer<Rgb<u8>, Vec<u8>>),
    Rgba(ImageBuffer<Rgba<u8>, Vec<u8>>),
}

impl Canvas {
    fn new(width: u32, height: u32, background: Background, alpha: bool) -> Self {
        match background {
            Background::Color([red, green, blue]) if !alpha => Self::Rgb(ImageBuffer::from_pixel(
                width,
                height,
                Rgb([red, green, blue]),
            )),
            Background::Color([red, green, blue]) => Self::Rgba(ImageBuffer::from_pixel(
                width,
                height,
                Rgba([red, green, blue, u8::MAX]),
            )),
            Background::Transparent => {
                Self::Rgba(ImageBuffer::from_pixel(width, height, Rgba([0; 4])))
            }
        }
    }

    fn ensure_rgba(&mut self) {
        if let Self::Rgb(rgb) = self {
            let (width, height) = rgb.dimensions();
            let raw = std::mem::take(rgb).into_raw();
            let mut rgba = Vec::with_capacity(raw.len() / 3 * 4);
            for &[r, g, b] in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[r, g, b, u8::MAX]);
            }
            *self = Self::Rgba(
                ImageBuffer::from_raw(width, height, rgba)
                    .expect("upgraded canvas matches RGB dimensions"),
            );
        }
    }

    /// Retroactively converts already-placed (disjoint) tiles in-place from
    /// `profile` to sRGB, leaving background pixels untouched.
    fn convert_placements_to_srgb(&mut self, placements: &[Placement], profile: &[u8]) {
        let (channels, width, bytes): (usize, u32, &mut [u8]) = match self {
            Self::Rgb(buf) => (3, buf.width(), buf.as_mut()),
            Self::Rgba(buf) => (4, buf.width(), buf.as_mut()),
        };
        let colors = if channels == 4 {
            ToSrgb::new(Some(profile))
        } else {
            ToSrgb::rgb(Some(profile))
        };
        let stride = width as usize * channels;
        let max_row = placements
            .iter()
            .map(|place| place.width as usize * channels)
            .max()
            .unwrap_or(0);
        let mut scratch = vec![0u8; max_row];
        for &place in placements {
            let row = place.width as usize * channels;
            let start = place.y as usize * stride + place.x as usize * channels;
            for target in bytes[start..]
                .chunks_mut(stride)
                .take(place.height as usize)
            {
                let dst = &mut target[..row];
                scratch[..row].copy_from_slice(dst);
                colors.convert_into(&scratch[..row], dst);
            }
        }
    }

    fn blit(
        &mut self,
        image: DynamicImage,
        convert_profile: Option<&[u8]>,
        place: Placement,
        filter: Filter,
    ) -> Result<()> {
        let (channels, width, bytes, mut image): (usize, u32, &mut [u8], DynamicImage) = match self
        {
            Self::Rgb(buf) => (
                3,
                buf.width(),
                buf.as_mut(),
                DynamicImage::ImageRgb8(image.into_rgb8()),
            ),
            Self::Rgba(buf) => (
                4,
                buf.width(),
                buf.as_mut(),
                DynamicImage::ImageRgba8(image.into_rgba8()),
            ),
        };
        if (image.width(), image.height()) != (place.width, place.height) {
            let resize = Op::Resize {
                width: place.width,
                height: place.height,
                filter,
            };
            image = edit::apply(image, &[resize])?;
        }
        let colors = if channels == 4 {
            ToSrgb::new(convert_profile)
        } else {
            ToSrgb::rgb(convert_profile)
        };
        let stride = width as usize * channels;
        let row = place.width as usize * channels;
        let start = place.y as usize * stride + place.x as usize * channels;
        for (target, source) in bytes[start..]
            .chunks_mut(stride)
            .zip(image.as_bytes().chunks_exact(row))
        {
            colors.convert_into(source, &mut target[..row]);
        }
        Ok(())
    }

    fn into_image(self) -> DynamicImage {
        match self {
            Self::Rgb(buf) => DynamicImage::ImageRgb8(buf),
            Self::Rgba(buf) => DynamicImage::ImageRgba8(buf),
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView, GrayImage, Luma, RgbImage, RgbaImage};
    use serde_json::json;

    use super::*;

    /// Three images of different sizes, laid out by the plan tests below
    /// with 4 pixels of spacing and 2 of padding.
    const SIZES: [(u32, u32); 3] = [(40, 30), (20, 10), (30, 25)];

    fn options(layout: Layout, align: Align, r#match: bool) -> StitchOptions {
        StitchOptions {
            layout,
            spacing: 4,
            padding: 2,
            background: Background::Color([255; 3]),
            align,
            r#match,
            filter: Filter::Lanczos3,
        }
    }

    /// The output size and each placement as `[x, y, width, height]`.
    type Planned = ((u32, u32), Vec<[u32; 4]>);

    fn planned(sizes: &[(u32, u32)], options: &StitchOptions) -> Planned {
        let plan = plan(sizes, options).unwrap();
        let placements = plan
            .placements
            .iter()
            .map(|place| [place.x, place.y, place.width, place.height])
            .collect();
        ((plan.width, plan.height), placements)
    }

    /// Checks the plan of [`SIZES`] for each alignment.
    fn check(
        layout: Layout,
        r#match: bool,
        size: (u32, u32),
        aligned: [(Align, [[u32; 4]; 3]); 3],
    ) {
        for (align, placements) in aligned {
            assert_eq!(
                planned(&SIZES, &options(layout, align, r#match)),
                (size, placements.to_vec()),
                "{layout:?}, {align:?}, match {}",
                r#match,
            );
        }
    }

    #[test]
    fn a_row_is_as_tall_as_its_tallest_image() {
        check(
            Layout::Horizontal,
            false,
            (102, 34),
            [
                (
                    Align::Start,
                    [[2, 2, 40, 30], [46, 2, 20, 10], [70, 2, 30, 25]],
                ),
                // 2.5 pixels of room either side round toward the start.
                (
                    Align::Center,
                    [[2, 2, 40, 30], [46, 12, 20, 10], [70, 4, 30, 25]],
                ),
                (
                    Align::End,
                    [[2, 2, 40, 30], [46, 22, 20, 10], [70, 7, 30, 25]],
                ),
            ],
        );
    }

    #[test]
    fn a_matched_row_takes_the_smallest_height() {
        // 40 × 30 becomes 13.3 × 10 and 30 × 25 becomes 12 × 10; all are
        // as tall as the row, so alignment changes nothing.
        let placements = [[2, 2, 13, 10], [19, 2, 20, 10], [43, 2, 12, 10]];
        check(
            Layout::Horizontal,
            true,
            (57, 14),
            [
                (Align::Start, placements),
                (Align::Center, placements),
                (Align::End, placements),
            ],
        );
    }

    #[test]
    fn a_column_is_as_wide_as_its_widest_image() {
        check(
            Layout::Vertical,
            false,
            (44, 77),
            [
                (
                    Align::Start,
                    [[2, 2, 40, 30], [2, 36, 20, 10], [2, 50, 30, 25]],
                ),
                (
                    Align::Center,
                    [[2, 2, 40, 30], [12, 36, 20, 10], [7, 50, 30, 25]],
                ),
                (
                    Align::End,
                    [[2, 2, 40, 30], [22, 36, 20, 10], [12, 50, 30, 25]],
                ),
            ],
        );
    }

    #[test]
    fn a_matched_column_takes_the_smallest_width() {
        // 40 × 30 becomes 20 × 15 and 30 × 25 becomes 20 × 16.7.
        let placements = [[2, 2, 20, 15], [2, 21, 20, 10], [2, 35, 20, 17]];
        check(
            Layout::Vertical,
            true,
            (24, 54),
            [
                (Align::Start, placements),
                (Align::Center, placements),
                (Align::End, placements),
            ],
        );
    }

    #[test]
    fn a_grid_sizes_each_column_and_row_by_its_largest_image() {
        // Two columns, so the third image starts a short second row, in a
        // column as wide as the first image.
        check(
            Layout::Grid { columns: 2 },
            false,
            (68, 63),
            [
                (
                    Align::Start,
                    [[2, 2, 40, 30], [46, 2, 20, 10], [2, 36, 30, 25]],
                ),
                (
                    Align::Center,
                    [[2, 2, 40, 30], [46, 12, 20, 10], [7, 36, 30, 25]],
                ),
                (
                    Align::End,
                    [[2, 2, 40, 30], [46, 22, 20, 10], [12, 36, 30, 25]],
                ),
            ],
        );
    }

    #[test]
    fn a_matched_grid_takes_the_smallest_width() {
        check(
            Layout::Grid { columns: 2 },
            true,
            (48, 40),
            [
                (
                    Align::Start,
                    [[2, 2, 20, 15], [26, 2, 20, 10], [2, 21, 20, 17]],
                ),
                (
                    Align::Center,
                    [[2, 2, 20, 15], [26, 4, 20, 10], [2, 21, 20, 17]],
                ),
                (
                    Align::End,
                    [[2, 2, 20, 15], [26, 7, 20, 10], [2, 21, 20, 17]],
                ),
            ],
        );
    }

    #[test]
    fn grid_cells_align_on_both_axes_and_the_last_row_may_be_short() {
        let sizes = [(10, 10), (20, 5), (6, 8), (4, 12), (16, 16)];
        let options = StitchOptions {
            spacing: 1,
            padding: 0,
            ..options(Layout::Grid { columns: 3 }, Align::Center, false)
        };
        // Columns 10, 20, and 6 wide at 0, 11, and 32; rows 10 and 16 tall
        // at 0 and 11.
        assert_eq!(
            planned(&sizes, &options),
            (
                (38, 27),
                vec![
                    [0, 0, 10, 10],
                    [11, 2, 20, 5],
                    [32, 1, 6, 8],
                    [3, 13, 4, 12],
                    [13, 11, 16, 16],
                ]
            )
        );
    }

    #[test]
    fn a_grid_with_more_columns_than_images_is_one_row() {
        for align in [Align::Start, Align::Center, Align::End] {
            assert_eq!(
                plan(&SIZES, &options(Layout::Grid { columns: 9 }, align, false)).unwrap(),
                plan(&SIZES, &options(Layout::Horizontal, align, false)).unwrap(),
            );
        }
    }

    #[test]
    fn matching_rounds_to_the_nearest_pixel_and_keeps_at_least_one() {
        let sizes_of = |sizes: &[(u32, u32)], layout| {
            planned(sizes, &options(layout, Align::Start, true))
                .1
                .iter()
                .map(|&[_, _, width, height]| (width, height))
                .collect::<Vec<_>>()
        };
        // 12.5 rounds up and 0.1 to the one pixel an image keeps.
        assert_eq!(
            sizes_of(&[(25, 20), (9, 10), (1, 100)], Layout::Horizontal),
            [(13, 10), (9, 10), (1, 10)]
        );
        assert_eq!(
            sizes_of(&[(20, 25), (10, 9), (100, 1)], Layout::Vertical),
            [(10, 13), (10, 9), (10, 1)]
        );
    }

    #[test]
    fn plans_that_cannot_be_made_are_refused() {
        let row = options(Layout::Horizontal, Align::Start, false);
        let refused = |sizes: &[(u32, u32)], options: StitchOptions| {
            matches!(plan(sizes, &options), Err(Error::InvalidEdit(_)))
        };
        assert!(refused(&[], row));
        assert!(refused(&[(10, 10)], row));
        assert!(refused(&[(10, 10), (0, 10)], row));
        assert!(refused(&[(10, 10), (10, 0)], row));
        assert!(refused(
            &SIZES,
            options(Layout::Grid { columns: 0 }, Align::Start, false)
        ));
        let widest = StitchOptions {
            spacing: MAX_SPACING,
            padding: MAX_PADDING,
            ..row
        };
        assert!(!refused(&SIZES, widest));
        let wider = StitchOptions {
            spacing: MAX_SPACING + 1,
            ..row
        };
        let deeper = StitchOptions {
            padding: MAX_PADDING + 1,
            ..row
        };
        assert!(refused(&SIZES, wider) && refused(&SIZES, deeper));

        // A side may reach the limit but not pass it, gaps included.
        let tight = StitchOptions {
            spacing: 0,
            padding: 0,
            ..row
        };
        assert!(!refused(&[(MAX_SIDE - 1, 1), (1, 1)], tight));
        assert!(refused(&[(MAX_SIDE, 1), (1, 1)], tight));
        assert!(refused(
            &[(MAX_SIDE - 2, 1), (1, 1)],
            StitchOptions {
                spacing: 2,
                ..tight
            }
        ));
        // So may the number of pixels: 16,384² is exactly the limit.
        let column = StitchOptions {
            layout: Layout::Vertical,
            ..tight
        };
        assert!(!refused(&[(16_384, 16_383), (16_384, 1)], column));
        assert!(refused(&[(16_384, 16_384), (16_384, 1)], column));

        // Sizes near `u32::MAX` are refused without overflowing, and
        // matching shrinks them like any other.
        let huge = StitchOptions {
            layout: Layout::Grid { columns: u32::MAX },
            spacing: MAX_SPACING,
            padding: MAX_PADDING,
            ..row
        };
        assert!(refused(&[(u32::MAX, u32::MAX); 3], huge));
        let shrinking = StitchOptions {
            r#match: true,
            ..tight
        };
        assert_eq!(
            planned(&[(u32::MAX, u32::MAX), (1, 1)], &shrinking),
            ((2, 1), vec![[0, 0, 1, 1], [1, 0, 1, 1]])
        );

        // Stitching refuses what planning does.
        assert!(matches!(
            stitch(vec![solid(1, 1, [0; 3])], &row),
            Err(Error::InvalidEdit(_))
        ));
    }

    #[test]
    fn options_travel_as_the_ui_sends_them() {
        let options: StitchOptions = serde_json::from_str(
            r##"{"layout":{"kind":"grid","columns":3},"spacing":8,"padding":16,
                "background":"#A0b1C2","align":"end","match":true,"filter":"catmullRom"}"##,
        )
        .unwrap();
        assert_eq!(
            options,
            StitchOptions {
                layout: Layout::Grid { columns: 3 },
                spacing: 8,
                padding: 16,
                background: Background::Color([0xa0, 0xb1, 0xc2]),
                align: Align::End,
                r#match: true,
                filter: Filter::CatmullRom,
            }
        );
        assert_eq!(
            serde_json::to_value(options).unwrap(),
            json!({
                "layout": { "kind": "grid", "columns": 3 },
                "spacing": 8,
                "padding": 16,
                "background": "#a0b1c2",
                "align": "end",
                "match": true,
                "filter": "catmullRom",
            })
        );
        for (json, layout) in [
            (json!({ "kind": "horizontal" }), Layout::Horizontal),
            (json!({ "kind": "vertical" }), Layout::Vertical),
        ] {
            assert_eq!(serde_json::from_value::<Layout>(json).unwrap(), layout);
        }
        assert_eq!(
            serde_json::from_value::<Background>(json!("transparent")).unwrap(),
            Background::Transparent
        );
        for refused in [
            "",
            "red",
            "#12345",
            "#1234567",
            "#12345g",
            "#+12345",
            "Transparent",
            "#a0b1c2 ",
        ] {
            assert!(
                serde_json::from_value::<Background>(json!(refused)).is_err(),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn plans_serialize_for_the_ui() {
        let plan = plan(
            &[(3, 2), (1, 1)],
            &options(Layout::Horizontal, Align::Start, false),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(plan).unwrap(),
            json!({
                "width": 12,
                "height": 6,
                "placements": [
                    { "x": 2, "y": 2, "width": 3, "height": 2 },
                    { "x": 9, "y": 2, "width": 1, "height": 1 },
                ],
            })
        );
    }

    fn solid(width: u32, height: u32, color: [u8; 3]) -> Decoded {
        Decoded {
            image: DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb(color))),
            icc_profile: None,
        }
    }

    #[test]
    fn opaque_images_make_rgb_on_a_color_and_rgba_on_transparency() {
        let gray = Decoded {
            image: DynamicImage::ImageLuma8(GrayImage::from_pixel(2, 3, Luma([100]))),
            icc_profile: None,
        };
        let row = StitchOptions {
            spacing: 2,
            padding: 1,
            background: Background::Color([9, 9, 9]),
            filter: Filter::Nearest,
            ..options(Layout::Horizontal, Align::Start, false)
        };
        // Red 3 × 2 at 1, 1 and gray 2 × 3 at 6, 1 in a 9 × 5 canvas.
        let color_at = |x, y, background| match (x, y) {
            (1..=3, 1..=2) => [255, 0, 0, 255],
            (6..=7, 1..=3) => [100, 100, 100, 255],
            _ => background,
        };

        let result = stitch(vec![solid(3, 2, [255, 0, 0]), gray.clone()], &row).unwrap();
        let expected = RgbImage::from_fn(9, 5, |x, y| {
            let [red, green, blue, _] = color_at(x, y, [9, 9, 9, 255]);
            Rgb([red, green, blue])
        });
        assert_eq!(result.image, DynamicImage::ImageRgb8(expected));

        let clear = StitchOptions {
            background: Background::Transparent,
            ..row
        };
        let result = stitch(vec![solid(3, 2, [255, 0, 0]), gray], &clear).unwrap();
        let expected = RgbaImage::from_fn(9, 5, |x, y| Rgba(color_at(x, y, [0; 4])));
        assert_eq!(result.image, DynamicImage::ImageRgba8(expected));
    }

    #[test]
    fn an_image_with_alpha_makes_rgba_and_keeps_its_transparency() {
        let mut glass = RgbaImage::from_pixel(2, 2, Rgba([10, 20, 30, 255]));
        glass.put_pixel(0, 0, Rgba([10, 20, 30, 0]));
        let images = vec![
            Decoded {
                image: DynamicImage::ImageRgba8(glass),
                icc_profile: None,
            },
            solid(2, 2, [255, 0, 0]),
        ];
        let column = StitchOptions {
            spacing: 0,
            padding: 1,
            background: Background::Color([9, 9, 9]),
            ..options(Layout::Vertical, Align::Start, false)
        };
        let result = stitch(images, &column).unwrap();
        // The background shows only around the images, not through one.
        let expected = RgbaImage::from_fn(4, 6, |x, y| match (x, y) {
            (1, 1) => Rgba([10, 20, 30, 0]),
            (1..=2, 1..=2) => Rgba([10, 20, 30, 255]),
            (1..=2, 3..=4) => Rgba([255, 0, 0, 255]),
            _ => Rgba([9, 9, 9, 255]),
        });
        assert_eq!(result.image, DynamicImage::ImageRgba8(expected));
    }

    #[test]
    fn deep_images_come_out_8_bit() {
        let deep = Decoded {
            image: DynamicImage::ImageRgb16(ImageBuffer::from_pixel(
                1,
                1,
                Rgb([u16::MAX, 0, 128 * 257]),
            )),
            icc_profile: None,
        };
        let tight = StitchOptions {
            spacing: 0,
            padding: 0,
            ..options(Layout::Horizontal, Align::Start, false)
        };
        let result = stitch(vec![deep, solid(1, 1, [1, 2, 3])], &tight).unwrap();
        let expected = RgbImage::from_raw(2, 1, vec![255, 0, 128, 1, 2, 3]).unwrap();
        assert_eq!(result.image, DynamicImage::ImageRgb8(expected));
    }

    #[test]
    fn matching_scales_only_the_images_drawn_at_another_size() {
        // Every pixel of the smaller image differs, so any resampling of it
        // would show.
        let small = RgbImage::from_fn(4, 2, |x, y| Rgb([x as u8 * 60, y as u8 * 200, 7]));
        let images = vec![
            solid(8, 4, [0, 0, 255]),
            Decoded {
                image: DynamicImage::ImageRgb8(small.clone()),
                icc_profile: None,
            },
        ];
        let row = StitchOptions {
            spacing: 0,
            padding: 0,
            filter: Filter::Nearest,
            ..options(Layout::Horizontal, Align::Start, true)
        };
        let result = stitch(images, &row).unwrap();
        let image = result.image.as_rgb8().unwrap();
        assert_eq!(image.dimensions(), (8, 2));
        assert!(
            image
                .view(0, 0, 4, 2)
                .pixels()
                .all(|(_, _, pixel)| pixel == Rgb([0, 0, 255]))
        );
        assert_eq!(image.view(4, 0, 4, 2).to_image(), small);
    }

    #[test]
    fn a_profile_is_kept_only_when_every_image_carries_it() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let adobe = ColorProfile::new_adobe_rgb().encode().unwrap();
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        let (p3, adobe, srgb) = (p3.as_slice(), adobe.as_slice(), srgb.as_slice());
        let tagged = |profile: Option<&[u8]>| Decoded {
            icc_profile: profile.map(<[u8]>::to_vec),
            ..solid(2, 2, [50, 60, 70])
        };
        let row = options(Layout::Horizontal, Align::Start, false);
        for (profiles, kept) in [
            (vec![Some(p3), Some(p3), Some(p3)], Some(p3)),
            (vec![None, None], None),
            (vec![Some(p3), Some(p3), Some(adobe)], Some(srgb)),
            (vec![Some(p3), None], Some(srgb)),
            (vec![None, Some(p3)], Some(srgb)),
        ] {
            let images = profiles.iter().map(|&profile| tagged(profile)).collect();
            let result = stitch(images, &row).unwrap();
            assert_eq!(result.icc_profile.as_deref(), kept, "{profiles:?}");
            if kept != Some(srgb) {
                // Kept with its profile, each image keeps its values too.
                let unchanged = |pixel: &Rgb<u8>| pixel.0 == [50, 60, 70] || pixel.0 == [255; 3];
                let image = result.image.as_rgb8().unwrap();
                assert!(image.pixels().all(unchanged), "{profiles:?}");
            }
        }
    }

    /// 8-bit RGB `pixels` in Display P3 converted to sRGB in floating
    /// point: what the 8-bit conversion is held to.
    fn p3_to_srgb(pixels: &[u8]) -> Vec<u8> {
        let transform = ColorProfile::new_display_p3()
            .create_transform_f32(
                moxcms::Layout::Rgb,
                &ColorProfile::new_srgb(),
                moxcms::Layout::Rgb,
                moxcms::TransformOptions::default(),
            )
            .unwrap();
        let source: Vec<f32> = pixels
            .iter()
            .map(|&value| f32::from(value) / 255.0)
            .collect();
        let mut converted = vec![0.0; source.len()];
        transform.transform(&source, &mut converted).unwrap();
        converted
            .iter()
            .map(|&value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect()
    }

    /// Whether `a` and `b` differ by at most one level in every sample.
    fn within_a_level(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1)
    }

    #[test]
    fn images_in_different_profiles_meet_in_srgb() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let ramp = RgbImage::from_fn(6, 4, |x, y| {
            let (x, y) = (x as u8, y as u8);
            Rgb([20 + 40 * x, 10 + 60 * y, 200 - 30 * x])
        });
        let expected = RgbImage::from_raw(6, 4, p3_to_srgb(&ramp)).unwrap();
        assert!(
            !within_a_level(&expected, &ramp),
            "the conversion moves these colors"
        );
        let rgb = DynamicImage::ImageRgb8(ramp);
        let mut glass = rgb.to_rgba8();
        for (x, _, pixel) in glass.enumerate_pixels_mut() {
            pixel[3] = x as u8 * 50;
        }
        let row = StitchOptions {
            spacing: 0,
            padding: 0,
            ..options(Layout::Horizontal, Align::Start, false)
        };
        let in_color = Background::Color([9, 9, 9]);
        for (image, background) in [
            (rgb.clone(), in_color),
            (rgb.clone(), Background::Transparent),
            (rgb.to_rgb16().into(), in_color),
            (glass.into(), in_color),
        ] {
            let case = format!("{:?} on {background}", image.color());
            let alpha = image.to_rgba8();
            let images = vec![
                Decoded {
                    image,
                    icc_profile: Some(p3.clone()),
                },
                solid(2, 4, [50, 60, 70]),
            ];
            let result = stitch(images, &StitchOptions { background, ..row }).unwrap();
            let stitched = result.image.to_rgba8();
            for (x, y, pixel) in stitched.view(0, 0, 6, 4).pixels() {
                let [red, green, blue] = expected.get_pixel(x, y).0;
                let wanted = [red, green, blue, alpha.get_pixel(x, y)[3]];
                assert!(
                    within_a_level(&pixel.0, &wanted),
                    "{case}: {pixel:?} at {x}, {y}, not {wanted:?}"
                );
            }
            // An image without a profile is in sRGB already.
            assert!(
                stitched
                    .view(6, 0, 2, 4)
                    .pixels()
                    .all(|(_, _, pixel)| pixel.0 == [50, 60, 70, 255]),
                "{case}"
            );

            // The output says it is in sRGB, in a profile picos keeps and
            // names, and its colors are shown as they are.
            let profile = result.icc_profile.unwrap();
            assert!(crate::icc::describes_rgb(&profile));
            assert_eq!(
                crate::icc::profile_description(&profile).as_deref(),
                Some("sRGB IEC61966-2.1")
            );
            let mut shown = expected.clone().into_raw();
            ToSrgb::rgb(Some(&profile)).convert(&mut shown);
            assert!(within_a_level(&shown, &expected), "{case}");
        }
    }

    #[test]
    fn streaming_stitch_upgrades_alpha_late_and_preserves_background_on_profile_mismatch() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let mut glass = RgbaImage::from_pixel(2, 2, Rgba([20, 40, 60, 255]));
        glass.put_pixel(1, 1, Rgba([20, 40, 60, 0]));
        let row = StitchOptions {
            spacing: 2,
            padding: 1,
            background: Background::Color([12, 34, 56]),
            ..options(Layout::Horizontal, Align::Start, false)
        };
        let result = stitch_stream(&[(2, 2), (2, 2)], &row, |index| {
            Ok(match index {
                0 => Decoded {
                    image: DynamicImage::ImageRgb8(RgbImage::from_pixel(2, 2, Rgb([220, 30, 30]))),
                    icc_profile: Some(p3.clone()),
                },
                _ => Decoded {
                    image: DynamicImage::ImageRgba8(glass.clone()),
                    icc_profile: None,
                },
            })
        })
        .unwrap();
        let rgba = result.image.as_rgba8().unwrap();
        // Background pixels in padding/spacing remain untouched [12, 34, 56, 255].
        assert_eq!(rgba.get_pixel(0, 0).0, [12, 34, 56, 255]);
        assert_eq!(rgba.get_pixel(3, 1).0, [12, 34, 56, 255]);
        // Second image keeps its transparency.
        assert_eq!(rgba.get_pixel(6, 2).0, [20, 40, 60, 0]);
        // First image was retroactively converted from P3 to sRGB.
        let expected_first = p3_to_srgb(&[220, 30, 30]);
        assert!(within_a_level(
            &rgba.get_pixel(1, 1).0[..3],
            &expected_first
        ));
        assert_eq!(rgba.get_pixel(1, 1).0[3], 255);
    }
}
