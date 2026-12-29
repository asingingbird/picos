//! Export and Save (DESIGN.md §6.2): the image as edited, written to a new
//! file or over the one it was made from. Every write goes to a temporary
//! file in the target's folder that is then renamed over the target, so a
//! crash never leaves a half-written file (`write_image_file`).

use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::path::Path;

use picos_core::ImageFormat;
use picos_core::export::{self, DEFAULT_JPEG_QUALITY, Embedded, ExportFormat, ExportOptions};
use picos_core::video_edit::{self, VideoEditPlan, VideoEditResult};
use tauri::{AppHandle, Manager, Runtime, State};

/// Maximum captured video frame payload accepted from the webview (64 MiB).
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

use crate::commands::CommandError;
use crate::edits::Edits;
use crate::grants::PathGrants;
use crate::registry::{Entry, Registry};

/// Writes the image `id`, a file or an edited version of one, to `path`
/// as `options` say.
#[tauri::command]
pub async fn export_image<R: Runtime>(
    id: u64,
    path: String,
    options: ExportOptions,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    grants.take_write(Path::new(&path))?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = encoded(&entry, options, &app.state::<Edits>())?;
        write_image_file(Path::new(&path), &bytes)?;
        Ok::<(), CommandError>(())
    })
    .await??;
    registry.invalidate(Path::new(&written));
    grants.grant_read_file(Path::new(&written));
    Ok(())
}

/// Writes the edited version `id` over the file it was made from, in that
/// file's format and with its metadata. The file then has a new version,
/// which the UI opens again.
#[tauri::command]
pub async fn save_image<R: Runtime>(
    id: u64,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let source_animated = registry
        .get(entry.source)
        .is_some_and(|source| source.info.animated);
    if entry.info.animated || source_animated {
        return Err(CommandError::NotWritable(entry.info.format));
    }
    let format = ExportFormat::for_saving(entry.info.format)
        .ok_or(CommandError::NotWritable(entry.info.format))?;
    let options = ExportOptions {
        format,
        quality: DEFAULT_JPEG_QUALITY,
        keep_metadata: true,
    };
    let saved_path = entry.path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = encoded(&entry, options, &app.state::<Edits>())?;
        write_image_file(&entry.path, &bytes)?;
        Ok::<(), CommandError>(())
    })
    .await??;
    registry.invalidate(&saved_path);
    Ok(())
}

/// Streams a Live Photo or Motion Photo's video clip to `path`.
#[tauri::command]
pub async fn export_motion_video(
    id: u64,
    path: String,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let motion = entry
        .motion
        .ok_or(CommandError::NotWritable(entry.info.format))?;
    grants.take_write(Path::new(&path))?;
    let still_path = entry.path;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        write_image_file_with(Path::new(&path), |file| motion.write_to(&still_path, file))
    })
    .await??;
    registry.invalidate(Path::new(&written));
    grants.grant_read_file(Path::new(&written));
    Ok(())
}

/// Applies lossless container edits (`plan`) to video `id` and writes the
/// result atomically to `path`.
#[tauri::command]
pub async fn export_video(
    id: u64,
    path: String,
    plan: VideoEditPlan,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<VideoEditResult, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let editable =
        entry.info.format.is_video() && entry.info.video.as_ref().is_some_and(|v| v.editable);
    if !editable {
        return Err(CommandError::NotWritable(entry.info.format));
    }
    grants.take_write(Path::new(&path))?;
    let src_path = entry.path;
    let written = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut outcome = None;
        write_image_file_with(Path::new(&path), |file| {
            let res = video_edit::apply_video_edit(&src_path, &plan, file)?;
            outcome = Some(res);
            Ok::<(), CommandError>(())
        })?;
        Ok::<VideoEditResult, CommandError>(
            outcome.ok_or(picos_core::Error::InvalidEdit("missing video edit result"))?,
        )
    })
    .await??;
    registry.invalidate(Path::new(&written));
    grants.grant_read_file(Path::new(&written));
    Ok(result)
}

