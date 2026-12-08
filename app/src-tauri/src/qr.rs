//! QR codes (DESIGN.md §6.6): reading every code in the image as shown or
//! in an image on the clipboard, and making a code as PNG or SVG, with the
//! open image as an optional logo.

use std::path::{Path, PathBuf};

use image::{DynamicImage, RgbaImage};
use picos_core::qr::{self, Content, EncodeOptions, Found, Logo};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::registry::Registry;

/// Every code in the image `id`, as it shows: its edits applied.
#[tauri::command]
pub async fn qr_scan(
    id: u64,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<Vec<Found>, CommandError> {
    let image = shown(id, &registry, &edits)?;
    Ok(tauri::async_runtime::spawn_blocking(move || qr::decode(&image)).await?)
}

/// Every code in the image on the clipboard; none when it holds no image.
#[tauri::command]
pub async fn qr_scan_clipboard<R: Runtime>(app: AppHandle<R>) -> Result<Vec<Found>, CommandError> {
    let Ok(copied) = app.clipboard().read_image() else {
        return Ok(Vec::new());
    };
    let pixels = RgbaImage::from_raw(copied.width(), copied.height(), copied.rgba().to_vec());
    let Some(pixels) = pixels else {
        return Ok(Vec::new());
    };
    let image = DynamicImage::ImageRgba8(pixels);
    Ok(tauri::async_runtime::spawn_blocking(move || qr::decode(&image)).await?)
}

/// The image `id` as the viewer shows it: upright, its edits applied.
pub(crate) fn shown(
    id: u64,
    registry: &Registry,
    edits: &Edits,
) -> Result<DynamicImage, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    Ok(edits.decode(&entry)?.image)
}

/// A logo: the image `image` (a registry ID), covering `area` of the code.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoChoice {
    pub image: u64,
    pub area: f64,
}

/// A code as the generator previews it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPreview {
    pub svg: String,
    /// Pixels across, quiet zone included.
    pub width: u32,
    /// Modules across, quiet zone excluded.
    pub modules: u32,
    /// The share of the code the logo covers, when there is one.
    pub logo_area: Option<f64>,
    /// Whether the logo covers enough to risk the code not reading everywhere.
    pub warn: bool,
}

/// The code for `content` as SVG, for the generator's preview.
#[tauri::command]
pub async fn qr_preview(
    content: Content,
    options: EncodeOptions,
    logo: Option<LogoChoice>,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<QrPreview, CommandError> {
    let logo = logo
        .map(|choice| Ok::<_, CommandError>((shown(choice.image, &registry, &edits)?, choice.area)))
        .transpose()?;
    tauri::async_runtime::spawn_blocking(move || {
        let logo = logo
            .as_ref()
            .map(|(image, area)| Logo { image, area: *area });
        let encoded = qr::encode_svg(&content, &options, logo)?;
        Ok(QrPreview {
            svg: encoded.data,
            width: encoded.width,
            modules: encoded.modules,
            logo_area: encoded.logo_area,
            warn: encoded.warn,
        })
    })
    .await?
}

/// Writes the code for `content` to `path`: SVG when its extension is
/// `.svg`, PNG otherwise.
#[tauri::command]
pub async fn qr_export(
    content: Content,
    options: EncodeOptions,
    logo: Option<LogoChoice>,
    path: PathBuf,
    registry: State<'_, Registry>,
    edits: State<'_, Edits>,
) -> Result<(), CommandError> {
    let logo = logo
        .map(|choice| Ok::<_, CommandError>((shown(choice.image, &registry, &edits)?, choice.area)))
        .transpose()?;
    tauri::async_runtime::spawn_blocking(move || {
        let logo = logo
            .as_ref()
            .map(|(image, area)| Logo { image, area: *area });
        let bytes = if is_svg(&path) {
            qr::encode_svg(&content, &options, logo)?.data.into_bytes()
        } else {
            qr::encode_png(&content, &options, logo)?.data
        };
        crate::export::write_image_file(&path, &bytes)?;
        Ok(())
    })
    .await?
}

fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

/// Puts `text` (a code's content, or part of it) on the clipboard.
#[tauri::command]
pub async fn copy_text<R: Runtime>(text: String, app: AppHandle<R>) -> Result<(), CommandError> {
    app.clipboard().write_text(text)?;
    Ok(())
}

/// Opens a scanned code's web address in the browser. Only `http` and
/// `https` are opened, whatever the code holds, so a code cannot start
/// another program through a URL scheme (DESIGN.md §8.2).
#[tauri::command]
pub fn open_scanned_url<R: Runtime>(url: String, app: AppHandle<R>) -> Result<(), CommandError> {
    if !is_web_address(&url) {
        return Err(CommandError::NotWebAddress);
    }
    app.opener().open_url(url, None::<&str>)?;
    Ok(())
}

fn is_web_address(url: &str) -> bool {
    tauri::Url::parse(url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_open() {
        assert!(is_web_address("https://example.com/a?b=c"));
        assert!(is_web_address("HTTP://EXAMPLE.COM"));
        for refused in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "https://",
            "example.com",
        ] {
            assert!(!is_web_address(refused), "{refused}");
        }
    }
}
