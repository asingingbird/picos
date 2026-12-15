//! AI upscale (DESIGN.md §6.8): Real-ESRGAN, converted to ONNX
//! (`tool/upscale/convert.py`), run on ONNX Runtime in overlapping tiles.
//!
//! Both models enlarge 4×; 2× is their result downscaled as Resize does it
//! (Lanczos3), tile by tile, so the 4× image is never held whole, and 8× is
//! the 4× model run again on the 2× result. The RGB goes through the model;
//! transparency is enlarged with Lanczos3 alone, since the models were
//! trained on opaque photos. [`Upscaler::upscale`] reports progress after
//! every tile and stops between tiles, or within one, once cancelled.

mod tiles;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use image::{DynamicImage, GenericImageView, ImageBuffer, Luma};
use ort::ep;
use ort::session::{RunOptions, Session};
use ort::value::TensorRef;
use picos_core::edit::{self, Filter, MAX_PIXELS, MAX_SIDE, Op};
use serde::{Deserialize, Serialize};

use crate::models::{REALESR_GENERAL_X4V3, REALESRGAN_X4PLUS};
use crate::runtime;

pub use tiles::{Progress, Tiling};

/// How much both models enlarge.
pub const MODEL_SCALE: u32 = 4;

/// The tiles the model runs on: 256 pixels square, overlapping by 32, with
/// the fade across the middle 16 so a tile's outer 8 pixels never show.
pub const TILING: Tiling = Tiling {
    tile: 256,
    overlap: 32,
    ramp: 16,
};

/// The two models picos offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpscaleModel {
    /// `realesr-general-x4v3`: small (4.9 MB) and fast, the default.
    Fast,
    /// `RealESRGAN_x4plus`: larger (67 MB) and slower, with finer detail.
    Quality,
}

impl UpscaleModel {
    pub const ALL: [UpscaleModel; 2] = [UpscaleModel::Fast, UpscaleModel::Quality];

    /// The artifact on the model mirror that holds it.
    pub fn artifact(self) -> &'static str {
        match self {
            UpscaleModel::Fast => REALESR_GENERAL_X4V3,
            UpscaleModel::Quality => REALESRGAN_X4PLUS,
        }
    }

    /// The ONNX file's name in that artifact.
    pub fn file_name(self) -> &'static str {
        match self {
            UpscaleModel::Fast => "realesr-general-x4v3.onnx",
            UpscaleModel::Quality => "RealESRGAN_x4plus.onnx",
        }
    }
}

/// How much to enlarge. The UI sends it as the factor, 2, 4 or 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "u32")]
pub enum Scale {
    X2,
    X4,
    X8,
}

impl TryFrom<u32> for Scale {
    type Error = String;

    fn try_from(factor: u32) -> Result<Self, String> {
        Scale::from_factor(factor)
            .ok_or_else(|| format!("picos upscales 2×, 4× or 8×, not {factor}×"))
    }
}

impl Scale {
    /// The scale that enlarges `factor` times, if picos offers it.
    pub fn from_factor(factor: u32) -> Option<Self> {
        match factor {
            2 => Some(Scale::X2),
            4 => Some(Scale::X4),
            8 => Some(Scale::X8),
            _ => None,
        }
    }

    pub fn factor(self) -> u32 {
        match self {
            Scale::X2 => 2,
            Scale::X4 => 4,
            Scale::X8 => 8,
        }
    }

    /// The model passes that make this scale, each enlarging the last one's
    /// result by its factor, 2 or 4. 8× is 2× and then 4×: its second pass
    /// runs on 4 times the source's tiles, where 4× first would make it 16.
    pub(crate) fn passes(self) -> &'static [u32] {
        match self {
            Scale::X2 => &[2],
            Scale::X4 => &[4],
            Scale::X8 => &[2, 4],
        }
    }
}

/// The size a `width` × `height` image becomes at `scale`, unless that is
/// larger than any edit may make an image (DESIGN.md §6.3): a side over
/// 65,535 pixels, or more than 2²⁸ pixels in all.
pub fn output_size((width, height): (u32, u32), scale: Scale) -> Option<(u32, u32)> {
    let factor = scale.factor();
    let (width, height) = (width.checked_mul(factor)?, height.checked_mul(factor)?);
    let fits = (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_PIXELS;
    fits.then_some((width, height))
}

/// Where a model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    Cpu,
    /// DirectML, on the GPU, on Windows.
    DirectMl,
    /// Core ML, on the GPU or Neural Engine, on macOS.
    CoreMl,
}

