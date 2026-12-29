//! The eyedropper and palettes (DESIGN.md §6.10, "Eyedropper and
//! palette"). A pick reads the pixel from the decoded image behind the
//! loupe's tiles (`TileCache`), so the loupe and the picks share one
//! decode; a palette is made from a small proxy of the image as shown,
//! kept while the sheet changes its count; and a palette's strip is
//! written as a PNG. Screen picks go through the capture overlays
//! (`capture.rs`, `Purpose::PickColor`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use image::{DynamicImage, RgbaImage};
use picos_core::color::{self, Color, MAX_SWATCHES, MIN_SWATCHES, Swatch, ToSrgb};
use picos_core::export::{self, Embedded, ExportFormat, ExportOptions};
use picos_core::tiles::Pyramid;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::grants::PathGrants;
use crate::registry::Registry;
use crate::tiles::TileCache;

/// A picked color in the forms the color card shows and copies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedColor {
    /// 8-bit sRGB with straight alpha.
    pub rgba: [u8; 4],
    /// `#RRGGBB`, or `#RRGGBBAA` when not opaque.
    pub hex: String,
    /// `rgb(r, g, b)` or `rgba(r, g, b, a)`.
    pub rgb: String,
    /// `hsl(h, s%, l%)` or `hsla(h, s%, l%, a)`.
    pub hsl: String,
}

impl From<Color> for PickedColor {
    fn from(color: Color) -> Self {
        Self {
            rgba: color.rgba(),
            hex: color.hex(),
            rgb: color.rgb(),
            hsl: color.hsl(),
        }
    }
}

/// One color of a palette, as the sheet shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteSwatch {
    pub rgb: [u8; 3],
    /// `#RRGGBB`.
    pub hex: String,
    /// The share of the image's pixels it stands for, 0 to 1, counting
    /// only pixels that are not fully transparent.
    pub share: f64,
}

impl From<Swatch> for PaletteSwatch {
    fn from(swatch: Swatch) -> Self {
        Self {
            rgb: swatch.color,
            hex: Color::opaque(swatch.color).hex(),
            share: swatch.share,
        }
    }
}

/// The proxy of the image last asked for a palette, so another count reads
/// nothing again.
#[derive(Default)]
pub struct Palettes(Mutex<Option<(u64, Arc<RgbaImage>)>>);

impl Palettes {
    /// The proxy of image `id`, made with `make` the first time.
    fn proxy(
        &self,
        id: u64,
        make: impl FnOnce() -> Result<RgbaImage, CommandError>,
    ) -> Result<Arc<RgbaImage>, CommandError> {
        // Held while making, so requests for the same image share one.
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((kept, proxy)) = slot.as_ref()
            && *kept == id
        {
            return Ok(Arc::clone(proxy));
        }
        let proxy = Arc::new(make()?);
        *slot = Some((id, Arc::clone(&proxy)));
        Ok(proxy)
    }
}

/// The color of pixel (`x`, `y`) of the image `id` as it shows (its edits
/// applied), in sRGB as the viewer shows it; `None` outside the image.
#[tauri::command]
pub async fn color_sample<R: Runtime>(
    id: u64,
    x: u32,
    y: u32,
    app: AppHandle<R>,
) -> Result<Option<PickedColor>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        pick(
            &app.state::<Registry>(),
            &app.state::<Edits>(),
            &app.state::<TileCache>(),
            id,
            (x, y),
        )
    })
    .await?
}

/// Reads the pixel from the image the loupe's tiles are cut from, decoding
/// it as the tile route does when the loupe has not yet.
fn pick(
    registry: &Registry,
    edits: &Edits,
    tiles: &TileCache,
    id: u64,
    (x, y): (u32, u32),
) -> Result<Option<PickedColor>, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let pyramid = tiles.pyramid(id, || edits.decode(&entry).map(Pyramid::new))?;
    let to_srgb = ToSrgb::new(pyramid.icc_profile());
    Ok(color::sample(&pyramid.full(), &to_srgb, x, y).map(PickedColor::from))
}

/// The image `id` as it shows reduced to `count` colors (5 to 12) by
/// median cut, most-covering first. Fewer when the image has fewer colors.
#[tauri::command]
pub async fn color_palette<R: Runtime>(
    id: u64,
    count: usize,
    app: AppHandle<R>,
) -> Result<Vec<PaletteSwatch>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        palette(
            &app.state::<Registry>(),
            &app.state::<Edits>(),
            &app.state::<Palettes>(),
            id,
            count,
        )
    })
    .await?
}

