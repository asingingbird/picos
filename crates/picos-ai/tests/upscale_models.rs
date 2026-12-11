//! AI upscale with the real models (DESIGN.md §6.8).
//!
//! The models are not in the repository, so every test is ignored by
//! default. Run them with the mirror's upscale files (or the output of
//! `tool/upscale/convert.py`) and an ONNX Runtime 1.31 library:
//!
//! ```text
//! PICOS_UPSCALE_MODELS=<folder with realesr-general-x4v3.onnx and
//!   RealESRGAN_x4plus.onnx>
//! PICOS_ORT_LIBRARY=<path to onnxruntime.dll / libonnxruntime.so.1.31.0 /
//!   libonnxruntime.1.31.0.dylib>
//! cargo test -p picos-ai --release --test upscale_models -- --ignored --nocapture
//! ```
//!
//! They print what they measure, for docs/perf/p5.md.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use image::{DynamicImage, GenericImageView, Rgb, RgbImage, Rgba, RgbaImage};
use picos_ai::upscale::{
    Scale, TILING, Tiling, UpscaleError, UpscaleModel, UpscaleOptions, Upscaler,
};

fn env_path(key: &str) -> PathBuf {
    std::env::var_os(key)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set {key}; see this file's header"))
}

fn open(model: UpscaleModel, options: &UpscaleOptions) -> Upscaler {
    static RUNTIME: LazyLock<()> = LazyLock::new(|| {
        picos_ai::runtime::load(&env_path("PICOS_ORT_LIBRARY")).expect("ONNX Runtime loads");
    });
    LazyLock::force(&RUNTIME);
    let path = env_path("PICOS_UPSCALE_MODELS").join(model.file_name());
    Upscaler::new(&path, options).expect("the model loads")
}

/// A picture with smooth gradients, hard edges and fine lines: a bright
/// disc on a gradient, crossed by thin dark lines.
fn picture(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
        let (dx, dy) = (fx - 0.5, fy - 0.45);
        if (dx * dx + dy * dy).sqrt() < 0.25 {
            Rgb([235, 200, 90])
        } else if (x + 2 * y) % 23 < 2 {
            Rgb([30, 30, 40])
        } else {
            Rgb([(40.0 + 160.0 * fx) as u8, (60.0 + 120.0 * fy) as u8, 150])
        }
    })
}

fn run(upscaler: &Upscaler, image: &DynamicImage, scale: Scale) -> DynamicImage {
    upscaler
        .upscale(image, scale, |_| {}, &AtomicBool::new(false))
        .expect("upscaling runs")
}

/// The mean and largest difference of two RGB images over the part of the
/// first that lies `border` pixels inside its edges.
fn difference(a: &RgbImage, b: &RgbImage, border: u32) -> (f64, u8) {
    let (mut sum, mut count, mut worst) = (0u64, 0u64, 0u8);
    for y in border..a.height() - border {
        for x in border..a.width() - border {
            for (p, q) in a.get_pixel(x, y).0.iter().zip(b.get_pixel(x, y).0) {
                let d = p.abs_diff(q);
                sum += u64::from(d);
                count += 1;
                worst = worst.max(d);
            }
        }
    }
    (sum as f64 / count as f64, worst)
}

/// Each model enlarges 4×, 2× and 8×, close to what Lanczos makes of the
/// same picture (it sharpens, it does not invent another picture).
#[test]
#[ignore = "needs the models; see the header"]
fn both_models_enlarge_to_the_size_asked() {
    let image = DynamicImage::ImageRgb8(picture(203, 147));
    for model in UpscaleModel::ALL {
        let upscaler = open(model, &UpscaleOptions::default());
        for scale in [Scale::X4, Scale::X2, Scale::X8] {
            let factor = scale.factor();
            let result = run(&upscaler, &image, scale).into_rgb8();
            assert_eq!(result.dimensions(), (203 * factor, 147 * factor));
            let lanczos = image
                .resize_exact(
                    203 * factor,
                    147 * factor,
                    image::imageops::FilterType::Lanczos3,
                )
                .into_rgb8();
            let (mean, _) = difference(&result, &lanczos, 0);
            println!("{model:?} {factor}×: mean difference from Lanczos {mean:.2}");
            assert!(mean < 12.0, "{model:?} {factor}×: {mean}");
        }
    }
}

