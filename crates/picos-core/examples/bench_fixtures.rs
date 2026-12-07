//! Generates the image set used by the P0 measurements (docs/perf/p0.md):
//! 24 photo-sized JPEGs (6000 × 4000, quality 90) and one 6000 × 4000 TIFF.
//!
//! ```sh
//! bun run bench:fixtures bench-fixtures
//! ```
//!
//! The content is synthetic but photo-like: smooth gradients, texture, and
//! noise, so JPEG sizes and decode times resemble real camera files.

use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, Rgb, RgbImage};
use rayon::prelude::*;

const WIDTH: u32 = 6000;
const HEIGHT: u32 = 4000;
const JPEG_COUNT: u32 = 24;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "bench-fixtures".into()),
    );
    std::fs::create_dir_all(&out)?;

    (0..JPEG_COUNT)
        .into_par_iter()
        .try_for_each(|index| {
            let path = out.join(format!("photo_{:02}.jpg", index + 1));
            let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
            synthetic(index).write_with_encoder(JpegEncoder::new_with_quality(file, 90))?;
            println!("wrote {}", path.display());
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })
        .map_err(|error| error.to_string())?;

    let tiff = out.join("scan.tiff");
    synthetic(JPEG_COUNT).save_with_format(&tiff, ImageFormat::Tiff)?;
    println!("wrote {}", tiff.display());
    Ok(())
}

/// Deterministic photo-like content; `seed` varies the palette and pattern.
fn synthetic(seed: u32) -> RgbImage {
    let hue = seed as f32 * 0.7;
    let mut state = 0x9E37_79B9_u32.wrapping_mul(seed + 1);
    RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
        // xorshift32: cheap, reproducible noise
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let noise = (state % 25) as f32 - 12.0;

        let (u, v) = (x as f32 / WIDTH as f32, y as f32 / HEIGHT as f32);
        let texture = ((u * 40.0 + hue).sin() * (v * 27.0).cos()) * 30.0;
        let channel = |phase: f32| {
            let base = 128.0 + 90.0 * ((u * 3.0 + v * 2.0 + hue + phase).sin());
            (base + texture + noise).clamp(0.0, 255.0) as u8
        };
        Rgb([channel(0.0), channel(2.1), channel(4.2)])
    })
}
