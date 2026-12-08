//! Golden-image tests (DESIGN.md §10.2): every editing operation applied to
//! one generated source, compared with a reference PNG in `tests/golden`.
//!
//! Turning, flipping, and cropping move pixels exactly, so they must match
//! exactly. Resampling may round differently with each CPU's SIMD path, so
//! resizing and straightening may differ by `RESAMPLING_TOLERANCE` per
//! channel. After a deliberate change, rewrite the references with
//! `PICOS_UPDATE_GOLDEN=1 cargo test -p picos-core --test golden` and
//! look at what changed before committing them.

use std::path::PathBuf;

use image::{DynamicImage, ImageBuffer, Rgb, RgbImage};
use picos_core::edit::{Filter, Op, apply};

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
    let result = apply(image, ops).unwrap();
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
    let worst = channels(&result)
        .zip(channels(&expected))
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap_or(0);
    let tolerance = u16::from(tolerance)
        * if result.color().bytes_per_pixel() > 4 {
            257
        } else {
            1
        };
    assert!(
        worst <= tolerance,
        "{name}: a channel is off by {worst}, more than {tolerance}"
    );
}

/// Every channel value, widened so 8- and 16-bit images compare alike.
fn channels(image: &DynamicImage) -> Box<dyn Iterator<Item = u16> + '_> {
    match image {
        DynamicImage::ImageRgb16(buffer) => Box::new(buffer.as_raw().iter().copied()),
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
    check("resize-16-bit", deep, &[down], RESAMPLING_TOLERANCE);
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