/// Tiles join without seams: an image four tiles across, upscaled in tiles,
/// matches upscaling it in one tile, away from the image's own edges (which
/// one big tile pads differently). The model sees far, so the two differ a
/// little everywhere, never in steps at the tile boundaries.
#[test]
#[ignore = "needs the models; see the header"]
fn tiles_match_one_tile_without_seams() {
    let image = DynamicImage::ImageRgb8(picture(600, 300));
    let whole = Tiling {
        tile: 608,
        ..TILING
    };
    for model in UpscaleModel::ALL {
        let tiled = run(&open(model, &UpscaleOptions::default()), &image, Scale::X4).into_rgb8();
        let options = UpscaleOptions {
            tiling: whole,
            ..UpscaleOptions::default()
        };
        let one = run(&open(model, &options), &image, Scale::X4).into_rgb8();
        let (mean, worst) = difference(&tiled, &one, 4 * 32);
        println!("{model:?}: tiled against one tile: mean {mean:.3}, largest {worst}");
        assert!(
            mean < 0.5 && worst <= 24,
            "{model:?}: mean {mean}, largest {worst}"
        );
    }
}

/// Transparency comes through, enlarged beside the colors.
#[test]
#[ignore = "needs the models; see the header"]
fn transparency_survives() {
    let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(120, 80, |x, y| {
        let Rgb([r, g, b]) = *picture(120, 80).get_pixel(x, y);
        Rgba([r, g, b, if x < 60 { 0 } else { 255 }])
    }));
    let result = run(
        &open(UpscaleModel::Fast, &UpscaleOptions::default()),
        &image,
        Scale::X4,
    );
    let DynamicImage::ImageRgba8(result) = result else {
        panic!("not RGBA");
    };
    assert_eq!(result.dimensions(), (480, 320));
    assert_eq!(result.get_pixel(10, 10)[3], 0);
    assert_eq!(result.get_pixel(470, 310)[3], 255);
}

/// Cancelling stops a run within a tile rather than after it: the quality
/// model on one 256 px tile takes far longer than the time allowed here.
#[test]
#[ignore = "needs the models; see the header"]
fn cancel_stops_inside_a_tile() {
    let upscaler = Arc::new(open(UpscaleModel::Quality, &UpscaleOptions::default()));
    let image = DynamicImage::ImageRgb8(picture(256, 256));
    // How long one whole tile takes, for comparison.
    let started = Instant::now();
    run(&upscaler, &image, Scale::X4);
    let tile = started.elapsed();

    let cancel = Arc::new(AtomicBool::new(false));
    let worker = {
        let (upscaler, cancel, image) = (Arc::clone(&upscaler), Arc::clone(&cancel), image.clone());
        std::thread::spawn(move || upscaler.upscale(&image, Scale::X4, |_| {}, &cancel))
    };
    std::thread::sleep(tile / 4);
    let asked = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let result = worker.join().unwrap();
    let stopped = asked.elapsed();
    println!("one tile {tile:?}; stopped {stopped:?} after the cancel");
    assert!(matches!(result, Err(UpscaleError::Cancelled)));
    assert!(
        stopped < tile / 2 && stopped < Duration::from_secs(1),
        "{stopped:?}"
    );
}

/// The image's size and the model's speed on it, printed.
#[test]
#[ignore = "needs the models; see the header"]
fn reports_the_provider() {
    for model in UpscaleModel::ALL {
        let upscaler = open(model, &UpscaleOptions::default());
        let image = DynamicImage::ImageRgb8(picture(512, 512));
        let started = Instant::now();
        let result = run(&upscaler, &image, Scale::X4);
        println!(
            "{model:?} on {:?}: 512 × 512 to {:?} in {:.2} s",
            upscaler.provider(),
            result.dimensions(),
            started.elapsed().as_secs_f64()
        );
    }
}
