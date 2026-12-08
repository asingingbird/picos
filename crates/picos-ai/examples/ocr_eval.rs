//! Reads images with picos's OCR and writes what it found, for comparing it
//! with buddy's engine on buddy's evaluation set (DESIGN.md §6.9).
//!
//! ```text
//! cargo run --release -p picos-ai --example ocr_eval -- \
//!     [--models DIR] [--runtime FILE] [--layout FILE | --no-layout] [--no-korean] \
//!     [--threads N] [--runs N] [--out DIR] IMAGE...
//! ```
//!
//! `--models` (else `PICOS_OCR_MODELS`) is a folder holding the mirror's file
//! names: `ppocrv6_det.onnx`, `ppocrv6_rec.onnx`, `ppocrv6_dict.txt`, and the
//! Korean recognizer (`korean_rec.onnx`, `korean_dict.txt`), used when both
//! are there. `--layout` (else `PICOS_OCR_LAYOUT`, else `layout_cdla.onnx` in
//! the models folder when it is there) is the layout model. `--runtime` (else
//! `PICOS_ORT_LIBRARY`) is the ONNX Runtime library.
//!
//! Each image is read once to warm up, then `--runs` times (default 1); the
//! last run is reported, decoding included, as buddy's `bench.dart` reports
//! it. With `--out` each image's result is written to
//! `<out>/<image file name>.lines.json`, the layout buddy's
//! `debug_tools/ocr/eval/score.py` scores: `ms` and `lines` (the texts in
//! reading order) as `bench.dart --dump` writes them, plus each line's
//! `confidence`, `corners` and `angle`, the `blocks` (indices into `lines`),
//! and the stage `timings` in milliseconds.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use picos_ai::ocr::{OcrDocument, OcrEngine, OcrModels, OcrOptions, OcrTimings};

struct Args {
    models: PathBuf,
    runtime: PathBuf,
    layout: Option<PathBuf>,
    korean: bool,
    threads: usize,
    runs: usize,
    out: Option<PathBuf>,
    images: Vec<PathBuf>,
}

