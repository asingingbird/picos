//! Actions on the file behind an open image. They take the image's
//! registry ID, never a path, so the UI can only act on files the user
//! opened (DESIGN.md §8.2).

use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::registry::Registry;

fn registered_path(registry: &Registry, id: u64) -> Result<PathBuf, CommandError> {
    registry
        .get(id)
        .map(|entry| entry.path)
        .ok_or(CommandError::UnknownImage(id))
}

/// Decodes the image, with its edits when it is an edited version, and puts
/// its pixels on the clipboard as RGBA, upright as shown, so it pastes into
/// any app whatever the file's format.
#[tauri::command]
pub async fn copy_image<R: Runtime>(
    id: u64,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    tauri::async_runtime::spawn_blocking(move || {
        // The clipboard takes bare pixels, so the file's color profile is
        // left behind (DESIGN.md §6.1, item 7).
        let pixels = app.state::<Edits>().decode(&entry)?.image.into_rgba8();
        let (width, height) = pixels.dimensions();
        let image = tauri::image::Image::new(pixels.as_raw(), width, height);
        app.clipboard().write_image(&image)?;
        Ok(())
    })
    .await?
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
