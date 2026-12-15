//! Watermarks (DESIGN.md §6.10, "Watermark"): the image the user chooses
//! is read once and kept in memory by `picos_core::watermark`, and the
//! operation names it by key, so the preview and the export draw the same
//! pixels whatever happens to the file afterward. The tool asks where a
//! mark lands, as Rust lays out its text, to find it under the pointer.

use std::path::PathBuf;

use picos_core::edit::Area;
use picos_core::watermark::Watermark;
use serde::Serialize;
use tauri::State;

use crate::commands::CommandError;
use crate::grants::PathGrants;

/// An image chosen as a watermark, as `Mark::Image` names it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkImage {
    pub key: String,
    /// The file's name, which the history shows.
    pub name: String,
}

/// Reads the image at `path` to use as a watermark.
#[tauri::command]
pub async fn watermark_image(
    path: PathBuf,
    grants: State<'_, PathGrants>,
) -> Result<WatermarkImage, CommandError> {
    grants.require_read(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let key = picos_core::watermark::load_image(&path)?;
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        Ok(WatermarkImage { key, name })
    })
    .await?
}

/// Where `watermark` draws its mark on a `width` × `height` image, as
/// fractions of it; `None` when tiled. Text is laid out on a worker
/// thread, since the first text needing a system font lists them all.
#[tauri::command]
pub async fn watermark_area(
    watermark: Watermark,
    width: u32,
    height: u32,
) -> Result<Option<Area>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(picos_core::watermark::area(&watermark, (width, height))?)
    })
    .await?
}

/// Pre-renders just the mark of `watermark` into a small transparent PNG stamp
/// for silky 60 fps interactive dragging in lockstep with its box.
#[tauri::command]
pub async fn watermark_stamp(
    watermark: Watermark,
    width: u32,
    height: u32,
) -> Result<picos_core::watermark::Stamp, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(picos_core::watermark::preview_stamp(
            &watermark,
            (width, height),
        )?)
    })
    .await?
}

/// Lists Inter and readable installed system font families for text tools.
#[tauri::command]
pub async fn list_fonts() -> Result<Vec<String>, CommandError> {
    tauri::async_runtime::spawn_blocking(picos_core::annotate::font_families)
        .await
        .map_err(Into::into)
}
