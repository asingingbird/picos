//! Commands the UI calls with `invoke`. They carry small JSON only; pixels
//! go through the `picos://` protocol.

use std::path::{Path, PathBuf};

use picos_core::ImageInfo;
use serde::{Serialize, Serializer};
use tauri::State;

use crate::registry::Registry;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Core(#[from] picos_core::Error),
    #[error("background task failed: {0}")]
    Task(#[from] tauri::Error),
}

/// Sent to the UI as `{ kind, message }` so it can show a localized message.
impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            kind: &'a str,
            message: String,
        }
        let kind = match self {
            Self::Core(picos_core::Error::UnsupportedFormat) => "unsupportedFormat",
            Self::Core(picos_core::Error::Io(_)) => "io",
            Self::Core(picos_core::Error::Decode(_) | picos_core::Error::Resize(_)) => "decode",
            Self::Task(_) => "internal",
        };
        Wire {
            kind,
            message: self.to_string(),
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
    /// Whether the webview can decode the original file itself.
    pub webview_native: bool,
}

/// Reads an image's metadata and registers it for the `picos://` protocol.
#[tauri::command]
pub async fn open_image(
    path: String,
    registry: State<'_, Registry>,
) -> Result<OpenedImage, CommandError> {
    let path = PathBuf::from(path);
    let probe_path = path.clone();
    let (info, modified) = tauri::async_runtime::spawn_blocking(move || {
        let info = picos_core::probe_file(&probe_path)?;
        let modified = std::fs::metadata(&probe_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        Ok::<_, picos_core::Error>((info, modified))
    })
    .await??;

    let id = registry.register(&path, info.clone(), modified);
    Ok(OpenedImage {
        id,
        name: file_name(&path),
        path: path.to_string_lossy().into_owned(),
        webview_native: info.format.webview_native(),
        info,
    })
}

#[derive(Debug, Serialize)]
pub struct FolderEntry {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct FolderListing {
    pub entries: Vec<FolderEntry>,
    /// Position of the requested file in `entries`, if it is listed.
    pub index: Option<usize>,
}

/// Lists the images next to `path`, or inside it when `path` is a folder,
/// in natural order.
#[tauri::command]
pub async fn list_folder(path: String) -> Result<FolderListing, CommandError> {
    let (paths, index) = tauri::async_runtime::spawn_blocking(move || {
        let path = Path::new(&path);
        if path.is_dir() {
            picos_core::folder::list_images(path).map(|paths| (paths, None))
        } else {
            picos_core::folder::siblings(path)
        }
    })
    .await??;
    let entries = paths
        .into_iter()
        .map(|path| FolderEntry {
            name: file_name(&path),
            path: path.to_string_lossy().into_owned(),
        })
        .collect();
    Ok(FolderListing { entries, index })
}

/// File extensions picos can open, for the file dialog's filter.
#[tauri::command]
pub fn supported_extensions() -> Vec<&'static str> {
    picos_core::format::supported_extensions().collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