/// Applies lossless container edits (`plan`) to video `id` and atomically
/// replaces the original file.
#[tauri::command]
pub async fn save_video<R: Runtime>(
    id: u64,
    plan: VideoEditPlan,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
) -> Result<VideoEditResult, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let editable =
        entry.info.format.is_video() && entry.info.video.as_ref().is_some_and(|v| v.editable);
    if !editable {
        return Err(CommandError::NotWritable(entry.info.format));
    }
    let saved_path = entry.path.clone();
    let src_path = entry.path;
    tauri::async_runtime::spawn_blocking(move || {
        let folder = match saved_path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        let replaced = fs::metadata(&saved_path).ok();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        if replaced.is_none() {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o666));
        }
        let mut temp = builder.tempfile_in(folder)?;
        let res = video_edit::apply_video_edit(&src_path, &plan, temp.as_file_mut())?;
        if let Some(ref replaced_meta) = replaced {
            keep_attributes(replaced_meta, &saved_path, temp.as_file(), temp.path())?;
        }
        temp.as_file().sync_all()?;

        // Wait for active `serve_video` reads to finish and drop old video entries
        // before replacing the file on disk (avoids Windows sharing violations and stale ranges).
        let reg = app.state::<Registry>();
        let _io_guard = reg.write_video_guard();
        reg.invalidate_video(&saved_path);
        let file = temp.persist(&saved_path).map_err(|error| error.error)?;
        if let Some(ref replaced_meta) = replaced {
            keep_creation_date(replaced_meta, &file);
        }
        Ok::<VideoEditResult, CommandError>(res)
    })
    .await?
}

/// Writes an encoded video frame (PNG or JPEG) sent as a raw binary IPC body to
/// the destination path in the percent-encoded `x-picos-path` header.
#[tauri::command]
pub async fn save_video_frame(
    request: tauri::ipc::Request<'_>,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    let raw_path = request
        .headers()
        .get("x-picos-path")
        .and_then(|v| v.to_str().ok())
        .ok_or(picos_core::Error::InvalidEdit(
            "missing frame destination path",
        ))?;
    let path = percent_decode_utf8(raw_path).ok_or(picos_core::Error::InvalidEdit(
        "invalid frame destination path",
    ))?;
    let tauri::ipc::InvokeBody::Raw(raw_bytes) = request.body() else {
        return Err(picos_core::Error::InvalidEdit("expected binary frame body").into());
    };
    if raw_bytes.len() > MAX_FRAME_BYTES {
        return Err(picos_core::Error::InvalidEdit("frame exceeds size limit").into());
    }
    let img_fmt = if raw_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        image::ImageFormat::Png
    } else if raw_bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        image::ImageFormat::Jpeg
    } else {
        return Err(picos_core::Error::UnsupportedFormat.into());
    };
    let bytes = raw_bytes.clone();
    grants.take_write(Path::new(&path))?;
    let written = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Validate that the frame payload is a readable PNG/JPEG before writing it to disk.
        image::ImageReader::with_format(io::Cursor::new(&bytes), img_fmt)
            .into_dimensions()
            .map_err(|_| picos_core::Error::UnsupportedFormat)?;
        write_image_file(Path::new(&path), &bytes)?;
        Ok::<(), CommandError>(())
    })
    .await??;
    registry.invalidate(Path::new(&written));
    grants.grant_read_file(Path::new(&written));
    Ok(())
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_digit(*bytes.get(i + 1)?)?;
            let lo = hex_digit(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Writes `bytes` to `path` through a temporary file in the same folder
/// that is flushed and then renamed over `path`. Unlike the app's own
/// files (`profile::write_atomically`), the result is a file the user
/// sees: a new one gets the permissions any new file gets (a temporary
/// file is the owner's alone), and one that replaces a file keeps what
/// describes that file rather than its pixels: its permissions, its
/// creation date where the OS records one, and on macOS and Linux its
/// extended attributes, which hold Finder tags and comments. Attributes
/// the new file cannot take (a file system without them, privileged
/// names) are left behind.
pub(crate) fn write_image_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_image_file_with(path, |file| file.write_all(bytes))
}

/// Like [`write_image_file`], letting `write_fn` stream directly into the
/// temporary file before syncing and atomically renaming it over `path`.
pub(crate) fn write_image_file_with<E: From<io::Error>>(
    path: &Path,
    write_fn: impl FnOnce(&mut File) -> Result<(), E>,
) -> Result<(), E> {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let replaced = fs::metadata(path).ok();
    // Only Unix has permissions to set here.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    if replaced.is_none() {
        use std::os::unix::fs::PermissionsExt;
        // Narrowed by the umask, as for any new file.
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut file = builder.tempfile_in(folder)?;
    write_fn(file.as_file_mut())?;
    if let Some(replaced) = &replaced {
        keep_attributes(replaced, path, file.as_file(), file.path())?;
    }
    file.as_file().sync_all()?;
    let file = file.persist(path).map_err(|error| error.error)?;
    if let Some(replaced) = &replaced {
        keep_creation_date(replaced, &file);
    }
    Ok(())
}

