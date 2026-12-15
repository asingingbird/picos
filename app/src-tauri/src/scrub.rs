//! Remove Metadata (DESIGN.md §6.10): what an open file holds besides its
//! pixels, and the file without it, written as a new copy or over itself.
//! The work is `picos_core::scrub`'s; writes go through
//! `export::write_image_file`, as Export and Save do.

use std::path::Path;

use picos_core::scrub::{self, ScrubOptions, ScrubReport};
use tauri::State;

use crate::commands::CommandError;
use crate::grants::PathGrants;
use crate::registry::Registry;

/// What the file behind image `id` holds besides its pixels.
#[tauri::command]
pub async fn scrub_report(
    id: u64,
    registry: State<'_, Registry>,
) -> Result<ScrubReport, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let report =
        tauri::async_runtime::spawn_blocking(move || scrub::inspect_file(&entry.path)).await??;
    Ok(report)
}

/// Writes the file behind image `id`, without its metadata, to `path`.
#[tauri::command]
pub async fn scrub_copy(
    id: u64,
    path: String,
    options: ScrubOptions,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    grants.take_write(Path::new(&path))?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || write(&entry.path, Path::new(&path), options))
        .await??;
    registry.invalidate(Path::new(&written));
    grants.grant_read_file(Path::new(&written));
    Ok(())
}

/// Replaces the file behind image `id` with itself without its metadata.
/// The file then has a new version, which the UI opens again.
#[tauri::command]
pub async fn scrub_original(
    id: u64,
    options: ScrubOptions,
    registry: State<'_, Registry>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let saved_path = entry.path.clone();
    tauri::async_runtime::spawn_blocking(move || write(&entry.path, &entry.path, options))
        .await??;
    registry.invalidate(&saved_path);
    Ok(())
}

/// Writes the file at `source` without its metadata to `target`, which may
/// be `source` itself.
fn write(source: &Path, target: &Path, options: ScrubOptions) -> Result<(), CommandError> {
    let bytes = scrub::scrub(std::fs::read(source)?, options)?;
    crate::export::write_image_file(target, &bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::codecs::jpeg::JpegEncoder;
    use image::{ImageEncoder, Rgb, RgbImage};

    use super::*;

    /// A JPEG with EXIF naming the camera's maker.
    fn tagged_jpeg() -> Vec<u8> {
        let image = RgbImage::from_fn(16, 8, |x, y| Rgb([x as u8 * 16, y as u8 * 32, 64]));
        // IFD0 with one entry: Make, four ASCII bytes in place.
        let mut exif = b"II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend_from_slice(&0x010F_u16.to_le_bytes());
        exif.extend_from_slice(&[2, 0, 4, 0, 0, 0]);
        exif.extend_from_slice(b"ACME");
        exif.extend_from_slice(&[0; 4]);
        let mut out = Cursor::new(Vec::new());
        let mut encoder = JpegEncoder::new_with_quality(&mut out, 90);
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .write_image(image.as_raw(), 16, 8, image::ExtendedColorType::Rgb8)
            .unwrap();
        out.into_inner()
    }

    fn report(path: &Path) -> ScrubReport {
        scrub::inspect_file(path).unwrap()
    }

    #[test]
    fn copies_and_originals_lose_their_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("photo.jpg");
        std::fs::write(&original, tagged_jpeg()).unwrap();
        assert!(report(&original).exif.is_some());

        let copy = dir.path().join("photo-clean.jpg");
        write(&original, &copy, ScrubOptions::default()).unwrap();
        assert!(!report(&copy).removes_anything(ScrubOptions::default()));
        // The original is untouched until the user asks.
        assert!(report(&original).exif.is_some());

        write(&original, &original, ScrubOptions::default()).unwrap();
        assert_eq!(
            std::fs::read(&original).unwrap(),
            std::fs::read(&copy).unwrap()
        );
    }

    #[test]
    fn formats_picos_cannot_rewrite_are_refused_as_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let gif = dir.path().join("still.gif");
        RgbImage::new(2, 2).save(&gif).unwrap();
        let error = write(
            &gif,
            &dir.path().join("still-clean.gif"),
            ScrubOptions::default(),
        )
        .unwrap_err();
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "unsupportedFormat");
        assert!(!dir.path().join("still-clean.gif").exists());
    }
}