fn args() -> Result<Args, String> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let (mut models, mut runtime, mut layout) = (
        env("PICOS_OCR_MODELS"),
        env("PICOS_ORT_LIBRARY"),
        env("PICOS_OCR_LAYOUT"),
    );
    let (mut no_layout, mut korean, mut threads, mut runs, mut out) = (false, true, 0, 1, None);
    let mut images = Vec::new();
    let mut list = std::env::args_os().skip(1);
    while let Some(arg) = list.next() {
        let mut value = || {
            list.next()
                .ok_or_else(|| format!("{} needs a value", arg.to_string_lossy()))
        };
        match arg.to_str() {
            Some("--models") => models = Some(value()?.into()),
            Some("--runtime") => runtime = Some(value()?.into()),
            Some("--layout") => layout = Some(value()?.into()),
            Some("--no-layout") => no_layout = true,
            Some("--no-korean") => korean = false,
            Some("--threads") => {
                threads = value()?
                    .to_string_lossy()
                    .parse()
                    .map_err(|e| format!("--threads: {e}"))?
            }
            Some("--runs") => {
                runs = value()?
                    .to_string_lossy()
                    .parse()
                    .map_err(|e| format!("--runs: {e}"))?
            }
            Some("--out") => out = Some(value()?.into()),
            Some(flag) if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => images.push(PathBuf::from(arg)),
        }
    }
    let models = models.ok_or("give --models or PICOS_OCR_MODELS")?;
    let runtime = runtime.ok_or("give --runtime or PICOS_ORT_LIBRARY")?;
    if images.is_empty() || runs == 0 {
        return Err("give at least one image, and --runs of at least 1".into());
    }
    let layout = if no_layout {
        None
    } else {
        layout.or_else(|| Some(models.join("layout_cdla.onnx")).filter(|p| p.is_file()))
    };
    Ok(Args {
        models,
        runtime,
        layout,
        korean,
        threads,
        runs,
        out,
        images,
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = args().map_err(|e| format!("{e}\nusage: ocr_eval [--models DIR] [--runtime FILE] [--layout FILE | --no-layout] [--no-korean] [--threads N] [--runs N] [--out DIR] IMAGE..."))?;
    if let Some(out) = &args.out {
        fs::create_dir_all(out)?;
    }
    let started = Instant::now();
    picos_ai::runtime::load(&args.runtime)?;
    let korean = |name: &str| Some(args.models.join(name)).filter(|p| args.korean && p.is_file());
    let (korean_rec, korean_dict) = match (korean("korean_rec.onnx"), korean("korean_dict.txt")) {
        (Some(rec), Some(dict)) => (Some(rec), Some(dict)),
        _ => (None, None),
    };
    let models = OcrModels {
        det: args.models.join("ppocrv6_det.onnx"),
        rec: args.models.join("ppocrv6_rec.onnx"),
        dict: args.models.join("ppocrv6_dict.txt"),
        korean_rec,
        korean_dict,
        layout: args.layout.clone(),
    };
    let threads = if args.threads == 0 {
        picos_ai::ocr::default_threads()
    } else {
        args.threads
    };
    let engine = OcrEngine::new(&models, &OcrOptions { threads })?;
    println!(
        "loaded in {} ms; {threads} threads; Korean {}; layout {}",
        started.elapsed().as_millis(),
        if models.korean_rec.is_some() {
            "on"
        } else {
            "off"
        },
        if models.layout.is_some() { "on" } else { "off" },
    );

    let cancel = AtomicBool::new(false);
    let mut total = Duration::ZERO;
    for path in &args.images {
        let mut last = None;
        // One warm-up read, then the timed ones.
        for _ in 0..=args.runs {
            let clock = Instant::now();
            let image = image::ImageReader::open(path)?
                .with_guessed_format()?
                .decode()?;
            let decode = clock.elapsed();
            let (document, timings) = engine.recognize_timed(&image, &cancel)?;
            last = Some((document, timings, decode, clock.elapsed()));
        }
        let (document, timings, decode, elapsed) = last.expect("at least one run");
        total += elapsed;
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        println!(
            "{name} {}x{}: {} ms; decode {} ms, detect {} ms, recognize {} ms ({} lines), layout {} ms",
            document.width,
            document.height,
            elapsed.as_millis(),
            decode.as_millis(),
            timings.detect.as_millis(),
            timings.recognize.as_millis(),
            timings.lines,
            timings.layout.as_millis(),
        );
        if let Some(out) = &args.out {
            write_dump(
                &out.join(format!("{name}.lines.json")),
                &document,
                &timings,
                decode,
                elapsed,
            )?;
        }
    }
    println!("{} images in {} ms", args.images.len(), total.as_millis());
    Ok(())
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}

fn write_dump(
    path: &Path,
    document: &OcrDocument,
    timings: &OcrTimings,
    decode: Duration,
    elapsed: Duration,
) -> Result<(), Box<dyn Error>> {
    let lines = &document.lines;
    let dump = serde_json::json!({
        "ms": elapsed.as_millis() as u64,
        "lines": lines.iter().map(|l| &l.text).collect::<Vec<_>>(),
        "confidence": lines.iter().map(|l| (f64::from(l.confidence) * 10_000.0).round() / 10_000.0).collect::<Vec<_>>(),
        "corners": lines.iter().map(|l| l.corners.map(|[x, y]| [(x * 10.0).round() / 10.0, (y * 10.0).round() / 10.0])).collect::<Vec<_>>(),
        "angles": lines.iter().map(|l| l.angle).collect::<Vec<_>>(),
        "blocks": document.blocks.iter().map(|b| &b.lines).collect::<Vec<_>>(),
        "width": document.width,
        "height": document.height,
        "timings": {
            "decode": ms(decode),
            "detect": ms(timings.detect),
            "recognize": ms(timings.recognize),
            "layout": ms(timings.layout),
            "lines": timings.lines,
        },
    });
    fs::write(path, serde_json::to_string(&dump)?)?;
    Ok(())
}