/// Gives the new file at `new_path` the permissions and extended
/// attributes of the file at `path`, which `replaced` describes.
#[cfg_attr(not(unix), allow(unused_variables))]
fn keep_attributes(
    replaced: &Metadata,
    path: &Path,
    new: &File,
    new_path: &Path,
) -> io::Result<()> {
    #[cfg(unix)]
    {
        // Best-effort: filesystems such as FAT32, exFAT, SMB, or FUSE mounts
        // may refuse `fchmod` even when writing the file itself succeeded.
        let _ = new.set_permissions(replaced.permissions());
        if let Ok(names) = xattr::list(path) {
            for name in names {
                if let Ok(Some(value)) = xattr::get(path, &name) {
                    let _ = xattr::set(new_path, &name, &value);
                }
            }
        }
    }
    Ok(())
}

/// Gives `file` the creation date `replaced` records, where the OS keeps
/// one; the image is saved either way.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(unused_variables))]
fn keep_creation_date(replaced: &Metadata, file: &File) {
    #[cfg(any(windows, target_os = "macos"))]
    if let Ok(created) = replaced.created() {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt;
        let _ = file.set_times(fs::FileTimes::new().set_created(created));
    }
}

/// What `entry` shows, encoded as `options` say. A JPEG that is only turned
/// and flipped, kept as a JPEG with its metadata, is re-tagged instead of
/// encoded again, so it loses nothing.
fn encoded(entry: &Entry, options: ExportOptions, edits: &Edits) -> Result<Vec<u8>, CommandError> {
    let retag = options.format == ExportFormat::Jpeg
        && options.keep_metadata
        && entry.info.format == ImageFormat::Jpeg;
    if retag && let Some(bytes) = export::reorient_jpeg(&std::fs::read(&entry.path)?, &entry.ops)? {
        return Ok(bytes);
    }
    let decoded = edits.decode(entry)?;
    let embedded = if options.keep_metadata {
        export::read_embedded(&entry.path)?
    } else {
        Embedded::default()
    };
    Ok(export::encode(
        &decoded.image,
        decoded.icc_profile.as_deref(),
        &embedded,
        options,
    )?)
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView, Rgb, RgbImage};
    use picos_core::edit::Op;
    use picos_core::render::decode_file;

    use super::*;

    /// A registry holding a JPEG written to `dir`, and its ID.
    fn opened(dir: &Path) -> (Registry, u64) {
        let path = dir.join("photo.jpg");
        RgbImage::from_fn(16, 8, |x, y| Rgb([x as u8 * 16, y as u8 * 32, 0]))
            .save(&path)
            .unwrap();
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None, None);
        (registry, id)
    }

    #[test]
    fn turned_jpegs_keep_their_compressed_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let (registry, id) = opened(dir.path());
        let source = registry.get(id).unwrap();
        let turned = registry.register_edit(&source, [Op::Rotate90 { turns: 1 }].into(), (8, 16));
        let options = ExportOptions {
            format: ExportFormat::Jpeg,
            quality: 50,
            keep_metadata: true,
        };
        let bytes = encoded(&registry.get(turned).unwrap(), options, &Edits::default()).unwrap();
        let original = std::fs::read(&source.path).unwrap();
        // Only an EXIF segment was added; the scan is the file's own.
        let scan = |jpeg: &[u8]| {
            jpeg[jpeg
                .windows(2)
                .position(|pair| pair == [0xFF, 0xDA])
                .unwrap()..]
                .to_vec()
        };
        assert_eq!(scan(&bytes), scan(&original));

        // Stripping the metadata takes encoding again, at the quality asked.
        let stripped = ExportOptions {
            keep_metadata: false,
            ..options
        };
        let bytes = encoded(&registry.get(turned).unwrap(), stripped, &Edits::default()).unwrap();
        assert_ne!(scan(&bytes), scan(&original));
        let copy = dir.path().join("copy.jpg");
        std::fs::write(&copy, &bytes).unwrap();
        assert_eq!(decode_file(&copy).unwrap().image.dimensions(), (8, 16));
    }

    /// A JPEG stored on its side and tagged with EXIF orientation 6, so it
    /// shows upright only when the tag is honored.
    fn sideways_jpeg(path: &Path) {
        let stored = RgbImage::from_fn(48, 64, |x, y| Rgb([x as u8 * 5, y as u8 * 4, 120]));
        let mut exif = b"MM\0\x2a\0\0\0\x08\0\x01".to_vec();
        exif.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
            std::fs::File::create(path).unwrap(),
            95,
        );
        image::ImageEncoder::set_exif_metadata(&mut encoder, exif).unwrap();
        image::DynamicImage::ImageRgb8(stored)
            .write_with_encoder(encoder)
            .unwrap();
    }

    /// The exit test of P2 (ROADMAP.md): an exported copy, opened again,
    /// shows what the preview showed. Exactly as PNG; within JPEG's loss as
    /// JPEG. The source's orientation tag must not turn the copy again.
    #[test]
    fn exported_copies_show_as_the_preview_did() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sideways.jpg");
        sideways_jpeg(&path);
        let registry = Registry::default();
        let id = registry.register(&path, picos_core::probe_file(&path).unwrap(), None, None);
        let source = registry.get(id).unwrap();
        assert_eq!((source.info.width, source.info.height), (64, 48));
        let ops = [
            Op::Crop {
                x: 8,
                y: 4,
                width: 40,
                height: 36,
            },
            Op::Straighten { tenths: 25 },
        ];
        let size = ops
            .iter()
            .try_fold((64, 48), |size, op| op.output_size(size))
            .unwrap();
        let edited = registry.register_edit(&source, ops.into(), size);
        let entry = registry.get(edited).unwrap();
        let edits = Edits::default();
        let preview = edits.decode(&entry).unwrap().image.to_rgb8();

        for (format, extension, tolerance) in [
            (ExportFormat::Png, "png", 0.0),
            (ExportFormat::Webp, "webp", 0.0),
            (ExportFormat::Jpeg, "jpg", 2.5),
        ] {
            let options = ExportOptions {
                format,
                quality: 95,
                keep_metadata: true,
            };
            let copy = dir.path().join(format!("copy.{extension}"));
            std::fs::write(&copy, encoded(&entry, options, &edits).unwrap()).unwrap();
            let shown = decode_file(&copy).unwrap().image.to_rgb8();
            assert_eq!(shown.dimensions(), preview.dimensions(), "{format:?}");
            let total: f64 = shown
                .as_raw()
                .iter()
                .zip(preview.as_raw())
                .map(|(a, b)| f64::from(a.abs_diff(*b)))
                .sum();
            let mean = total / shown.as_raw().len() as f64;
            assert!(mean <= tolerance, "{format:?}: off by {mean:.2} on average");
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn replacing_a_file_keeps_its_creation_date() {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let created =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        let file = File::create(&path).unwrap();
        file.set_times(fs::FileTimes::new().set_created(created))
            .unwrap();
        drop(file);

        write_image_file(&path, b"new pixels").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new pixels");
        assert_eq!(fs::metadata(&path).unwrap().created().unwrap(), created);
    }

    #[cfg(unix)]
    #[test]
    fn written_files_get_ordinary_or_the_replaced_files_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let dir = tempfile::tempdir().unwrap();
        // A new file is like any other new file, whatever the umask.
        let ordinary = dir.path().join("ordinary");
        File::create(&ordinary).unwrap();
        let copy = dir.path().join("copy.jpg");
        write_image_file(&copy, b"copy").unwrap();
        assert_eq!(mode(&copy), mode(&ordinary));

        // A replaced file keeps its exact permissions, group write included.
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o664)).unwrap();
        write_image_file(&copy, b"saved").unwrap();
        assert_eq!(
            (fs::read(&copy).unwrap(), mode(&copy)),
            (b"saved".to_vec(), 0o664)
        );
    }

    #[cfg(unix)]
    #[test]
    fn replaced_files_keep_their_extended_attributes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tagged.jpg");
        fs::write(&path, b"old").unwrap();
        // `user.` names work on Linux and macOS alike.
        if xattr::set(&path, "user.picos.test", b"kept").is_err() {
            eprintln!("skipped: this file system has no extended attributes");
            return;
        }
        write_image_file(&path, b"new").unwrap();
        assert_eq!(
            xattr::get(&path, "user.picos.test").unwrap().as_deref(),
            Some(&b"kept"[..])
        );
    }
}
