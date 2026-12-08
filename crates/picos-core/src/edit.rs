//! The editing model (DESIGN.md §5.5, §6.2): a document is its source image
//! plus an ordered list of operations and an undo cursor. Nothing touches
//! the source file; [`apply`] bakes the operations into pixels for a
//! preview or an export.

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::DynamicImage;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Longest side an operation may produce: JPEG's limit, and far past any
/// camera's.
pub const MAX_SIDE: u32 = 65_535;

/// Most pixels an operation may produce: 1 GiB at 8-bit RGBA.
pub const MAX_PIXELS: u64 = 1 << 28;

/// How `Op::Resize` resamples (DESIGN.md §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    #[default]
    Lanczos3,
    CatmullRom,
    Bilinear,
    /// Copies the nearest pixel, for pixel art.
    Nearest,
}

/// One editing step, applied to the pixels the steps before it produce.
/// Serializes with a `kind` tag, e.g. `{"kind":"rotate90","turns":1}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Op {
    /// Quarter turns clockwise: 1, 2, or 3.
    Rotate90 { turns: u8 },
    /// Mirrors left to right when `horizontal`, else top to bottom.
    Flip { horizontal: bool },
    /// Keeps the rectangle at `x`, `y` of the image so far.
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// Scales to exactly `width` × `height`.
    Resize {
        width: u32,
        height: u32,
        filter: Filter,
    },
}

impl Op {
    /// The size this operation turns a `width` × `height` image into, or
    /// why it cannot apply to one.
    pub fn output_size(self, (width, height): (u32, u32)) -> Result<(u32, u32)> {
        match self {
            Op::Rotate90 { turns: 1 | 3 } => Ok((height, width)),
            Op::Rotate90 { turns: 2 } => Ok((width, height)),
            Op::Rotate90 { .. } => Err(Error::InvalidEdit("a rotation turns 1 to 3 times")),
            Op::Flip { .. } => Ok((width, height)),
            Op::Crop {
                x,
                y,
                width: crop_width,
                height: crop_height,
            } => {
                let inside = |start: u32, length: u32, limit: u32| {
                    length > 0 && start.checked_add(length).is_some_and(|end| end <= limit)
                };
                if inside(x, crop_width, width) && inside(y, crop_height, height) {
                    Ok((crop_width, crop_height))
                } else {
                    Err(Error::InvalidEdit(
                        "the crop must be a non-empty part of the image",
                    ))
                }
            }
            Op::Resize {
                width: new_width,
                height: new_height,
                ..
            } => {
                let sides =
                    (1..=MAX_SIDE).contains(&new_width) && (1..=MAX_SIDE).contains(&new_height);
                if sides && u64::from(new_width) * u64::from(new_height) <= MAX_PIXELS {
                    Ok((new_width, new_height))
                } else {
                    Err(Error::InvalidEdit("the new size is empty or too large"))
                }
            }
        }
    }
}

/// A source image's operations, with an undo cursor through them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    source: (u32, u32),
    ops: Vec<Op>,
    /// `sizes[i]` is the image's size after `ops[i]`.
    sizes: Vec<(u32, u32)>,
    /// How many of `ops` are in effect; the rest can be redone.
    applied: usize,
}

impl Document {
    /// A document with no operations, for a source of this size.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            source: (width, height),
            ops: Vec::new(),
            sizes: Vec::new(),
            applied: 0,
        }
    }

    /// The operations in effect, oldest first.
    pub fn ops(&self) -> &[Op] {
        &self.ops[..self.applied]
    }

    /// The image's size after the operations in effect.
    pub fn size(&self) -> (u32, u32) {
        self.applied
            .checked_sub(1)
            .map_or(self.source, |last| self.sizes[last])
    }

    /// Adds `op` after the operations in effect, dropping any that were
    /// undone. Fails, changing nothing, when `op` cannot apply at the
    /// current size.
    pub fn push(&mut self, op: Op) -> Result<()> {
        let size = op.output_size(self.size())?;
        self.ops.truncate(self.applied);
        self.sizes.truncate(self.applied);
        self.ops.push(op);
        self.sizes.push(size);
        self.applied += 1;
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }

    pub fn can_redo(&self) -> bool {
        self.applied < self.ops.len()
    }

    /// Takes back the last operation in effect; `false` when there is none.
    pub fn undo(&mut self) -> bool {
        let undone = self.can_undo();
        if undone {
            self.applied -= 1;
        }
        undone
    }

    /// Puts back the last operation undone; `false` when there is none.
    pub fn redo(&mut self) -> bool {
        let redone = self.can_redo();
        if redone {
            self.applied += 1;
        }
        redone
    }
}

