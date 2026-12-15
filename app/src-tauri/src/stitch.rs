//! Stitch (DESIGN.md §6.7): images of the open folder joined into one. The
//! layout comes from the input sizes alone, so the UI can preview it and its
//! size without decoding anything; the pixels are made only on export.

use std::path::{Path, PathBuf};

use picos_core::export::{self, Embedded, ExportOptions};
use picos_core::render;
use picos_core::stitch::{self, Plan, StitchOptions};
use tauri::State;

use crate::commands::CommandError;
use crate::grants::PathGrants;

/// Where each of the images at `paths` goes, in that order, and the size of
/// the whole.
#[tauri::command]
pub async fn stitch_plan(
    paths: Vec<PathBuf>,
    options: StitchOptions,
    grants: State<'_, PathGrants>,
) -> Result<Plan, CommandError> {
    grants.require_read_all(&paths)?;
    tauri::async_runtime::spawn_blocking(move || {
        let sizes = paths
            .iter()
            .map(|path| {
                // Upright sizes: the probe applies the EXIF orientation, as decoding does.
                let info = picos_core::probe::probe_file(path)?;
                Ok((info.width, info.height))
            })
            .collect::<Result<Vec<_>, CommandError>>()?;
        Ok(stitch::plan(&sizes, &options)?)
    })
    .await?
}

/// Joins the images at `paths` as `options` lay them out and writes the
/// result to `path`, encoded as `format` says.
#[tauri::command]
pub async fn stitch_export(
    paths: Vec<PathBuf>,
    options: StitchOptions,
    path: PathBuf,
    format: ExportOptions,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    grants.require_read_all(&paths)?;
    grants.take_write(&path)?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || write(&paths, &options, &path, format)).await??;
    grants.grant_read_file(&written);
    Ok(())
}

fn write(
    paths: &[PathBuf],
    options: &StitchOptions,
    path: &Path,
    format: ExportOptions,
) -> Result<(), CommandError> {
    let sizes = paths
        .iter()
        .map(|path| {
            let info = picos_core::probe::probe_file(path)?;
            Ok((info.width, info.height))
        })
        .collect::<picos_core::Result<Vec<_>>>()?;
    let stitched =
        stitch::stitch_stream(&sizes, options, |index| render::decode_file(&paths[index]))?;
    let bytes = export::encode(
        &stitched.image,
        stitched.icc_profile.as_deref(),
        &Embedded::default(),
        format,
    )?;
    crate::export::write_image_file(path, &bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn a_stitched_copy_is_the_planned_size() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = [(30, 20), (10, 40)]
            .into_iter()
            .enumerate()
            .map(|(index, (width, height))| {
                let path = dir.path().join(format!("{index}.png"));
                RgbImage::from_pixel(width, height, Rgb([200, 10, 10]))
                    .save(&path)
                    .unwrap();
                path
            })
            .collect();
        let options: StitchOptions = serde_json::from_str(
            r##"{"layout":{"kind":"horizontal"},"spacing":4,"padding":2,"background":"#ffffff","align":"center","match":false,"filter":"lanczos3"}"##,
        )
        .unwrap();
        let plan = stitch::plan(&[(30, 20), (10, 40)], &options).unwrap();
        let out = dir.path().join("stitched.png");
        let format: ExportOptions =
            serde_json::from_str(r#"{"format":"png","quality":92,"keepMetadata":false}"#).unwrap();
        write(&paths, &options, &out, format).unwrap();
        let written = image::open(&out).unwrap();
        assert_eq!(
            (written.width(), written.height()),
            (plan.width, plan.height)
        );
    }
}
