//! Batch convert, resize, and rename (DESIGN.md §6.10). The sheet's preview
//! is planned from the files' headers (`picos_core::batch::plan`); a run,
//! or a dry run, is a job on a worker thread that reports each file as it
//! goes and stops when cancelled. Every result is written through
//! `export::write_image_file`, so a file is either whole or not there, and
//! a name already in the folder is replaced only when the user said so.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use picos_core::batch::{
    self, BatchOptions, Conflict, Existing, Issue, PlanError, PlanItem, Rules, Source, Unreadable,
};
use picos_core::render;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::commands::CommandError;
use crate::export::write_image_file;
use crate::grants::PathGrants;

/// What the batch sheet keeps between calls.
#[derive(Default)]
pub struct Batch {
    /// Header facts of the files the last plan covered, so typing in the
    /// pattern does not read every header again.
    probed: Mutex<HashMap<PathBuf, Probed>>,
    /// Stops the running job; a newer job gets a fresh one.
    cancel: Mutex<Arc<AtomicBool>>,
    /// Serializes `batch_run` jobs so a new run waits for a cancelled job's
    /// current file to unwind before touching the output folder.
    running: Mutex<()>,
    /// What Reveal Folder shows: the last run's first result, or its folder.
    reveal: Mutex<Option<PathBuf>>,
}

/// A file's header facts and the length and modification time they were
/// read at, which must still match for them to be used again.
struct Probed {
    stamp: Option<(u64, Option<SystemTime>)>,
    source: Result<Source, Unreadable>,
}

impl Batch {
    /// What each of `paths` is. Files read before and unchanged since are
    /// not read again; files not in `paths` are forgotten. EXIF/mtime date
    /// lookup is deferred until `needs_date` is true.
    fn sources(&self, paths: &[PathBuf], needs_date: bool) -> Vec<Result<Source, Unreadable>> {
        let mut probed = self.probed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut kept = HashMap::with_capacity(paths.len());
        let sources = paths
            .iter()
            .map(|path| {
                let stamp = fs::metadata(path)
                    .ok()
                    .map(|metadata| (metadata.len(), metadata.modified().ok()));
                let entry = match probed.remove(path) {
                    Some(mut entry) if stamp.is_some() && entry.stamp == stamp => {
                        if needs_date
                            && let Ok(source) = &mut entry.source
                            && source.date.is_none()
                        {
                            match batch::probe_date(path) {
                                Ok(date) => source.date = Some(date),
                                Err(error) => {
                                    entry.source = Err(Unreadable {
                                        path: path.clone(),
                                        message: error.to_string(),
                                    });
                                }
                            }
                        }
                        entry
                    }
                    _ => Probed {
                        stamp,
                        source: batch::probe_with_date(path, needs_date).map_err(|error| {
                            Unreadable {
                                path: path.clone(),
                                message: error.to_string(),
                            }
                        }),
                    },
                };
                let source = entry.source.clone();
                kept.insert(path.clone(), entry);
                source
            })
            .collect();
        *probed = kept;
        sources
    }

    /// The results of `paths` as `options` say, in `folder`, or by default
    /// in `picos-batch` beside the first file.
    fn plan(
        &self,
        paths: &[PathBuf],
        options: &BatchOptions,
        folder: Option<PathBuf>,
    ) -> BatchPlan {
        let folder = folder.or_else(|| Some(paths.first()?.parent()?.join(batch::DEFAULT_FOLDER)));
        let Some(folder) = folder else {
            return BatchPlan {
                folder: None,
                error: None,
                items: Vec::new(),
            };
        };
        let rules = Rules::native();
        let pattern = match batch::Pattern::parse(&options.pattern, rules) {
            Ok(pattern) => pattern,
            Err(error) => {
                return BatchPlan {
                    folder: Some(folder),
                    error: Some(error),
                    items: Vec::new(),
                };
            }
        };
        let existing = Existing::read(&folder, rules);
        let sources = self.sources(paths, pattern.needs_date());
        let (items, error) = match batch::plan(&sources, options, &folder, &existing, rules) {
            Ok(items) => (items, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        BatchPlan {
            folder: Some(folder),
            error,
            items,
        }
    }

    /// A cancel flag for a new job, cancelling the one before.
    fn begin(&self) -> Arc<AtomicBool> {
        let fresh = Arc::new(AtomicBool::new(false));
        let mut cancel = self.cancel.lock().unwrap_or_else(PoisonError::into_inner);
        cancel.store(true, Ordering::Relaxed);
        *cancel = Arc::clone(&fresh);
        fresh
    }
}

/// The sheet's preview. Serializes to `BatchPlan` in `app/src/lib/ipc/api.ts`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPlan {
    /// Where results go; `None` without a file to put them beside.
    folder: Option<PathBuf>,
    /// Why the options can name or size nothing; `items` is empty then.
    error: Option<PlanError>,
    items: Vec<PlanItem>,
}

/// Why one file failed, for the UI to explain: `kind` picks the message
/// (`unsupportedFormat`, `decode`, `denied`, `diskFull`, `io`, `plan`, or
/// `other`), and `message` is the error in English, shown as detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    kind: &'static str,
    message: String,
}

