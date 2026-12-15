//! Golden-image tests (DESIGN.md §10.2): every editing operation applied to
//! one generated source, and each stitch layout and option applied to a few
//! generated inputs, compared with a reference PNG in `tests/golden`.
//!
//! Turning, flipping, cropping, and stitching without scaling move pixels
//! exactly, so they must match exactly. Resampling may round differently
//! with each CPU's SIMD path, so resizing, straightening, annotating (whose
//! SVG is drawn antialiased), and matched stitching may differ by
//! `RESAMPLING_TOLERANCE` per channel. After a deliberate change, rewrite
//! the references with
//! `PICOS_UPDATE_GOLDEN=1 cargo test -p picos-core --test golden` and
//! look at what changed before committing them.

use std::path::PathBuf;

use image::{DynamicImage, ImageBuffer, Rgb, RgbImage, Rgba, RgbaImage};
use picos_core::adjust::Adjustments;
use picos_core::annotate::{Point, Rect, RedactMode, Shape};
use picos_core::edit::{Filter, Op, apply};
use picos_core::render::Decoded;
use picos_core::stitch::{Align, Background, Layout, StitchOptions, stitch};
use picos_core::watermark::{Corner, Mark, Placement, Watermark, Weight};

/// Most a resampled channel may differ from its reference, out of 255.
const RESAMPLING_TOLERANCE: u8 = 2;

/// A 64 × 48 picture with what resampling shows: smooth gradients, hard
/// edges, a thin diagonal, and fine noise.
fn source() -> DynamicImage {
    let mut seed = 0x2545_f491_u32;
    DynamicImage::ImageRgb8(RgbImage::from_fn(64, 48, |x, y| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 28) as u8;
        let edge = if x < 32 { 40 } else { 200 };
        let line = if x.abs_diff(y * 4 / 3) <= 1 { 255 } else { 0 };
        Rgb([
            (x * 4) as u8 ^ noise,
            (y * 5) as u8 | line,
            edge.max(line) - noise,
        ])
    }))
}

fn reference(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.png"))
}

/// Applies `ops` to `image` and compares the result with the reference
/// `name`, or writes it there when updating.
fn check(name: &str, image: DynamicImage, ops: &[Op], tolerance: u8) {
    compare(name, &apply(image, ops).unwrap(), tolerance);
}

/// Compares `result` with the reference `name`, or writes it there when
/// updating.
fn compare(name: &str, result: &DynamicImage, tolerance: u8) {
    let path = reference(name);
    if std::env::var_os("PICOS_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        result.save(&path).unwrap();
        return;
    }
    let expected = image::open(&path).unwrap_or_else(|error| {
        panic!(
            "{name}: no reference at {} ({error}); see this file's header",
            path.display()
        )
    });
    assert_eq!(result.color(), expected.color(), "{name}: color type");
    assert_eq!(
        (result.width(), result.height()),
        (expected.width(), expected.height()),
        "{name}: size"
    );
    let worst = channels(result)
        .zip(channels(&expected))
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap_or(0);
    let is_16bit = matches!(
        result,
        DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
            | DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
    );
    let tolerance = u16::from(tolerance) * if is_16bit { 257 } else { 1 };
    assert!(
        worst <= tolerance,
        "{name}: a channel is off by {worst}, more than {tolerance}"
    );
}

/// Every channel value, widened so 8- and 16-bit images compare alike.
fn channels(image: &DynamicImage) -> Box<dyn Iterator<Item = u16> + '_> {
    match image {
        DynamicImage::ImageLuma16(buffer) => Box::new(buffer.as_raw().iter().copied()),
        DynamicImage::ImageLumaA16(buffer) => Box::new(buffer.as_raw().iter().copied()),
        DynamicImage::ImageRgb16(buffer) => Box::new(buffer.as_raw().iter().copied()),
        DynamicImage::ImageRgba16(buffer) => Box::new(buffer.as_raw().iter().copied()),
        _ => Box::new(image.as_bytes().iter().map(|&value| u16::from(value))),
    }
}

const EXACT: u8 = 0;

