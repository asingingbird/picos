//! Actions on the file behind an open image. They take the image's
//! registry ID, never a path, so the UI can only act on files the user
//! opened (DESIGN.md §8.2).

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::pin::{PIN, Pins};
use crate::registry::Registry;
use crate::window::MAIN;

fn registered_path(registry: &Registry, id: u64) -> Result<PathBuf, CommandError> {
    registry
        .get(id)
        .map(|entry| entry.path)
        .ok_or(CommandError::UnknownImage(id))
}

/// Maximum PNG frame payload accepted from the webview for clipboard copy (64 MiB).
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Decodes the image, with its edits when it is an edited version, and puts
/// its pixels on the clipboard as RGBA, upright as shown, so it pastes into
/// any app whatever the file's format.
#[tauri::command]
pub async fn copy_image<R: Runtime>(
    id: u64,
    window: WebviewWindow<R>,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
    pins: State<'_, Pins>,
) -> Result<(), CommandError> {
    let label = window.label();
    if label.starts_with(PIN) {
        if pins.image_for(label) != Some(id) {
            return Err(CommandError::NoPin);
        }
    } else if label != MAIN {
        return Err(CommandError::UnknownImage(id));
    }
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    tauri::async_runtime::spawn_blocking(move || {
        // The clipboard takes bare pixels, so the file's color profile is
        // left behind (DESIGN.md §6.1, item 7).
        let pixels = app.state::<Edits>().decode(&entry)?.image.into_rgba8();
        copy_rgba_to_clipboard(&app, pixels)
    })
    .await?
}

/// Decodes a PNG frame captured from `<video>` (sent as a raw binary IPC body)
/// and copies its RGBA pixels to the clipboard.
#[tauri::command]
pub async fn copy_video_frame<R: Runtime>(
    request: tauri::ipc::Request<'_>,
    window: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), CommandError> {
    if window.label() != MAIN {
        return Err(CommandError::UnknownImage(0));
    }
    let tauri::ipc::InvokeBody::Raw(raw_bytes) = request.body() else {
        return Err(picos_core::Error::InvalidEdit("expected binary frame body").into());
    };
    if raw_bytes.len() > MAX_FRAME_BYTES {
        return Err(picos_core::Error::InvalidEdit("frame exceeds size limit").into());
    }
    if !raw_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(picos_core::Error::UnsupportedFormat.into());
    }
    let bytes = raw_bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(picos_core::Error::from)?
            .into_rgba8();
        copy_rgba_to_clipboard(&app, pixels)
    })
    .await?
}

fn copy_rgba_to_clipboard<R: Runtime>(
    app: &AppHandle<R>,
    pixels: image::RgbaImage,
) -> Result<(), CommandError> {
    #[cfg(target_os = "linux")]
    let pixels = match copy_png_on_x11(app, pixels)? {
        None => return Ok(()),
        Some(pixels) => pixels,
    };
    let (width, height) = pixels.dimensions();
    let image = tauri::image::Image::new(pixels.as_raw(), width, height);
    app.clipboard().write_image(&image)?;
    Ok(())
}

/// X11: puts `pixels` on the clipboard as a PNG through GTK, which sends
/// one too large for a single X request in parts (`INCR`), as the
/// clipboard plugin's arboard does not: a 4032 × 3024 photo never pasted.
/// Gives the pixels back when GTK does not run on X11.
#[cfg(target_os = "linux")]
fn copy_png_on_x11<R: Runtime>(
    app: &AppHandle<R>,
    pixels: image::RgbaImage,
) -> Result<Option<image::RgbaImage>, CommandError> {
    use gtk::prelude::*;
    use picos_core::render::{self, Encoding};
    use std::sync::mpsc;

    let (sender, receiver) = mpsc::channel();
    app.run_on_main_thread(move || {
        let on_x11 =
            gtk::gdk::Display::default().is_some_and(|display| display.is::<gdkx11::X11Display>());
        let _ = sender.send(on_x11);
    })?;
    if !receiver.recv().unwrap_or(false) {
        return Ok(Some(pixels));
    }
    let png = render::encode(
        &image::DynamicImage::ImageRgba8(pixels),
        None,
        Encoding::Png,
    )?
    .bytes;
    app.run_on_main_thread(move || {
        let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        let target = gtk::TargetEntry::new("image/png", gtk::TargetFlags::empty(), 0);
        clipboard.set_with_data(&[target], move |_, selection, _| {
            selection.set(&selection.target(), 8, &png);
        });
    })?;
    Ok(None)
}

/// Puts the image's full path on the clipboard as text.
#[tauri::command]
pub async fn copy_path<R: Runtime>(
    id: u64,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
) -> Result<(), CommandError> {
    let path = registered_path(&registry, id)?;
    app.clipboard()
        .write_text(path.to_string_lossy().into_owned())?;
    Ok(())
}

/// Shows the file selected in Finder, Explorer, or the file manager.
#[tauri::command]
pub async fn reveal_in_folder(id: u64, registry: State<'_, Registry>) -> Result<(), CommandError> {
    let path = registered_path(&registry, id)?;
    tauri::async_runtime::spawn_blocking(move || tauri_plugin_opener::reveal_item_in_dir(path))
        .await??;
    Ok(())
}

/// Moves the file to the OS trash (the Recycle Bin on Windows); it is never
/// deleted outright (DESIGN.md §8.4).
#[tauri::command]
pub async fn move_to_trash(id: u64, registry: State<'_, Registry>) -> Result<(), CommandError> {
    let path = registered_path(&registry, id)?;
    tauri::async_runtime::spawn_blocking(move || trash::delete(path)).await??;
    Ok(())
}
