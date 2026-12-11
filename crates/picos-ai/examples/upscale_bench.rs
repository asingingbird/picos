//! Times AI upscale (DESIGN.md §6.8) on images, for docs/perf/p5.md, and
//! reports which execution providers the ONNX Runtime library offers.
//!
//! ```text
//! cargo run --release -p picos-ai --example upscale_bench -- \
//!     [--models DIR] [--runtime FILE] [--model fast|quality|both] [--scale 2|4|8] \
//!     [--cpu] [--threads N] [--tile N] [--runs N] [--out DIR] IMAGE...
//! ```
//!
//! `--models` (else `PICOS_UPSCALE_MODELS`) is a folder holding
//! `realesr-general-x4v3.onnx` and `RealESRGAN_x4plus.onnx`; `--runtime`
//! (else `PICOS_ORT_LIBRARY`) the ONNX Runtime library. `--cpu` skips
//! DirectML and Core ML. Each image is upscaled `--runs` times (default 1)
//! after the model loads, and every run's time is printed; with `--out` the
//! last result is written there as PNG.

use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ort::ep::{self, ExecutionProvider};
use picos_ai::upscale::{Scale, TILING, Tiling, UpscaleModel, UpscaleOptions, Upscaler};

struct Args {
    models: PathBuf,
    runtime: PathBuf,
    which: Vec<UpscaleModel>,
    scale: Scale,
    options: UpscaleOptions,
    runs: usize,
    out: Option<PathBuf>,
    images: Vec<PathBuf>,
}

fn args() -> Result<Args, String> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let (mut models, mut runtime) = (env("PICOS_UPSCALE_MODELS"), env("PICOS_ORT_LIBRARY"));
    let mut which = UpscaleModel::ALL.to_vec();
    let (mut scale, mut runs, mut out) = (Scale::X4, 1, None);
    let mut options = UpscaleOptions::default();
    let mut images = Vec::new();
    let mut list = std::env::args_os().skip(1);
    while let Some(arg) = list.next() {
        let mut value = || {
            list.next()
                .ok_or_else(|| format!("{} needs a value", arg.to_string_lossy()))
        };
        let number = |text: std::ffi::OsString| {
            text.to_string_lossy()
                .parse::<u32>()
                .map_err(|error| error.to_string())
        };
        match arg.to_str() {
            Some("--models") => models = Some(value()?.into()),
            Some("--runtime") => runtime = Some(value()?.into()),
            Some("--model") => {
                which = match value()?.to_str() {
                    Some("fast") => vec![UpscaleModel::Fast],
                    Some("quality") => vec![UpscaleModel::Quality],
                    Some("both") => UpscaleModel::ALL.to_vec(),
                    _ => return Err("--model is fast, quality or both".into()),
                }
            }
            Some("--scale") => {
                scale = Scale::from_factor(number(value()?)?).ok_or("--scale is 2, 4 or 8")?;
            }
            Some("--cpu") => options.accelerate = false,
            Some("--threads") => options.threads = number(value()?)? as usize,
            Some("--tile") => {
                options.tiling = Tiling {
                    tile: number(value()?)?,
                    ..TILING
                }
            }
            Some("--runs") => runs = number(value()?)? as usize,
            Some("--out") => out = Some(value()?.into()),
            _ => images.push(PathBuf::from(arg)),
        }
    }
    Ok(Args {
        models: models.ok_or("--models or PICOS_UPSCALE_MODELS is needed")?,
        runtime: runtime.ok_or("--runtime or PICOS_ORT_LIBRARY is needed")?,
        which,
        scale,
        options,
        runs,
        out,
        images,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = args()?;
    picos_ai::runtime::load(&args.runtime)?;
    println!(
        "providers in this library: DirectML {}, Core ML {}",
        ep::DirectML::is_available()?,
        ep::CoreML::is_available()?
    );
    let images = args
        .images
        .iter()
        .map(|path| Ok((path, image::open(path)?)))
        .collect::<Result<Vec<_>, image::ImageError>>()?;
    for model in &args.which {
        let started = Instant::now();
        let upscaler = Upscaler::new(&args.models.join(model.file_name()), &args.options)?;
        println!(
            "{model:?} on {:?}, loaded in {:.2} s",
            upscaler.provider(),
            started.elapsed().as_secs_f64()
        );
        for (path, image) in &images {
            let mut result = None;
            for _ in 0..args.runs {
                let started = Instant::now();
                let mut tiles = 0;
                let upscaled = upscaler.upscale(
                    image,
                    args.scale,
                    |progress| tiles = progress.total,
                    &AtomicBool::new(false),
                )?;
                println!(
                    "  {} ({} × {}, {tiles} tiles): {:.2} s",
                    path.display(),
                    image.width(),
                    image.height(),
                    started.elapsed().as_secs_f64()
                );
                result = Some(upscaled);
            }
            if let (Some(out), Some(result)) = (&args.out, result) {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let name = format!("{stem}-{model:?}-{}x.png", args.scale.factor());
                result.save(out.join(name))?;
            }
        }
    }
    Ok(())
}