impl Failure {
    /// A file the plan already found cannot be written as planned; the UI
    /// does not start a run then, so this means the files changed since.
    fn plan(issue: &Issue) -> Self {
        Self {
            kind: "plan",
            message: format!("{issue:?}"),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        let kind = match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => "denied",
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "diskFull",
            _ => "io",
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

impl From<picos_core::Error> for Failure {
    fn from(error: picos_core::Error) -> Self {
        let kind = match error {
            picos_core::Error::Io(error) => return error.into(),
            picos_core::Error::UnsupportedFormat => "unsupportedFormat",
            picos_core::Error::Decode(_) | picos_core::Error::Resize(_) => "decode",
            _ => "other",
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

/// What became of one file. Serializes with a `kind` tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    /// Written to `path`, over a file of that name when `replaced`.
    Done {
        path: PathBuf,
        replaced: bool,
    },
    /// A dry run decoded it and would write it to `path`; `exists` when a
    /// file of that name is there, which the run asks about.
    Checked {
        path: PathBuf,
        exists: bool,
    },
    /// A file of that name is at `path`, and the user chose Skip.
    Skipped {
        path: PathBuf,
    },
    Failed {
        reason: Failure,
    },
    /// Cancelled while this file was being made; nothing of it was written.
    Cancelled,
}

/// What a job reports as it goes, through the command's channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    /// Started on the file at `index` of the batch.
    Started {
        index: usize,
    },
    Finished {
        index: usize,
        outcome: Outcome,
    },
}

/// What a job did. Serializes to `BatchSummary` in `api.ts`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    folder: Option<PathBuf>,
    /// Each file's outcome in order; `None` for files a cancel left unstarted.
    outcomes: Vec<Option<Outcome>>,
    cancelled: bool,
}

/// One run of a batch, or a dry run.
struct Job<'a> {
    items: &'a [PlanItem],
    options: &'a BatchOptions,
    folder: &'a Path,
    conflict: Conflict,
    dry_run: bool,
    rules: Rules,
}

impl Job<'_> {
    /// Makes each result in turn, telling `report` as it starts and ends
    /// one, until done or until `cancel` is set.
    fn run(&self, cancel: &AtomicBool, mut report: impl FnMut(Event)) -> Summary {
        let mut outcomes = vec![None; self.items.len()];
        let mut cancelled = false;
        let unusable = self.prepare().err().map(Failure::from);
        let mut existing = Existing::read(self.folder, self.rules);
        // The batch's own names, which Keep Both's numbered names avoid.
        let mut taken: HashSet<String> = self
            .items
            .iter()
            .filter_map(|item| item.name.as_deref())
            .map(|name| self.rules.key(name))
            .collect();
        for (index, item) in self.items.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            report(Event::Started { index });
            let outcome = match &unusable {
                Some(reason) => Outcome::Failed {
                    reason: reason.clone(),
                },
                None => self.one(item, &mut existing, &mut taken, cancel),
            };
            cancelled = outcome == Outcome::Cancelled;
            outcomes[index] = Some(outcome.clone());
            report(Event::Finished { index, outcome });
            if cancelled {
                break;
            }
        }
        Summary {
            folder: Some(self.folder.to_owned()),
            outcomes,
            cancelled,
        }
    }

    /// Makes the folder; a dry run only checks that it could.
    fn prepare(&self) -> io::Result<()> {
        if self.dry_run {
            check_writable(self.folder)
        } else {
            fs::create_dir_all(self.folder)
        }
    }

