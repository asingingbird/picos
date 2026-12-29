//! Commands the UI calls with `invoke`. They carry small JSON only; pixels
//! go through the `picos://` protocol.

use std::path::{Path, PathBuf};

use picos_ai::models::ModelError;
use picos_ai::ocr::OcrError;
use picos_ai::upscale::UpscaleError;
use picos_core::ImageInfo;
use serde::{Serialize, Serializer};
use tauri::State;

use crate::grants::PathGrants;
use crate::registry::{Entry, Registry};
use crate::thumbnails::{Source, Thumbnails};

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Core(#[from] picos_core::Error),
    #[error("background task failed: {0}")]
    Task(#[from] tauri::Error),
    /// The UI passed an image ID the registry never handed out.
    #[error("no open image has the ID {0}")]
    UnknownImage(u64),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not use the clipboard: {0}")]
    Clipboard(#[from] tauri_plugin_clipboard_manager::Error),
    #[error("could not show the file in its folder: {0}")]
    Reveal(#[from] tauri_plugin_opener::Error),
    #[error("could not move the file to the trash: {0}")]
    Trash(#[from] trash::Error),
    /// Save was asked of a file in a format picos does not write.
    #[error("picos does not write {0:?} files")]
    NotWritable(picos_core::ImageFormat),
    #[error(transparent)]
    Capture(#[from] picos_capture::Error),
    /// An overlay asked for a capture that has already ended.
    #[error("no screenshot is being taken")]
    NoCapture,
    /// A scanned code's "web address" uses another scheme, which picos does not open.
    #[error("not a web address")]
    NotWebAddress,
    /// A pin window asked about itself after it closed.
    #[error("no such pin")]
    NoPin,
    #[error(transparent)]
    Model(#[from] picos_ai::models::ModelError),
    #[error(transparent)]
    Runtime(#[from] picos_ai::runtime::RuntimeError),
    #[error(transparent)]
    Ocr(#[from] picos_ai::ocr::OcrError),
    #[error(transparent)]
    Upscale(#[from] UpscaleError),
    #[error(transparent)]
    Update(#[from] tauri_plugin_updater::Error),
    /// Install was asked for, but the server has no newer release.
    #[error("no newer release")]
    NoUpdate,
    /// The user stopped a download that is not a model's.
    #[error("cancelled")]
    Cancelled,
    /// The UI asked to read or write a path the user never granted through a
    /// native dialog, drop, CLI launch, screenshot, or recent-files entry.
    #[error("path was not granted")]
    PathNotGranted,
}

/// Sent to the UI as `{ kind, message }` so it can show a localized message;
/// `codecMissing` adds `hint`, what the user can install.
impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            kind: &'a str,
            message: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            hint: Option<&'a str>,
        }
        let kind = match self {
            Self::Core(
                picos_core::Error::UnsupportedFormat | picos_core::Error::ScrubUnsupported(_),
            )
            | Self::NotWritable(_) => "unsupportedFormat",
            // Read-only files and folders, and on Windows a file another
            // app holds open, which cannot be replaced.
            Self::Core(picos_core::Error::Io(error)) | Self::Io(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                "denied"
            }
            Self::PathNotGranted => "denied",
            Self::Core(picos_core::Error::Io(_))
            | Self::Io(_)
            | Self::Reveal(tauri_plugin_opener::Error::Io(_))
            | Self::Trash(_) => "io",
            // The OS refused the screen (macOS without the Screen Recording
            // permission) or has no monitor to give.
            Self::Capture(_) => "capture",
            Self::Core(picos_core::Error::Decode(_) | picos_core::Error::Resize(_)) => "decode",
            // A RAW file with no preview picos can show (DESIGN.md §6.1).
            Self::Core(picos_core::Error::NoPreview) => "noPreview",
            // An HEIC file without a decoder on this system (DESIGN.md
            // §6.1).
            Self::Core(picos_core::Error::CodecMissing(_)) => "codecMissing",
            // Downloading models (DESIGN.md §6.8).
            Self::Model(ModelError::Offline { .. }) => "offline",
            Self::Model(ModelError::Damaged { .. }) => "damaged",
            Self::Model(ModelError::DiskFull) => "diskFull",
            Self::Model(ModelError::NotWritable(_)) => "denied",
            Self::Model(ModelError::Io(_)) => "io",
            Self::Model(ModelError::Cancelled)
            | Self::Ocr(OcrError::Cancelled)
            | Self::Upscale(UpscaleError::Cancelled)
            | Self::Cancelled => "cancelled",
            // ONNX Runtime or a model would not load or run: a damaged
            // install, or a library this system cannot load.
            Self::Runtime(_) | Self::Ocr(_) => "ocr",
            // The same for AI upscale (DESIGN.md §6.8).
            Self::Upscale(
                UpscaleError::RuntimeNotLoaded
                | UpscaleError::Model { .. }
                | UpscaleError::Inference(_)
                | UpscaleError::Output { .. }
                | UpscaleError::Resize(_),
            ) => "upscale",
            // Updating picos (DESIGN.md §10.4): the release could not be
            // reached, or it did not pass its checks or would not install.
            Self::Update(error) => crate::update::error_kind(error),
            // The UI builds operations from the document's size, so one that
            // does not fit is a bug, not something the user can fix.
            Self::Task(_)
            | Self::UnknownImage(_)
            | Self::Clipboard(_)
            | Self::Reveal(_)
            | Self::NoCapture
            | Self::NotWebAddress
            | Self::NoPin
            | Self::NoUpdate
            | Self::Core(picos_core::Error::InvalidEdit(_) | picos_core::Error::Encode(_))
            // The UI refuses sizes past the limits before it asks.
            | Self::Upscale(UpscaleError::TooLarge { .. })
            // The UI offers only what the catalog has for this platform.
            | Self::Model(
                ModelError::Unknown { .. }
                | ModelError::NotPublished { .. }
                | ModelError::Unsupported { .. }
                | ModelError::NotInstalled { .. },
            ) => "internal",
        };
        let hint = match self {
            Self::Core(picos_core::Error::CodecMissing(hint)) => Some(match hint {
                picos_core::CodecHint::HeifImageExtensions => "heifImageExtensions",
                picos_core::CodecHint::HevcVideoExtensions => "hevcVideoExtensions",
                picos_core::CodecHint::Libheif => "libheif",
                picos_core::CodecHint::LibheifHevc => "libheifHevc",
                picos_core::CodecHint::NoDecoder => "noDecoder",
            }),
            _ => None,
        };
        Wire {
            kind,
            message: self.to_string(),
            hint,
        }
        .serialize(serializer)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedImage {
    /// Opaque ID for `picos://` URLs.
    pub id: u64,
    pub path: String,
    pub name: String,
    pub info: ImageInfo,
    /// Whether the webview can show the original file itself.
    pub webview_native: bool,
}

impl OpenedImage {
    /// What the UI learns about the registered image `id`.
    pub fn new(id: u64, entry: &Entry) -> Self {
        Self {
            id,
            name: file_name(&entry.path),
            path: entry.path.to_string_lossy().into_owned(),
            webview_native: entry.shows_original(),
            info: entry.info.clone(),
        }
    }
}

/// Reads an image's metadata and registers it for the `picos://` protocol.
#[tauri::command]
pub async fn open_image(
    path: String,
    registry: State<'_, Registry>,
    grants: State<'_, PathGrants>,
) -> Result<OpenedImage, CommandError> {
    let path = PathBuf::from(path);
    grants.require_read(&path)?;
    let probe_path = path.clone();
    let grants_bg = grants.inner().clone();
    let (info, modified, motion_source) = tauri::async_runtime::spawn_blocking(move || {
        let (info, motion_source) =
            picos_core::probe_file_with_motion_filter(&probe_path, |sidecar| {
                grants_bg.require_read(sidecar).is_ok()
            })?;
        let modified = std::fs::metadata(&probe_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        Ok::<_, picos_core::Error>((info, modified, motion_source))
    })
    .await??;

    let id = registry.register(&path, info, modified, motion_source);
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    Ok(OpenedImage::new(id, &entry))
}

/// Reads what the info panel shows about an opened image: pixel layout,
/// color profile, frame count, and EXIF summary.
#[tauri::command]
pub async fn image_metadata(
    id: u64,
    registry: State<'_, Registry>,
) -> Result<picos_core::metadata::Metadata, CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let metadata = tauri::async_runtime::spawn_blocking(move || {
        picos_core::metadata::read_metadata(&entry.path)
    })
    .await??;
    Ok(metadata)
}

#[derive(Debug, Serialize)]
pub struct FolderEntry {
    pub path: String,
    pub name: String,
    /// Opaque ID of this version of the file's thumbnail, for
    /// `picos://…/thumb/{id}`. A file that changes gets a new one.
    pub thumb: u64,
    /// Whether this entry is a standalone video file (matched by extension).
    pub video: bool,
}

#[derive(Debug, Serialize)]
pub struct FolderListing {
    pub entries: Vec<FolderEntry>,
    /// Position of the requested file in `entries`, if it is listed.
    pub index: Option<usize>,
}

/// Lists the images next to `path`, or inside it when `path` is a folder,
/// in natural order, and registers each one's thumbnail.
#[tauri::command]
pub async fn list_folder(
    path: String,
    thumbnails: State<'_, Thumbnails>,
    grants: State<'_, PathGrants>,
) -> Result<FolderListing, CommandError> {
    grants.require_list_folder(Path::new(&path))?;
    let grants_bg = grants.inner().clone();
    let (sources, index) = tauri::async_runtime::spawn_blocking(move || {
        let path = Path::new(&path);
        let allow_sidecar = |sidecar: &Path| grants_bg.require_read(sidecar).is_ok();
        let (paths, index) = if path.is_dir() {
            (
                picos_core::folder::list_images_with_filter(path, allow_sidecar)?,
                None,
            )
        } else {
            picos_core::folder::siblings_with_filter(path, allow_sidecar)?
        };
        Ok::<_, picos_core::Error>((Source::stat_all(paths), index))
    })
    .await??;
    let entries = sources
        .into_iter()
        .map(|source| {
            let video = picos_core::ImageFormat::from_path(&source.path)
                .is_some_and(picos_core::ImageFormat::is_video);
            FolderEntry {
                name: file_name(&source.path),
                path: source.path.to_string_lossy().into_owned(),
                thumb: thumbnails.register(source),
                video,
            }
        })
        .collect();
    Ok(FolderListing { entries, index })
}

/// File extensions picos can open, for the file dialog's filter.
#[tauri::command]
pub fn supported_extensions() -> Vec<&'static str> {
    picos_core::format::supported_extensions().collect()
}

/// The last component of `path`, for display.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use super::*;

    fn kind(error: CommandError) -> String {
        serde_json::to_value(error).unwrap()["kind"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn refused_access_is_told_apart_from_other_io_errors() {
        let denied = || Error::from(ErrorKind::PermissionDenied);
        assert_eq!(kind(CommandError::Io(denied())), "denied");
        assert_eq!(kind(picos_core::Error::Io(denied()).into()), "denied");
        assert_eq!(
            kind(CommandError::Io(Error::from(ErrorKind::NotFound))),
            "io"
        );
        let format = picos_core::ImageFormat::Gif;
        assert_eq!(kind(CommandError::NotWritable(format)), "unsupportedFormat");
    }

    #[test]
    fn a_missing_codec_says_what_to_install() {
        let error = picos_core::Error::CodecMissing(picos_core::CodecHint::HevcVideoExtensions);
        let wire = serde_json::to_value(CommandError::from(error)).unwrap();
        assert_eq!(wire["kind"], "codecMissing");
        assert_eq!(wire["hint"], "hevcVideoExtensions");
        // Other errors carry no hint.
        let wire = serde_json::to_value(CommandError::NoCapture).unwrap();
        assert!(wire.get("hint").is_none());
    }
}