fn palette(
    registry: &Registry,
    edits: &Edits,
    palettes: &Palettes,
    id: u64,
    count: usize,
) -> Result<Vec<PaletteSwatch>, CommandError> {
    let proxy = palettes.proxy(id, || {
        let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
        let decoded = edits.decode(&entry)?;
        Ok(color::palette_proxy(
            &decoded.image,
            decoded.icc_profile.as_deref(),
        )?)
    })?;
    let count = count.clamp(MIN_SWATCHES, MAX_SWATCHES);
    Ok(color::median_cut(&proxy, count)
        .into_iter()
        .map(PaletteSwatch::from)
        .collect())
}

/// Writes `colors` side by side as a PNG strip to `path`, each a square
/// of `color::STRIP_SWATCH` pixels.
#[tauri::command]
pub async fn color_export_strip(
    colors: Vec<[u8; 3]>,
    path: PathBuf,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    grants.take_write(&path)?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || write_strip(&colors, &path)).await??;
    grants.grant_read_file(&written);
    Ok(())
}

fn write_strip(colors: &[[u8; 3]], path: &Path) -> Result<(), CommandError> {
    let strip = DynamicImage::ImageRgb8(color::strip(colors)?);
    let options = ExportOptions {
        format: ExportFormat::Png,
        quality: 100,
        keep_metadata: false,
    };
    let bytes = export::encode(&strip, None, &Embedded::default(), options)?;
    crate::export::write_image_file(path, &bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use image::{Rgb, RgbImage};
    use picos_core::edit::Op;

    use super::*;

    /// A registry holding a 4 × 2 PNG written to `dir`, and its ID.
    fn opened(dir: &Path) -> (Registry, u64) {
        let path = dir.join("wide.png");
        RgbImage::from_fn(4, 2, |x, y| Rgb([x as u8 * 60, y as u8 * 100, 0]))
            .save(&path)
            .unwrap();
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None, None);
        (registry, id)
    }

    #[test]
    fn picks_read_the_image_as_shown_and_share_the_loupes_decode() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        let tiles = TileCache::default();

        let picked = pick(&registry, &edits, &tiles, id, (3, 0))
            .unwrap()
            .unwrap();
        assert_eq!(picked.rgba, [180, 0, 0, 255]);
        assert_eq!(
            (picked.hex.as_str(), picked.rgb.as_str()),
            ("#B40000", "rgb(180, 0, 0)")
        );
        assert_eq!(pick(&registry, &edits, &tiles, id, (4, 0)).unwrap(), None);

        // Turned clockwise, the top right pixel is now at the bottom right.
        let source = registry.get(id).unwrap();
        let turned = registry.register_edit(&source, Arc::new([Op::Rotate90 { turns: 1 }]), (2, 4));
        let picked = pick(&registry, &edits, &tiles, turned, (1, 3))
            .unwrap()
            .unwrap();
        assert_eq!(picked.rgba, [180, 0, 0, 255]);
        // The tiles of the turned image need no second decode.
        tiles.pyramid(turned, || panic!("decoded again")).unwrap();
        assert!(pick(&registry, &edits, &tiles, 999, (0, 0)).is_err());
    }

    #[test]
    fn a_palette_keeps_its_proxy_for_other_counts() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let edits = Edits::default();
        let palettes = Palettes::default();

        // Eight distinct colors; the count is held to 5 to 12.
        let five = palette(&registry, &edits, &palettes, id, 1).unwrap();
        assert_eq!(five.len(), 5);
        let all = palette(&registry, &edits, &palettes, id, 12).unwrap();
        assert_eq!(all.len(), 8);
        assert!(all.iter().all(|swatch| swatch.share == 0.125));
        assert_eq!(all[0].hex, "#000000");

        let made = Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Ok(RgbaImage::new(1, 1))
        };
        palettes.proxy(id, make).unwrap();
        assert_eq!(made.get(), 0, "the proxy of the same image is kept");
        palettes.proxy(id + 1, make).unwrap();
        assert_eq!(made.get(), 1);
    }

    #[test]
    fn strips_are_written_as_pngs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo-palette.png");
        write_strip(&[[255, 0, 0], [0, 0, 255]], &path).unwrap();
        let strip = image::open(&path).unwrap().to_rgb8();
        assert_eq!(
            strip.dimensions(),
            (2 * color::STRIP_SWATCH, color::STRIP_SWATCH)
        );
        assert_eq!(strip.get_pixel(color::STRIP_SWATCH, 0), &Rgb([0, 0, 255]));
        assert!(write_strip(&[], &path).is_err());
    }
}