#[test]
fn turns_and_flips() {
    for (name, op) in [
        ("rotate-90", Op::Rotate90 { turns: 1 }),
        ("rotate-180", Op::Rotate90 { turns: 2 }),
        ("rotate-270", Op::Rotate90 { turns: 3 }),
        ("flip-horizontal", Op::Flip { horizontal: true }),
        ("flip-vertical", Op::Flip { horizontal: false }),
    ] {
        check(name, source(), &[op], EXACT);
    }
}

#[test]
fn crop() {
    let crop = Op::Crop {
        x: 10,
        y: 6,
        width: 30,
        height: 20,
    };
    check("crop", source(), &[crop], EXACT);
}

#[test]
fn resize_with_each_filter() {
    for (name, filter) in [
        ("lanczos3", Filter::Lanczos3),
        ("catmull-rom", Filter::CatmullRom),
        ("bilinear", Filter::Bilinear),
        ("nearest", Filter::Nearest),
    ] {
        let down = Op::Resize {
            width: 40,
            height: 30,
            filter,
        };
        check(
            &format!("resize-down-{name}"),
            source(),
            &[down],
            RESAMPLING_TOLERANCE,
        );
        let up = Op::Resize {
            width: 96,
            height: 72,
            filter,
        };
        check(
            &format!("resize-up-{name}"),
            source(),
            &[up],
            RESAMPLING_TOLERANCE,
        );
    }
}

#[test]
fn resize_keeps_16_bits() {
    let deep = DynamicImage::ImageRgb16(ImageBuffer::from_fn(64, 48, |x, y| {
        Rgb([(x * 1000) as u16, (y * 1300) as u16, 40_000])
    }));
    let down = Op::Resize {
        width: 40,
        height: 30,
        filter: Filter::Lanczos3,
    };
    check(
        "resize-16-bit",
        deep,
        std::slice::from_ref(&down),
        RESAMPLING_TOLERANCE,
    );

    let deep_rgba = DynamicImage::ImageRgba16(ImageBuffer::from_fn(64, 48, |x, y| {
        Rgba([
            (x * 1000) as u16,
            (y * 1300) as u16,
            40_000,
            if x < 16 { 32_768 } else { u16::MAX },
        ])
    }));
    check(
        "resize-16-bit-rgba",
        deep_rgba,
        &[down],
        RESAMPLING_TOLERANCE,
    );
}

#[test]
fn adjust() {
    let op = Op::Adjust(Adjustments {
        exposure: 25,
        contrast: 20,
        saturation: 30,
        temperature: -15,
        tint: 10,
    });
    check("adjust", source(), &[op], RESAMPLING_TOLERANCE);
}

#[test]
fn watermark() {
    let op = Op::Watermark(Watermark {
        mark: Mark::Text {
            text: "PICOS".into(),
            weight: Weight::Bold,
            color: "#ffffff".into(),
            shadow: true,
            font: None,
            italic: false,
        },
        placement: Placement::Corner {
            corner: Corner::BottomRight,
            margin: 50,
        },
        size: 400,
        opacity: 80,
    });
    check("watermark", source(), &[op], RESAMPLING_TOLERANCE);
}

#[test]
fn straighten_both_ways() {
    check(
        "straighten-7.5",
        source(),
        &[Op::Straighten { tenths: 75 }],
        RESAMPLING_TOLERANCE,
    );
    check(
        "straighten--20",
        source(),
        &[Op::Straighten { tenths: -200 }],
        RESAMPLING_TOLERANCE,
    );
}

#[test]
fn operations_in_sequence() {
    let ops = [
        Op::Rotate90 { turns: 1 },
        Op::Straighten { tenths: 30 },
        Op::Crop {
            x: 4,
            y: 8,
            width: 36,
            height: 40,
        },
        Op::Flip { horizontal: true },
        Op::Resize {
            width: 27,
            height: 30,
            filter: Filter::CatmullRom,
        },
    ];
    check("sequence", source(), &ops, RESAMPLING_TOLERANCE);
}