/// How an [`Upscaler`] runs its model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpscaleOptions {
    /// The threads one tile may use on the CPU; 0 for
    /// [`crate::ocr::default_threads`].
    pub threads: usize,
    /// Whether to try DirectML (Windows) or Core ML (macOS) before the CPU.
    pub accelerate: bool,
    pub tiling: Tiling,
}

impl Default for UpscaleOptions {
    fn default() -> Self {
        Self {
            threads: 0,
            accelerate: true,
            tiling: TILING,
        }
    }
}

/// Why upscaling failed.
#[derive(Debug, thiserror::Error)]
pub enum UpscaleError {
    /// [`crate::runtime::load`] has not succeeded yet.
    #[error("ONNX Runtime is not loaded")]
    RuntimeNotLoaded,
    #[error("could not load the upscale model {}: {source}", path.display())]
    Model {
        path: PathBuf,
        #[source]
        source: ort::Error,
    },
    #[error("the upscale model failed: {0}")]
    Inference(#[source] ort::Error),
    /// The model gave a tile of the wrong size.
    #[error("the upscale model gave {values} values for a tile")]
    Output { values: usize },
    /// The result would be larger than picos makes images.
    #[error("a {width} × {height} image is too large to upscale that much")]
    TooLarge { width: u32, height: u32 },
    #[error(transparent)]
    Resize(#[from] picos_core::Error),
    #[error("upscaling was cancelled")]
    Cancelled,
}

/// One model, with its ONNX Runtime session created once and reused. One
/// image is upscaled at a time; calls from several threads wait their turn.
pub struct Upscaler {
    session: Mutex<Session>,
    provider: Provider,
    tiling: Tiling,
}

/// How often a running tile checks whether it was cancelled.
const CANCEL_POLL: Duration = Duration::from_millis(20);

impl Upscaler {
    /// Loads the model at `path`. With [`UpscaleOptions::accelerate`] it
    /// tries DirectML on Windows and Core ML on macOS first, and runs on
    /// the CPU when the library lacks that provider or it refuses the
    /// model. [`crate::runtime::load`] must have succeeded first.
    pub fn new(path: &Path, options: &UpscaleOptions) -> Result<Self, UpscaleError> {
        let environment = runtime::environment().ok_or(UpscaleError::RuntimeNotLoaded)?;
        let threads = if options.threads == 0 {
            crate::ocr::default_threads()
        } else {
            options.threads
        };
        let tile = i64::from(options.tiling.tile);
        // Every tile has the same shape, so providers that compile the
        // model for one shape can.
        let builder = || -> ort::Result<_> {
            Ok(Session::builder(&environment)?
                .with_dimension_override("height", tile)?
                .with_dimension_override("width", tile)?)
        };
        let model_error = |source| UpscaleError::Model {
            path: path.to_path_buf(),
            source,
        };
        if options.accelerate
            && let Some((session, provider)) = accelerated(builder, path)
        {
            return Ok(Self {
                session: Mutex::new(session),
                provider,
                tiling: options.tiling,
            });
        }
        let session = builder()
            .and_then(|builder| {
                builder
                    .with_execution_providers([ep::CPU::default().build()])?
                    .with_intra_threads(threads)?
                    .with_intra_op_spinning(false)?
                    .with_inter_op_spinning(false)?
                    .commit_from_file(path)
            })
            .map_err(model_error)?;
        Ok(Self {
            session: Mutex::new(session),
            provider: Provider::Cpu,
            tiling: options.tiling,
        })
    }

    /// Where the model runs.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// `image` enlarged by `scale`: RGB or RGBA as it is, 8-bit when its
    /// channels are and 16-bit otherwise (gray images come out RGB).
    /// `progress` hears how many tiles are done, of every pass together;
    /// setting `cancel` stops it with [`UpscaleError::Cancelled`] within a
    /// few milliseconds.
    pub fn upscale(
        &self,
        image: &DynamicImage,
        scale: Scale,
        mut progress: impl FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<DynamicImage, UpscaleError> {
        let (width, height) = image.dimensions();
        let size =
            output_size((width, height), scale).ok_or(UpscaleError::TooLarge { width, height })?;
        if cancel.load(Ordering::Relaxed) {
            return Err(UpscaleError::Cancelled);
        }
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let options = RunOptions::new().map_err(UpscaleError::Inference)?;
        let tile = self.tiling.tile as usize;
        let finished = AtomicBool::new(false);
        let rgb = std::thread::scope(|scope| {
            // ONNX Runtime stops a run between operators once told to, so a
            // cancel need not wait for a tile, which can take seconds.
            scope.spawn(|| {
                while !finished.load(Ordering::Acquire) {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = options.terminate();
                        return;
                    }
                    std::thread::sleep(CANCEL_POLL);
                }
            });
            // Ensure the cancel-watcher always exits even if inference or
            // `progress` panics, preventing a `thread::scope` deadlock.
            struct FinishGuard<'a>(&'a AtomicBool);
            impl Drop for FinishGuard<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Release);
                }
            }
            let _finish = FinishGuard(&finished);
            let mut infer = |input: &[f32]| -> Result<Vec<f32>, UpscaleError> {
                let tensor = TensorRef::from_array_view(([1, 3, tile, tile], input))
                    .map_err(UpscaleError::Inference)?;
                let outputs = session
                    .run_with_options(ort::inputs![tensor], &options)
                    .map_err(|error| match cancel.load(Ordering::Relaxed) {
                        true => UpscaleError::Cancelled,
                        false => UpscaleError::Inference(error),
                    })?;
                let (_, values) = outputs[0]
                    .try_extract_tensor::<f32>()
                    .map_err(UpscaleError::Inference)?;
                Ok(values.to_vec())
            };
            tiles::upscale_rgb(image, scale, self.tiling, &mut infer, &mut progress, cancel)
        })?;
        if cancel.load(Ordering::Relaxed) {
            return Err(UpscaleError::Cancelled);
        }
        if !image.color().has_alpha() {
            return Ok(rgb);
        }
        with_alpha(rgb, image, size)
    }
}

