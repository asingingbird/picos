//! Recently opened files: `recent.json` in the data directory holds
//! `{ "version": 1, "paths": [...] }`, newest first, without duplicates,
//! at most [`LIMIT`] entries.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::commands::{CommandError, file_name};
use crate::grants::PathGrants;
use crate::profile;

/// Most files remembered.
pub const LIMIT: usize = 20;

/// Schema version written to the file.
const VERSION: u32 = 1;

const FILE_NAME: &str = "recent.json";

/// Mirrors `RecentFile` in `app/src/lib/ipc/api.ts`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct RecentFile {
    pub path: String,
    pub name: String,
}

/// The file's contents as written.
#[derive(Serialize)]
struct Stored {
    version: u32,
    paths: Vec<String>,
}

/// The recent-files list on disk. Updates read, change, and write the
/// file under one lock so two at the same moment cannot lose either.
pub struct RecentList {
    path: PathBuf,
    lock: Mutex<()>,
}

impl RecentList {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE_NAME),
            lock: Mutex::new(()),
        }
    }

    /// The stored paths, newest first. A missing or unreadable file is an
    /// empty list, and entries that are not strings are skipped.
    fn load(&self) -> Vec<String> {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        let Ok(stored) = serde_json::from_slice::<Value>(&bytes) else {
            return Vec::new();
        };
        stored
            .get("paths")
            .and_then(Value::as_array)
            .map(|paths| {
                paths
                    .iter()
                    .filter_map(Value::as_str)
                    .take(LIMIT)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn save(&self, paths: Vec<String>) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&Stored {
            version: VERSION,
            paths,
        })?;
        profile::write_atomically(&self.path, &bytes)
    }

    /// The remembered files that still exist, newest first. Missing ones
    /// stay remembered, since a removable drive may come back.
    pub fn existing(&self) -> Vec<RecentFile> {
        self.load()
            .into_iter()
            .filter(|path| Path::new(path).is_file())
            .map(|path| RecentFile {
                name: file_name(Path::new(&path)),
                path,
            })
            .collect()
    }

    /// Moves `path` to the front of the list.
    pub fn add(&self, path: String) -> io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.save(with_newest(self.load(), path))
    }

    pub fn clear(&self) -> io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.save(Vec::new())
    }
}

/// `paths` with `newest` first, its older entry removed, cut to [`LIMIT`].
fn with_newest(mut paths: Vec<String>, newest: String) -> Vec<String> {
    paths.retain(|path| *path != newest);
    paths.insert(0, newest);
    paths.truncate(LIMIT);
    paths
}

/// Recently opened files that still exist, newest first.
#[tauri::command]
pub async fn recent_files<R: Runtime>(
    app: AppHandle<R>,
    grants: State<'_, PathGrants>,
) -> Result<Vec<RecentFile>, CommandError> {
    let files =
        tauri::async_runtime::spawn_blocking(move || app.state::<RecentList>().existing()).await?;
    for file in &files {
        grants.grant_read_file(Path::new(&file.path));
    }
    Ok(files)
}

/// Remembers `path` as the most recently opened file.
#[tauri::command]
pub async fn add_recent<R: Runtime>(
    path: String,
    app: AppHandle<R>,
    grants: State<'_, PathGrants>,
) -> Result<(), CommandError> {
    grants.require_read(Path::new(&path))?;
    tauri::async_runtime::spawn_blocking(move || app.state::<RecentList>().add(path)).await??;
    Ok(())
}

/// Forgets every recently opened file.
#[tauri::command]
pub async fn clear_recent<R: Runtime>(app: AppHandle<R>) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || app.state::<RecentList>().clear()).await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn names(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("{index}.jpg")).collect()
    }

    #[test]
    fn newest_goes_first_without_duplicates() {
        let paths = with_newest(names(3), "1.jpg".to_owned());
        assert_eq!(paths, ["1.jpg", "0.jpg", "2.jpg"]);
        let paths = with_newest(paths, "new.jpg".to_owned());
        assert_eq!(paths, ["new.jpg", "1.jpg", "0.jpg", "2.jpg"]);
    }

    #[test]
    fn list_is_capped() {
        let paths = with_newest(names(LIMIT), "new.jpg".to_owned());
        assert_eq!(paths.len(), LIMIT);
        assert_eq!(paths[0], "new.jpg");
        assert_eq!(paths[LIMIT - 1], format!("{}.jpg", LIMIT - 2));
    }

    #[test]
    fn lists_only_files_that_exist_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        let list = RecentList::new(&dir.path().join("data"));
        assert!(list.existing().is_empty());

        let kept = dir.path().join("kept.png");
        let gone = dir.path().join("gone.png");
        std::fs::write(&kept, b"").unwrap();
        for path in [&gone, &kept] {
            list.add(path.to_string_lossy().into_owned()).unwrap();
        }
        assert_eq!(
            list.existing(),
            [RecentFile {
                path: kept.to_string_lossy().into_owned(),
                name: "kept.png".to_owned(),
            }]
        );
        // The missing file is still remembered.
        assert_eq!(list.load().len(), 2);

        let stored: Value = serde_json::from_slice(&std::fs::read(&list.path).unwrap()).unwrap();
        assert_eq!(stored["version"], 1);

        list.clear().unwrap();
        assert!(list.load().is_empty());
    }

    #[test]
    fn unreadable_file_is_an_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let list = RecentList::new(dir.path());
        std::fs::write(&list.path, "not json").unwrap();
        assert!(list.load().is_empty());

        std::fs::write(
            &list.path,
            json!({ "paths": [1, "a.jpg", null] }).to_string(),
        )
        .unwrap();
        assert_eq!(list.load(), ["a.jpg"]);

        list.add("b.jpg".to_owned()).unwrap();
        assert_eq!(list.load(), ["b.jpg", "a.jpg"]);
    }
}
