//! Compares two ways of making a fitted rendition of a large JPEG:
//!
//! - full: zune-jpeg (through the image crate) decodes every pixel, then
//!   Lanczos3 resizes to the fitted size (what picos does);
//! - reduced: jpeg-decoder runs its inverse DCT at the smallest scale (1/8,
//!   1/4, or 1/2) whose size still covers the fitted size, then Lanczos3
//!   resizes to the same fitted size.
//!
//! For each target size it prints the median wall time of both paths, in
//! total and for decoding alone, over every run, and the PSNR of the
//! reduced rendition against the full one (RGB, 8-bit). Run it on the P0
//! photo set:
//!
//! ```sh
//! bun run bench:fixtures bench-fixtures   # once
//! cargo run --release -p picos-core --example jpeg_scaling -- bench-fixtures 5 7
//! ```
//!
//! Arguments: folder, number of `photo_*.jpg` files, runs per file. The
//! two paths alternate within each run so background load hits both.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use image::{DynamicImage, RgbImage};
use picos_core::render::{decode_file, fit_within, resize};

/// Fitted sizes measured: display renditions for a 1120 × 716 window at 1×
/// and 2×, a 4K screen, and a 256 px thumbnail.
const CASES: [(&str, u32, u32); 4] = [
    ("display 1120x716", 1120, 716),
    ("display 2240x1432", 2240, 1432),
    ("display 3840x2160", 3840, 2160),
    ("thumbnail 256", 256, 256),
];

type Error = Box<dyn std::error::Error>;

/// One rendition and how long it took.
struct Rendition {
    image: RgbImage,
    /// The size the JPEG was decoded at.
    decoded_at: String,
    decode: Duration,
    total: Duration,
}

#[derive(Default)]
struct Times {
    decode: Vec<Duration>,
    total: Vec<Duration>,
}

impl Times {
    fn push(&mut self, rendition: &Rendition) {
        self.decode.push(rendition.decode);
        self.total.push(rendition.total);
    }

    /// Median total and decoding time.
    fn medians(&mut self) -> (Duration, Duration) {
        (median(&mut self.total), median(&mut self.decode))
    }
}

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().unwrap_or_else(|| "bench-fixtures".into()));
    let count: usize = args.next().map_or(Ok(5), |count| count.parse())?;
    let runs: usize = args.next().map_or(Ok(7), |runs| runs.parse())?;

    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("photo_") && name.ends_with(".jpg"))
        })
        .collect();
    files.sort();
    files.truncate(count);
    if files.is_empty() {
        return Err(format!("no photo_*.jpg in {}", dir.display()).into());
    }
    // Read each file once so every timed run finds it in the OS cache.
    for file in &files {
        std::fs::read(file)?;
    }
    let (width, height) = decode_file(&files[0])?.image.into_rgb8().dimensions();
    println!(
        "{} files of {width} x {height}, {runs} runs each; median wall time, total (decoding alone):",
        files.len()
    );
    println!("| case | fitted | decoded at | full | reduced | speed-up | PSNR min / mean |");
    println!("|---|---|---|---|---|---|---|");

    for (name, max_width, max_height) in CASES {
        let mut full_times = Times::default();
        let mut reduced_times = Times::default();
        let mut psnrs = Vec::new();
        let mut decoded_at = String::new();
        for file in &files {
            for run in 0..runs {
                let reduced_first = run % 2 == 1;
                let mut reduced = None;
                if reduced_first {
                    reduced = Some(reduced_path(file, max_width, max_height)?);
                }
                let full = full_path(file, max_width, max_height)?;
                if !reduced_first {
                    reduced = Some(reduced_path(file, max_width, max_height)?);
                }
                let reduced = reduced.expect("made above");
                full_times.push(&full);
                reduced_times.push(&reduced);
                if run == 0 {
                    psnrs.push(psnr(&full.image, &reduced.image));
                    decoded_at = reduced.decoded_at;
                }
            }
        }
        let (full, full_decode) = full_times.medians();
        let (reduced, reduced_decode) = reduced_times.medians();
        let (fitted_width, fitted_height) = fit_within(width, height, max_width, max_height);
        let min = psnrs.iter().copied().fold(f64::INFINITY, f64::min);
        let mean = psnrs.iter().sum::<f64>() / psnrs.len() as f64;
        println!(
            "| {name} | {fitted_width} x {fitted_height} | {decoded_at} | {:.1} ms ({:.1}) | {:.1} ms ({:.1}) | {:.2}x | {min:.1} / {mean:.1} dB |",
            millis(full),
            millis(full_decode),
            millis(reduced),
            millis(reduced_decode),
            full.as_secs_f64() / reduced.as_secs_f64(),
        );
    }
    Ok(())
}

/// Full decode, then Lanczos3 to the fitted size.
fn full_path(path: &Path, max_width: u32, max_height: u32) -> Result<Rendition, Error> {
    let started = Instant::now();
    let image = decode_file(path)?.image;
    let decode = started.elapsed();
    let (width, height) = fit_within(image.width(), image.height(), max_width, max_height);
    let image = resize(&image, width, height)?.into_rgb8();
    Ok(Rendition {
        image,
        decoded_at: "full size".to_owned(),
        decode,
        total: started.elapsed(),
    })
}

/// Decode at the smallest covering DCT scale, then Lanczos3 to the fitted
/// size. The fixtures carry no EXIF orientation, so none is applied.
fn reduced_path(path: &Path, max_width: u32, max_height: u32) -> Result<Rendition, Error> {
    let started = Instant::now();
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(File::open(path)?));
    decoder.read_info()?;
    let info = decoder.info().ok_or("no frame header")?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let (fitted_width, fitted_height) = fit_within(width, height, max_width, max_height);
    let covering = [1, 2, 4, 8].into_iter().find_map(|eighths| {
        let scaled = |side: u32| (side * eighths).div_ceil(8);
        let size = (scaled(width), scaled(height));
        (size.0 >= fitted_width && size.1 >= fitted_height).then_some(size)
    });
    let (scaled_width, scaled_height) = covering.expect("full size always covers");
    let (scaled_width, scaled_height) =
        decoder.scale(u16::try_from(scaled_width)?, u16::try_from(scaled_height)?)?;
    let pixels = decoder.decode()?;
    let decode = started.elapsed();
    let (scaled_width, scaled_height) = (u32::from(scaled_width), u32::from(scaled_height));
    let image = RgbImage::from_raw(scaled_width, scaled_height, pixels).ok_or("not RGB")?;
    let image = resize(&DynamicImage::ImageRgb8(image), fitted_width, fitted_height)?.into_rgb8();
    let decoded_at = if scaled_width == width {
        "full size".to_owned()
    } else {
        format!(
            "1/{} ({scaled_width} x {scaled_height})",
            width / scaled_width
        )
    };
    Ok(Rendition {
        image,
        decoded_at,
        decode,
        total: started.elapsed(),
    })
}

fn median(times: &mut [Duration]) -> Duration {
    times.sort();
    times[times.len() / 2]
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Peak signal-to-noise ratio of `test` against `reference`, in dB.
fn psnr(reference: &RgbImage, test: &RgbImage) -> f64 {
    assert_eq!(reference.dimensions(), test.dimensions());
    let squared: f64 = reference
        .as_raw()
        .iter()
        .zip(test.as_raw())
        .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
        .sum();
    let mse = squared / reference.as_raw().len() as f64;
    if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0 * 255.0 / mse).log10()
    }
}