/// A session on DirectML (Windows) or Core ML (macOS), if the library has
/// that provider and it takes the model.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_variables))]
fn accelerated(
    builder: impl Fn() -> ort::Result<ort::session::builder::SessionBuilder>,
    path: &Path,
) -> Option<(Session, Provider)> {
    #[cfg(windows)]
    {
        use ort::ep::ExecutionProvider;
        if ep::DirectML::is_available().unwrap_or(false) {
            // DirectML runs one operator at a time and plans no memory
            // patterns (ONNX Runtime's DirectML documentation).
            let session = builder().and_then(|builder| {
                builder
                    .with_memory_pattern(false)?
                    .with_parallel_execution(false)?
                    .with_execution_providers([ep::DirectML::default().build().error_on_failure()])?
                    .commit_from_file(path)
            });
            if let Ok(session) = session {
                return Some((session, Provider::DirectMl));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        use ort::ep::ExecutionProvider;
        use ort::ep::coreml::{ComputeUnits, ModelFormat};
        if ep::CoreML::is_available().unwrap_or(false) {
            let coreml = ep::CoreML::default()
                .with_model_format(ModelFormat::MLProgram)
                .with_compute_units(ComputeUnits::All)
                .with_static_input_shapes(true);
            let session = builder().and_then(|builder| {
                builder
                    .with_execution_providers([coreml.build().error_on_failure()])?
                    .commit_from_file(path)
            });
            if let Ok(session) = session {
                return Some((session, Provider::CoreMl));
            }
        }
    }
    None
}

/// `rgb` with the alpha of `image` enlarged to `size` by Lanczos3.
fn with_alpha(
    rgb: DynamicImage,
    image: &DynamicImage,
    size: (u32, u32),
) -> Result<DynamicImage, UpscaleError> {
    let (width, height) = image.dimensions();
    let resize = [Op::Resize {
        width: size.0,
        height: size.1,
        filter: Filter::Lanczos3,
    }];
    Ok(match rgb {
        DynamicImage::ImageRgb8(rgb) => {
            let alpha =
                ImageBuffer::from_fn(width, height, |x, y| Luma([image.get_pixel(x, y)[3]]));
            let alpha = edit::apply(DynamicImage::ImageLuma8(alpha), &resize)?.into_luma8();
            DynamicImage::ImageRgba8(ImageBuffer::from_fn(size.0, size.1, |x, y| {
                let [r, g, b] = rgb.get_pixel(x, y).0;
                image::Rgba([r, g, b, alpha.get_pixel(x, y)[0]])
            }))
        }
        rgb => {
            let rgb = rgb.into_rgb16();
            let source = image.to_rgba16();
            let alpha =
                ImageBuffer::from_fn(width, height, |x, y| Luma([source.get_pixel(x, y)[3]]));
            drop(source);
            let alpha = edit::apply(DynamicImage::ImageLuma16(alpha), &resize)?.into_luma16();
            DynamicImage::ImageRgba16(ImageBuffer::from_fn(size.0, size.1, |x, y| {
                let [r, g, b] = rgb.get_pixel(x, y).0;
                image::Rgba([r, g, b, alpha.get_pixel(x, y)[0]])
            }))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_size_refuses_what_resize_refuses() {
        assert_eq!(output_size((1000, 750), Scale::X4), Some((4000, 3000)));
        assert_eq!(output_size((1, 1), Scale::X2), Some((2, 2)));
        // A side over 65,535 pixels.
        assert_eq!(output_size((16_384, 10), Scale::X4), None);
        assert_eq!(output_size((16_383, 10), Scale::X4), Some((65_532, 40)));
        // More than 2²⁸ pixels: 4,097 × 4,096 × 16.
        assert_eq!(output_size((4_097, 4_096), Scale::X4), None);
        assert_eq!(
            output_size((4_096, 4_096), Scale::X4),
            Some((16_384, 16_384))
        );
        assert_eq!(output_size((u32::MAX, 1), Scale::X2), None);
        // 8×, within the same limits, refuses sources 4× still takes.
        assert_eq!(output_size((1000, 750), Scale::X8), Some((8000, 6000)));
        assert_eq!(output_size((8_192, 10), Scale::X8), None);
        assert_eq!(output_size((8_191, 10), Scale::X8), Some((65_528, 80)));
        // 2,049 × 2,048 × 64 is more than 2²⁸ pixels.
        assert_eq!(output_size((2_049, 2_048), Scale::X8), None);
        assert_eq!(
            output_size((2_048, 2_048), Scale::X8),
            Some((16_384, 16_384))
        );
        assert_eq!(output_size((2_049, 2_048), Scale::X4), Some((8_196, 8_192)));
    }

    /// The UI sends the factor; picos takes 2, 4 and 8, and names them when
    /// it refuses another.
    #[test]
    fn scales_parse_from_their_factor() {
        for scale in [Scale::X2, Scale::X4, Scale::X8] {
            let parsed: Scale = serde_json::from_str(&scale.factor().to_string()).unwrap();
            assert_eq!(parsed, scale);
        }
        let error = serde_json::from_str::<Scale>("16").unwrap_err().to_string();
        assert!(error.contains("2×, 4× or 8×, not 16×"), "{error}");
        assert_eq!(
            Scale::try_from(3),
            Err("picos upscales 2×, 4× or 8×, not 3×".into())
        );
    }

    #[test]
    fn transparency_is_enlarged_beside_the_rgb() {
        let image = DynamicImage::ImageRgba8(ImageBuffer::from_fn(6, 4, |x, _| {
            image::Rgba([10, 20, 30, if x < 3 { 0 } else { 255 }])
        }));
        let rgb = DynamicImage::ImageRgb8(ImageBuffer::from_pixel(24, 16, image::Rgb([1, 2, 3])));
        let DynamicImage::ImageRgba8(result) = with_alpha(rgb, &image, (24, 16)).unwrap() else {
            panic!("not RGBA");
        };
        assert_eq!(result.get_pixel(0, 0).0, [1, 2, 3, 0]);
        assert_eq!(result.get_pixel(23, 15).0, [1, 2, 3, 255]);
    }
}