/// Applies `ops` to `image` in order. Pixels keep their color type, so a
/// 16-bit image stays 16-bit. Fails when an operation does not fit the
/// image it receives.
pub fn apply(mut image: DynamicImage, ops: &[Op]) -> Result<DynamicImage> {
    for &op in ops {
        op.output_size((image.width(), image.height()))?;
        image = match op {
            Op::Rotate90 { turns: 1 } => image.rotate90(),
            Op::Rotate90 { turns: 2 } => image.rotate180(),
            Op::Rotate90 { .. } => image.rotate270(),
            Op::Flip { horizontal: true } => image.fliph(),
            Op::Flip { horizontal: false } => image.flipv(),
            Op::Crop {
                x,
                y,
                width,
                height,
            } => image.crop_imm(x, y, width, height),
            Op::Resize {
                width,
                height,
                filter,
            } => resize(&image, width, height, filter)?,
        };
    }
    Ok(image)
}

fn resize(image: &DynamicImage, width: u32, height: u32, filter: Filter) -> Result<DynamicImage> {
    let algorithm = match filter {
        Filter::Lanczos3 => ResizeAlg::Convolution(FilterType::Lanczos3),
        Filter::CatmullRom => ResizeAlg::Convolution(FilterType::CatmullRom),
        Filter::Bilinear => ResizeAlg::Convolution(FilterType::Bilinear),
        Filter::Nearest => ResizeAlg::Nearest,
    };
    let mut target = DynamicImage::new(width, height, image.color());
    Resizer::new().resize(
        image,
        &mut target,
        &ResizeOptions::new().resize_alg(algorithm),
    )?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    const ROTATE: Op = Op::Rotate90 { turns: 1 };
    const CROP: Op = Op::Crop {
        x: 10,
        y: 20,
        width: 100,
        height: 50,
    };

    /// Each pixel holds its own position, so moved pixels show where from.
    fn positions(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            Rgb([x as u8, y as u8, 0])
        }))
    }

    #[test]
    fn undo_and_redo_move_through_the_operations() {
        let mut document = Document::new(400, 200);
        assert!(!document.can_undo() && !document.undo());
        document.push(ROTATE).unwrap();
        document.push(CROP).unwrap();
        assert_eq!(document.ops(), &[ROTATE, CROP]);
        assert_eq!(document.size(), (100, 50));

        assert!(document.undo());
        assert_eq!(
            (document.ops(), document.size()),
            (&[ROTATE][..], (200, 400))
        );
        assert!(document.can_redo() && document.redo());
        assert_eq!(document.size(), (100, 50));
        assert!(!document.redo());

        // A new operation after an undo drops the undone one.
        document.undo();
        document.push(Op::Flip { horizontal: true }).unwrap();
        assert_eq!(document.ops(), &[ROTATE, Op::Flip { horizontal: true }]);
        assert!(!document.can_redo());
    }

    #[test]
    fn operations_that_do_not_fit_are_refused_and_change_nothing() {
        let mut document = Document::new(100, 60);
        for op in [
            Op::Rotate90 { turns: 0 },
            Op::Rotate90 { turns: 4 },
            CROP, // 10 + 100 is wider than 100
            Op::Crop {
                x: 0,
                y: 0,
                width: 0,
                height: 10,
            },
            Op::Crop {
                x: u32::MAX,
                y: 0,
                width: 2,
                height: 10,
            },
            Op::Resize {
                width: 0,
                height: 10,
                filter: Filter::Lanczos3,
            },
            Op::Resize {
                width: MAX_SIDE + 1,
                height: 1,
                filter: Filter::Lanczos3,
            },
            Op::Resize {
                width: MAX_SIDE,
                height: MAX_SIDE,
                filter: Filter::Lanczos3,
            },
        ] {
            let error = document.push(op).unwrap_err();
            assert!(matches!(error, Error::InvalidEdit(_)), "{op:?}: {error:?}");
        }
        assert_eq!((document.ops(), document.size()), (&[][..], (100, 60)));
        // The crop that did not fit fits once the image is turned.
        document.push(ROTATE).unwrap();
        assert!(
            document
                .push(Op::Crop {
                    x: 0,
                    y: 0,
                    width: 60,
                    height: 100
                })
                .is_ok()
        );
    }

    #[test]
    fn apply_moves_pixels_as_each_operation_says() {
        let image = positions(4, 2);
        let turned = apply(image.clone(), &[ROTATE]).unwrap().to_rgb8();
        assert_eq!(turned.dimensions(), (2, 4));
        // Clockwise: the top-left pixel ends at the top right.
        assert_eq!(turned.get_pixel(1, 0), &Rgb([0, 0, 0]));
        assert_eq!(turned.get_pixel(0, 0), &Rgb([0, 1, 0]));

        let mirrored = apply(image.clone(), &[Op::Flip { horizontal: true }])
            .unwrap()
            .to_rgb8();
        assert_eq!(mirrored.get_pixel(0, 0), &Rgb([3, 0, 0]));
        let flipped = apply(image.clone(), &[Op::Flip { horizontal: false }])
            .unwrap()
            .to_rgb8();
        assert_eq!(flipped.get_pixel(0, 0), &Rgb([0, 1, 0]));

        let crop = Op::Crop {
            x: 1,
            y: 1,
            width: 2,
            height: 1,
        };
        let cropped = apply(image.clone(), &[crop]).unwrap().to_rgb8();
        assert_eq!(cropped.dimensions(), (2, 1));
        assert_eq!(cropped.get_pixel(0, 0), &Rgb([1, 1, 0]));

        // Operations act on what the ones before produced.
        assert!(
            apply(
                image,
                &[
                    ROTATE,
                    Op::Crop {
                        x: 0,
                        y: 3,
                        width: 2,
                        height: 1
                    }
                ]
            )
            .is_ok()
        );
    }

    #[test]
    fn resize_keeps_the_color_type() {
        let deep =
            DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(8, 4, Rgb([60_000, 1, 300])));
        for filter in [
            Filter::Lanczos3,
            Filter::CatmullRom,
            Filter::Bilinear,
            Filter::Nearest,
        ] {
            let op = Op::Resize {
                width: 3,
                height: 5,
                filter,
            };
            let resized = apply(deep.clone(), &[op]).unwrap();
            assert_eq!((resized.width(), resized.height()), (3, 5));
            let DynamicImage::ImageRgb16(pixels) = resized else {
                panic!("{filter:?} changed the color type");
            };
            assert_eq!(pixels.get_pixel(1, 2), &Rgb([60_000, 1, 300]), "{filter:?}");
        }
    }

    #[test]
    fn operations_serialize_with_a_kind_tag() {
        let json = |op: Op| serde_json::to_string(&op).unwrap();
        assert_eq!(json(ROTATE), r#"{"kind":"rotate90","turns":1}"#);
        assert_eq!(
            json(Op::Flip { horizontal: false }),
            r#"{"kind":"flip","horizontal":false}"#
        );
        assert_eq!(
            json(CROP),
            r#"{"kind":"crop","x":10,"y":20,"width":100,"height":50}"#
        );
        let resize = Op::Resize {
            width: 3,
            height: 5,
            filter: Filter::CatmullRom,
        };
        let text = json(resize);
        assert_eq!(
            text,
            r#"{"kind":"resize","width":3,"height":5,"filter":"catmullRom"}"#
        );
        assert_eq!(serde_json::from_str::<Op>(&text).unwrap(), resize);
    }
}
