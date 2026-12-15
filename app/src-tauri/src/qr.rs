//! QR codes (DESIGN.md §6.6): reading every code in the image as shown or
//! in an image on the clipboard, and making a code as PNG or SVG, with the
//! open image as an optional logo.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use image::{DynamicImage, RgbaImage};
use picos_core::qr::{self, Content, EncodeOptions, Found, Logo};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::grants::PathGrants;
use crate::registry::Registry;
use crate::window::MAIN;

/// Maximum number of scanned web addresses kept in memory.
const MAX_SCANNED_URLS: usize = 256;

/// Web addresses seen in QR codes scanned in this session (`qr_scan`,
/// `qr_scan_clipboard`, and screen-capture QR scans). `open_scanned_url`
/// only opens addresses recorded here so a compromised webview cannot
/// bypass the opener allowlist to open arbitrary URLs (DESIGN.md §8.2).
#[derive(Default)]
pub struct ScannedUrls(Mutex<ScannedUrlsInner>);

#[derive(Default)]
struct ScannedUrlsInner {
    order: VecDeque<String>,
    set: HashSet<String>,
}

impl ScannedUrls {
    pub fn record(&self, found: &[Found]) {
        let mut urls = Vec::new();
        for item in found {
            match &item.content {
                Content::Url { url } => {
                    if let Some(normalized) = normalize_web_address(url) {
                        urls.push(normalized);
                    }
                }
                Content::Vcard { url: Some(url), .. } => {
                    if let Some(normalized) = normalize_web_address(url) {
                        urls.push(normalized);
                    }
                }
                _ => {}
            }
        }
        if urls.is_empty() {
            return;
        }
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for url in urls {
            if inner.set.insert(url.clone()) {
                inner.order.push_back(url);
                while inner.order.len() > MAX_SCANNED_URLS {
                    if let Some(old) = inner.order.pop_front() {
                        inner.set.remove(&old);
                    }
                }
            }
        }
    }

    pub fn allows(&self, normalized: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set
            .contains(normalized)
    }
}

/// Every code in the image `id`, as it shows: its edits applied.
#[tauri::command]
pub async fn qr_scan<R: Runtime>(
    id: u64,
    app: AppHandle<R>,
    scanned: State<'_, ScannedUrls>,
) -> Result<Vec<Found>, CommandError> {
    let found = tauri::async_runtime::spawn_blocking(move || {
        let image = shown(id, &app.state::<Registry>(), &app.state::<Edits>())?;
        Ok::<_, CommandError>(qr::decode(&image))
    })
    .await??;
    scanned.record(&found);
    Ok(found)
}

/// Every code in the image on the clipboard; none when it holds no image.
#[tauri::command]
pub async fn qr_scan_clipboard<R: Runtime>(
    app: AppHandle<R>,
    scanned: State<'_, ScannedUrls>,
) -> Result<Vec<Found>, CommandError> {
    let found = tauri::async_runtime::spawn_blocking(move || {
        let Ok(copied) = app.clipboard().read_image() else {
            return Vec::new();
        };
        let Some(pixels) =
            RgbaImage::from_raw(copied.width(), copied.height(), copied.rgba().to_vec())
        else {
            return Vec::new();
        };
        qr::decode(&DynamicImage::ImageRgba8(pixels))
    })
    .await?;
    scanned.record(&found);
    Ok(found)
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
pub async fn qr_preview<R: Runtime>(
    content: Content,
    options: EncodeOptions,
    logo: Option<LogoChoice>,
    app: AppHandle<R>,
) -> Result<QrPreview, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let logo = logo
            .map(|choice| {
                Ok::<_, CommandError>((
                    shown(
                        choice.image,
                        &app.state::<Registry>(),
                        &app.state::<Edits>(),
                    )?,
                    choice.area,
                ))
            })
            .transpose()?;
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
pub async fn qr_export<R: Runtime>(
    content: Content,
    options: EncodeOptions,
    logo: Option<LogoChoice>,
    path: PathBuf,
    app: AppHandle<R>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    grants.take_write(&path)?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let logo = logo
            .map(|choice| {
                Ok::<_, CommandError>((
                    shown(
                        choice.image,
                        &app.state::<Registry>(),
                        &app.state::<Edits>(),
                    )?,
                    choice.area,
                ))
            })
            .transpose()?;
        let logo = logo
            .as_ref()
            .map(|(image, area)| Logo { image, area: *area });
        let bytes = if is_svg(&path) {
            qr::encode_svg(&content, &options, logo)?.data.into_bytes()
        } else {
            qr::encode_png(&content, &options, logo)?.data
        };
        crate::export::write_image_file(&path, &bytes)?;
        Ok::<(), CommandError>(())
    })
    .await??;
    grants.grant_read_file(&written);
    Ok(())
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
/// `https` addresses previously produced by a QR scan are opened, and only
/// from the main window, passing the parsed/normalized URL (DESIGN.md §8.2).
#[tauri::command]
pub fn open_scanned_url<R: Runtime>(
    url: String,
    window: WebviewWindow<R>,
    scanned: State<'_, ScannedUrls>,
    app: AppHandle<R>,
) -> Result<(), CommandError> {
    if window.label() != MAIN {
        return Err(CommandError::NotWebAddress);
    }
    let normalized = normalize_web_address(&url).ok_or(CommandError::NotWebAddress)?;
    if !scanned.allows(&normalized) {
        return Err(CommandError::NotWebAddress);
    }
    app.opener().open_url(normalized, None::<&str>)?;
    Ok(())
}

fn normalize_web_address(url: &str) -> Option<String> {
    let parsed = tauri::Url::parse(url).ok()?;
    (matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some())
        .then(|| parsed.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found_url(url: &str) -> Found {
        Found {
            text: url.to_owned(),
            content: Content::Url {
                url: url.to_owned(),
            },
            format: "qrcode".to_owned(),
            corners: Vec::new(),
        }
    }

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(
            normalize_web_address("https://example.com/a?b=c").as_deref(),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(
            normalize_web_address("HTTP://EXAMPLE.COM").as_deref(),
            Some("http://example.com/")
        );
        for refused in [
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "https://",
            "example.com",
        ] {
            assert!(normalize_web_address(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn only_recorded_scanned_urls_are_allowed() {
        let scanned = ScannedUrls::default();
        let target = normalize_web_address("https://example.com/qr").unwrap();
        assert!(!scanned.allows(&target));

        scanned.record(&[found_url("https://example.com/qr")]);
        assert!(scanned.allows(&target));
        assert!(!scanned.allows("https://evil.example/exfil"));
    }
}