#[test]
fn annotate() {
    let redact = |x, y, width, height, mode, cell| Shape::Redact {
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        mode,
        cell,
    };
    let op = Op::Annotate {
        shapes: vec![
            redact(2.5, 3.0, 10.0, 7.5, RedactMode::Solid, 2),
            redact(20.0, 3.0, 15.0, 13.0, RedactMode::Pixelate, 4),
            redact(40.0, 3.0, 21.0, 14.0, RedactMode::Blur, 5),
            Shape::Magnifier {
                source: Point { x: 40.0, y: 30.0 },
                target: Point { x: 14.0, y: 32.0 },
                radius: 10.0,
                zoom: 2.5,
                color: "#ffffff".into(),
                stroke: 1.5,
            },
        ],
        svg:
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48">
            <circle cx="40" cy="30" r="4" fill="none" stroke="#ffffff" stroke-width="1.5"/>
            <circle cx="14" cy="32" r="10" fill="none" stroke="#ffffff" stroke-width="1.5"/>
            <path d="M4 44L24 24" stroke="#ff3b30" stroke-width="3" stroke-linecap="round"/>
            <path d="M28 20L22 22L26 26Z" fill="#ff3b30"/>
            <text x="30" y="46" font-family="Inter" font-size="9" fill="#ffd60a">Ab</text>
        </svg>"##
                .into(),
    };
    check("annotate", source(), &[op], RESAMPLING_TOLERANCE);
}

/// Four inputs of different sizes and patterns, so each one's place and
/// scale show: a 24 × 16 checkerboard, a 12 × 20 gradient, 16 × 12
/// stripes, and a 14 × 14 disc on transparency.
fn stitch_inputs() -> [Decoded; 4] {
    let checkerboard = RgbImage::from_fn(24, 16, |x, y| {
        if (x / 4 + y / 4) % 2 == 0 {
            Rgb([230, 60, 50])
        } else {
            Rgb([250, 240, 220])
        }
    });
    let gradient = RgbImage::from_fn(12, 20, |x, y| Rgb([(x * 20) as u8, (y * 12) as u8, 200]));
    let stripes = RgbImage::from_fn(16, 12, |x, _| {
        if x % 4 < 2 {
            Rgb([40, 160, 90])
        } else {
            Rgb([20, 40, 30])
        }
    });
    let disc = RgbaImage::from_fn(14, 14, |x, y| {
        let (dx, dy) = (x as i32 * 2 - 13, y as i32 * 2 - 13);
        if dx * dx + dy * dy <= 13 * 13 {
            Rgba([250, 200, 40, 255])
        } else {
            Rgba([0; 4])
        }
    });
    [
        DynamicImage::ImageRgb8(checkerboard),
        DynamicImage::ImageRgb8(gradient),
        DynamicImage::ImageRgb8(stripes),
        DynamicImage::ImageRgba8(disc),
    ]
    .map(|image| Decoded {
        image,
        icc_profile: None,
    })
}

#[test]
fn stitch_layouts() {
    let [checkerboard, gradient, stripes, disc] = stitch_inputs();
    let options = |layout, align| StitchOptions {
        layout,
        spacing: 0,
        padding: 0,
        background: "#303030".parse().unwrap(),
        align,
        r#match: false,
        filter: Filter::Lanczos3,
    };
    let opaque = || vec![checkerboard.clone(), gradient.clone(), stripes.clone()];
    for (name, images, options, tolerance) in [
        (
            "stitch-horizontal-center-spacing",
            opaque(),
            StitchOptions {
                spacing: 4,
                ..options(Layout::Horizontal, Align::Center)
            },
            EXACT,
        ),
        (
            "stitch-vertical-match",
            opaque(),
            StitchOptions {
                spacing: 2,
                padding: 2,
                background: "#ffffff".parse().unwrap(),
                r#match: true,
                ..options(Layout::Vertical, Align::Start)
            },
            RESAMPLING_TOLERANCE,
        ),
        (
            "stitch-grid-2-padding-end",
            opaque(),
            StitchOptions {
                spacing: 3,
                padding: 6,
                background: "#2050a0".parse().unwrap(),
                ..options(Layout::Grid { columns: 2 }, Align::End)
            },
            EXACT,
        ),
        (
            "stitch-transparent",
            vec![disc, checkerboard, gradient],
            StitchOptions {
                spacing: 2,
                padding: 2,
                background: Background::Transparent,
                ..options(Layout::Horizontal, Align::Center)
            },
            EXACT,
        ),
    ] {
        compare(name, &stitch(images, &options).unwrap().image, tolerance);
    }
}
