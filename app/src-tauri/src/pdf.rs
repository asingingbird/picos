//! Image→PDF (DESIGN.md §6.10): images of the open folder, one per page.
//! The pages are planned from the files' sizes alone, so the UI can preview
//! them without decoding anything; the file is made only on export.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use picos_core::pdf::{self, Page, PdfOptions};
use tauri::State;

use crate::commands::CommandError;
use crate::grants::PathGrants;

/// The PDF made last in this run, which Show in Folder shows. The UI never
/// passes a path to reveal (DESIGN.md §8.2).
#[derive(Default)]
pub struct MadePdf(Mutex<Option<PathBuf>>);

/// The page of each image at `paths`, in that order.
#[tauri::command]
pub async fn pdf_plan(
    paths: Vec<PathBuf>,
    options: PdfOptions,
    grants: State<'_, PathGrants>,
) -> Result<Vec<Page>, CommandError> {
    grants.require_read_all(&paths)?;
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|path| Ok(pdf::plan(pdf::source(path)?, &options)))
            .collect()
    })
    .await?
}

/// Makes a PDF of the images at `paths`, one per page in that order, laid
/// out as `options` say, and writes it to `path`.
#[tauri::command]
pub async fn pdf_export(
    paths: Vec<PathBuf>,
    options: PdfOptions,
    path: PathBuf,
    made: State<'_, MadePdf>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    grants.require_read_all(&paths)?;
    grants.take_write(&path)?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || write(&paths, &options, &path)).await??;
    *made.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(written);
    Ok(())
}

/// Shows the PDF made last in Finder, Explorer, or the file manager.
#[tauri::command]
pub async fn pdf_reveal(made: State<'_, MadePdf>) -> Result<(), CommandError> {
    let path = made
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(path) = path {
        tauri::async_runtime::spawn_blocking(move || tauri_plugin_opener::reveal_item_in_dir(path))
            .await??;
    }
    Ok(())
}

/// The PDF goes to a temporary file renamed over `path` only once it is
/// whole, as every image picos writes does.
fn write(paths: &[PathBuf], options: &PdfOptions, path: &Path) -> Result<(), CommandError> {
    use std::io::{BufWriter, Write};

    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    crate::export::write_image_file_with(path, |file| -> Result<(), CommandError> {
        let mut writer = BufWriter::new(file);
        pdf::write_to(paths, options, &title, &mut writer)?;
        writer.flush()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};
    use picos_core::pdf::{Margin, Orientation, PageSize};

    use super::*;

    const OPTIONS: PdfOptions = PdfOptions {
        page_size: PageSize::A4,
        orientation: Orientation::Auto,
        margin: Margin::Small,
    };

    #[test]
    fn a_pdf_is_written_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("red.png");
        RgbImage::from_pixel(30, 20, Rgb([200, 10, 10]))
            .save(&image)
            .unwrap();
        let out = dir.path().join("red.pdf");
        write(&[image.clone(), image.clone()], &OPTIONS, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.trim_ascii_end().ends_with(b"%%EOF"));

        // An image that will not decode stops the PDF before any file is
        // touched: the earlier one stays, and no new one appears.
        let broken = dir.path().join("broken.png");
        std::fs::write(&broken, b"\x89PNG\r\n\x1a\nnot really").unwrap();
        assert!(write(&[image.clone(), broken.clone()], &OPTIONS, &out).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), bytes);
        let other = dir.path().join("other.pdf");
        assert!(write(&[image, broken], &OPTIONS, &other).is_err());
        assert!(!other.exists());
    }
}