    fn one(
        &self,
        item: &PlanItem,
        existing: &mut Existing,
        taken: &mut HashSet<String>,
        cancel: &AtomicBool,
    ) -> Outcome {
        let name = match (&item.issue, &item.name) {
            (None, Some(name)) => name.as_str(),
            (Some(issue), _) => return failed(Failure::plan(issue)),
            (None, None) => return failed(Failure::plan(&Issue::EmptyName)),
        };
        let exists = existing.has(name);
        if self.dry_run {
            return match render::decode_file(&item.source) {
                Ok(_) if cancel.load(Ordering::Relaxed) => Outcome::Cancelled,
                Ok(_) => Outcome::Checked {
                    path: self.folder.join(name),
                    exists,
                },
                Err(error) => failed(error.into()),
            };
        }
        let name = match (exists, self.conflict) {
            (true, Conflict::Skip) => {
                return Outcome::Skipped {
                    path: self.folder.join(name),
                };
            }
            (true, Conflict::KeepBoth) => {
                let free = batch::numbered(name, |candidate| {
                    taken.contains(&self.rules.key(candidate)) || existing.has(candidate)
                });
                taken.insert(self.rules.key(&free));
                free
            }
            (false, _) | (true, Conflict::Replace) => name.to_owned(),
        };
        let bytes = match batch::render(item, self.options) {
            Ok(bytes) => bytes,
            Err(error) => return failed(error.into()),
        };
        // A cancel during this file drops it before anything is written.
        if cancel.load(Ordering::Relaxed) {
            return Outcome::Cancelled;
        }
        let path = self.folder.join(&name);
        match write_image_file(&path, &bytes) {
            Ok(()) => {
                existing.insert(&name);
                Outcome::Done {
                    path,
                    replaced: exists && self.conflict == Conflict::Replace,
                }
            }
            Err(error) => failed(error.into()),
        }
    }
}

fn failed(reason: Failure) -> Outcome {
    Outcome::Failed { reason }
}

/// Whether picos can make files in `folder`, or, while it does not exist,
/// in the nearest folder above it, where a run would make it. The check
/// makes a temporary file there, which the OS removes as it is closed.
fn check_writable(folder: &Path) -> io::Result<()> {
    let mut nearest = folder;
    while !nearest.exists() {
        nearest = nearest
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder above it exists"))?;
    }
    if !nearest.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} is a file, not a folder", nearest.display()),
        ));
    }
    tempfile::tempfile_in(nearest).map(drop)
}

/// The results of `paths` as `options` say: names, sizes, and what stands
/// in the way, from the headers alone. `folder: None` puts them in
/// `picos-batch` beside the first file.
#[tauri::command]
pub async fn batch_plan<R: Runtime>(
    paths: Vec<PathBuf>,
    options: BatchOptions,
    folder: Option<PathBuf>,
    app: AppHandle<R>,
) -> Result<BatchPlan, CommandError> {
    let grants = app.state::<PathGrants>();
    grants.require_read_all(&paths)?;
    if let Some(dir) = folder.as_deref() {
        grants.require_write_folder(dir)?;
    }
    Ok(tauri::async_runtime::spawn_blocking(move || {
        app.state::<Batch>().plan(&paths, &options, folder)
    })
    .await?)
}

/// Runs the batch planned from the same arguments, or with `dry_run`
/// checks everything a run would without writing. `conflict` says what to
/// do with a name already in the folder; `on_progress` hears each file
/// start and end; [`batch_cancel`] stops the job before its next file is
/// written.
#[tauri::command]
pub async fn batch_run<R: Runtime>(
    paths: Vec<PathBuf>,
    options: BatchOptions,
    folder: Option<PathBuf>,
    conflict: Conflict,
    dry_run: bool,
    on_progress: Channel<Event>,
    app: AppHandle<R>,
) -> Result<Summary, CommandError> {
    let grants = app.state::<PathGrants>();
    grants.require_read_all(&paths)?;
    if let Some(dir) = folder.as_deref() {
        grants.require_write_folder(dir)?;
    }
    let cancel = app.state::<Batch>().begin();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Batch>();
        let _run_guard = state.running.lock().unwrap_or_else(PoisonError::into_inner);
        let plan = state.plan(&paths, &options, folder);
        let summary = match (&plan.folder, &plan.error) {
            (Some(folder), None) => Job {
                items: &plan.items,
                options: &options,
                folder,
                conflict,
                dry_run,
                rules: Rules::native(),
            }
            .run(&cancel, |event| {
                let _ = on_progress.send(event);
            }),
            // The UI runs nothing it cannot plan; the files changed since.
            (folder, error) => Summary {
                folder: folder.clone(),
                outcomes: vec![
                    Some(failed(Failure {
                        kind: "plan",
                        message: format!("{error:?}"),
                    }));
                    paths.len()
                ],
                cancelled: false,
            },
        };
        if !dry_run {
            if let Some(out_folder) = summary.folder.as_deref().filter(|folder| folder.is_dir()) {
                app.state::<PathGrants>().grant_read_folder(out_folder);
            }
            let first = summary.outcomes.iter().find_map(|outcome| match outcome {
                Some(Outcome::Done { path, .. }) => Some(path.clone()),
                _ => None,
            });
            *state.reveal.lock().unwrap_or_else(PoisonError::into_inner) =
                first.or_else(|| summary.folder.clone().filter(|folder| folder.is_dir()));
        }
        summary
    })
    .await?)
}

