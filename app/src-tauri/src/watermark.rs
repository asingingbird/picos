//! Image watermarks (DESIGN.md §6.10, "Watermark"): the image the user
//! chooses is read once and kept in memory by `picos_core::watermark`, and
//! the operation names it by key, so the preview and the export draw the
//! same pixels whatever happens to the file afterward.

use std::path::PathBuf;

use serde::Serialize;

use crate::commands::CommandError;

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
pub async fn watermark_image(path: PathBuf) -> Result<WatermarkImage, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let key = picos_core::watermark::load_image(&path)?;
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        Ok(WatermarkImage { key, name })
    })
    .await?
}