/// Stops the running job after the file it is on; that file is not written.
#[tauri::command]
pub fn batch_cancel(batch: State<'_, Batch>) {
    batch
        .cancel
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(true, Ordering::Relaxed);
}

/// Shows the last run's results in Finder, Explorer, or the file manager.
#[tauri::command]
pub async fn batch_reveal(batch: State<'_, Batch>) -> Result<(), CommandError> {
    let path = batch
        .reveal
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(path) = path {
        tauri::async_runtime::spawn_blocking(move || tauri_plugin_opener::reveal_item_in_dir(path))
            .await??;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use image::{GenericImageView, Rgb, RgbImage};
    use picos_core::ImageFormat;

    use super::*;

    /// PNGs of `sizes` named `a.png`, `b.png`, ... in `folder`.
    fn pngs(folder: &Path, sizes: &[(u32, u32)]) -> Vec<PathBuf> {
        sizes
            .iter()
            .zip('a'..)
            .map(|(&(width, height), letter)| {
                let path = folder.join(format!("{letter}.png"));
                RgbImage::from_fn(width, height, |x, y| Rgb([x as u8, y as u8, 90]))
                    .save(&path)
                    .unwrap();
                path
            })
            .collect()
    }

    fn options(json: &str) -> BatchOptions {
        serde_json::from_str(json).unwrap()
    }

    /// Plans `paths` and runs the job, telling `report` its events.
    fn run(
        paths: &[PathBuf],
        options: &BatchOptions,
        folder: Option<PathBuf>,
        conflict: Conflict,
        dry_run: bool,
        cancel: &AtomicBool,
        report: impl FnMut(Event),
    ) -> Summary {
        let plan = Batch::default().plan(paths, options, folder);
        assert_eq!(plan.error, None);
        let folder = plan.folder.unwrap();
        Job {
            items: &plan.items,
            options,
            folder: &folder,
            conflict,
            dry_run,
            rules: Rules::native(),
        }
        .run(cancel, report)
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    const TO_JPEG: &str = r#"{"format":"jpeg","quality":90,"keepMetadata":false,"resize":{"kind":"longEdge","pixels":32},"dontEnlarge":true,"pattern":"{n:2}-{name}","start":1}"#;

    #[test]
    fn pngs_become_resized_jpegs_in_a_folder_beside_them() {
        let dir = tempfile::tempdir().unwrap();
        let paths = pngs(dir.path(), &[(64, 32), (32, 64), (16, 16)]);
        let summary = run(
            &paths,
            &options(TO_JPEG),
            None,
            Conflict::Skip,
            false,
            &AtomicBool::new(false),
            |_| {},
        );
        let out = dir.path().join("picos-batch");
        assert_eq!(summary.folder.as_deref(), Some(out.as_path()));
        assert!(!summary.cancelled);
        assert_eq!(names_in(&out), ["01-a.jpg", "02-b.jpg", "03-c.jpg"]);
        for (name, size) in [
            ("01-a.jpg", (32, 16)),
            ("02-b.jpg", (16, 32)),
            ("03-c.jpg", (16, 16)),
        ] {
            let bytes = fs::read(out.join(name)).unwrap();
            assert_eq!(
                ImageFormat::detect(&bytes),
                Some(ImageFormat::Jpeg),
                "{name}"
            );
            assert_eq!(
                image::load_from_memory(&bytes).unwrap().dimensions(),
                size,
                "{name}"
            );
        }
        assert!(summary.outcomes.iter().all(|outcome| matches!(
            outcome,
            Some(Outcome::Done {
                replaced: false,
                ..
            })
        )));
    }

    #[test]
    fn a_cancel_during_a_file_leaves_nothing_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let paths = pngs(dir.path(), &[(64, 32), (64, 32), (64, 32)]);
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let summary = run(
            &paths,
            &options(TO_JPEG),
            None,
            Conflict::Skip,
            false,
            &cancel,
            |event| {
                // The user presses Cancel while the second file is being made.
                if event == (Event::Started { index: 1 }) {
                    cancel.store(true, Ordering::Relaxed);
                }
                events.push(event);
            },
        );
        assert!(summary.cancelled);
        assert!(matches!(summary.outcomes[0], Some(Outcome::Done { .. })));
        assert_eq!(summary.outcomes[1], Some(Outcome::Cancelled));
        assert_eq!(summary.outcomes[2], None);
        // No result, temporary file, or anything else of the second file.
        assert_eq!(names_in(&dir.path().join("picos-batch")), ["01-a.jpg"]);
        assert_eq!(events.len(), 4, "{events:?}");
        assert!(!events.contains(&Event::Started { index: 2 }));
    }

    #[test]
    fn a_name_in_the_folder_is_skipped_replaced_or_kept_beside() {
        let dir = tempfile::tempdir().unwrap();
        let paths = pngs(dir.path(), &[(20, 10)]);
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("a.png"), b"theirs").unwrap();
        fs::write(out.join("a (1).png"), b"theirs too").unwrap();
        let options = options(
            r#"{"format":"png","quality":90,"keepMetadata":true,"resize":{"kind":"none"},"dontEnlarge":true,"pattern":"{name}","start":1}"#,
        );
        let plan = Batch::default().plan(&paths, &options, Some(out.clone()));
        assert!(plan.items[0].exists);
        let cancel = AtomicBool::new(false);
        let go = |conflict| {
            run(
                &paths,
                &options,
                Some(out.clone()),
                conflict,
                false,
                &cancel,
                |_| {},
            )
        };

        let skipped = go(Conflict::Skip);
        assert_eq!(
            skipped.outcomes,
            [Some(Outcome::Skipped {
                path: out.join("a.png")
            })]
        );
        assert_eq!(fs::read(out.join("a.png")).unwrap(), b"theirs");

        let kept = go(Conflict::KeepBoth);
        let both = out.join("a (2).png");
        assert_eq!(
            kept.outcomes,
            [Some(Outcome::Done {
                path: both.clone(),
                replaced: false
            })]
        );
        assert_eq!(image::open(&both).unwrap().dimensions(), (20, 10));
        assert_eq!(fs::read(out.join("a.png")).unwrap(), b"theirs");
        assert_eq!(fs::read(out.join("a (1).png")).unwrap(), b"theirs too");

        let replaced = go(Conflict::Replace);
        assert_eq!(
            replaced.outcomes,
            [Some(Outcome::Done {
                path: out.join("a.png"),
                replaced: true
            })]
        );
        assert_eq!(
            image::open(out.join("a.png")).unwrap().dimensions(),
            (20, 10)
        );
        assert_eq!(names_in(&out), ["a (1).png", "a (2).png", "a.png"]);
    }

    #[test]
    fn a_dry_run_checks_every_file_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = pngs(dir.path(), &[(64, 32), (64, 64)]);
        // A header that reads, then pixels that stop short.
        let damaged = fs::read(&paths[1]).unwrap();
        fs::write(&paths[1], &damaged[..damaged.len() / 2]).unwrap();
        let cancel = AtomicBool::new(false);
        let summary = run(
            &paths,
            &options(TO_JPEG),
            None,
            Conflict::Skip,
            true,
            &cancel,
            |_| {},
        );
        let out = dir.path().join("picos-batch");
        assert_eq!(
            summary.outcomes[0],
            Some(Outcome::Checked {
                path: out.join("01-a.jpg"),
                exists: false
            })
        );
        assert!(
            matches!(&summary.outcomes[1], Some(Outcome::Failed { reason }) if reason.kind == "decode"),
            "{:?}",
            summary.outcomes[1]
        );
        assert!(!out.exists());
        assert_eq!(names_in(dir.path()), ["a.png", "b.png"]);

        // A folder that cannot be made fails every file, and says why.
        paths.truncate(1);
        let blocked = paths[0].join("inside");
        let summary = run(
            &paths,
            &options(TO_JPEG),
            Some(blocked),
            Conflict::Skip,
            true,
            &cancel,
            |_| {},
        );
        assert!(
            matches!(&summary.outcomes[0], Some(Outcome::Failed { reason }) if reason.kind == "io"),
            "{:?}",
            summary.outcomes[0]
        );
    }
}
