//! The installed artifacts on disk, and downloading them (DESIGN.md §6.8).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use ureq::Agent;

use super::mirror::{self, Failure, Probe};
use super::{Artifact, ArtifactFile, Catalog, ModelError, Site};

/// The file that records an artifact's files as verified.
const MARKER: &str = ".verified";
/// How often a download reports progress at most, besides when each file
/// completes.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// What is on disk of an artifact. Telling reads file sizes and a small
/// marker written after the SHA-256 check, never the files themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    /// Every file is in place and was verified; `total` bytes in all.
    Installed { total: u64 },
    /// `bytes` of `total` are on disk, and a download resumes from them.
    Partial { bytes: u64, total: u64 },
    /// Nothing is on disk; downloading it takes `total` bytes.
    Missing { total: u64 },
}

/// How far a download is, in bytes over every artifact it fetches.
/// Bytes already on disk when it starts count as done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// What a finished download did, for the app's log.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadReport {
    /// Bytes that came over the network.
    pub fetched: u64,
    /// The sites that sent them, in the order they were first used.
    pub sites: Vec<Site>,
    /// What measuring the sites found; empty when nothing was fetched.
    pub probes: Vec<Probe>,
}

/// The models folder: what is installed, downloading, and deleting.
pub struct Store {
    root: PathBuf,
    catalog: Catalog,
    /// Held while downloading or deleting, so two never write the same
    /// files at once.
    busy: Mutex<()>,
}

impl Store {
    /// The store at `root` (the app passes `<data dir>/models`), with the
    /// built-in catalog. Nothing is read or created until it is used.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_catalog(root, Catalog::builtin())
    }

    /// The store at `root` with another catalog.
    pub fn with_catalog(root: impl Into<PathBuf>, catalog: Catalog) -> Self {
        Self {
            root: root.into(),
            catalog,
            busy: Mutex::new(()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// What is on disk of an artifact.
    pub fn status(&self, id: &str) -> Result<Status, ModelError> {
        let artifact = self.catalog.get(id)?;
        let files = artifact.files()?;
        let dir = self.dir(artifact);
        let total = files.iter().map(|file| file.size).sum();
        if is_verified(&dir, files) {
            return Ok(Status::Installed { total });
        }
        let bytes: u64 = files.iter().map(|file| bytes_on_disk(&dir, file)).sum();
        Ok(if bytes == 0 {
            Status::Missing { total }
        } else {
            // Without `.verified`, the artifact is not installed even if its
            // unverified files/parts sum to `total`; keep `bytes < total` so
            // callers never mistake an unverified state for `Installed`.
            Status::Partial {
                bytes: bytes.min(total.saturating_sub(1)),
                total,
            }
        })
    }

    /// The paths of an installed artifact's files, in catalog order and
    /// named as on the mirror.
    pub fn installed_files(&self, id: &str) -> Result<Vec<PathBuf>, ModelError> {
        let artifact = self.catalog.get(id)?;
        let files = artifact.files()?;
        let dir = self.dir(artifact);
        if !is_verified(&dir, files) {
            return Err(ModelError::NotInstalled { id: id.to_owned() });
        }
        Ok(files.iter().map(|file| dir.join(&file.name)).collect())
    }

    /// The paths of an installed artifact's files, after re-verifying each
    /// file's size and SHA-256 digest against the compiled-in catalog. Used
    /// before dynamically loading executable libraries (e.g. ONNX Runtime)
    /// from user-writable AppData.
    pub fn verified_installed_files(&self, id: &str) -> Result<Vec<PathBuf>, ModelError> {
        let artifact = self.catalog.get(id)?;
        let files = artifact.files()?;
        let dir = self.dir(artifact);
        if !is_verified(&dir, files) {
            return Err(ModelError::NotInstalled { id: id.to_owned() });
        }
        let mut paths = Vec::with_capacity(files.len());
        for file in files {
            let path = dir.join(&file.name);
            let ok = fs::metadata(&path).is_ok_and(|meta| meta.len() == file.size)
                && has_digest(&path, &file.sha256)?;
            if !ok {
                return Err(ModelError::Damaged {
                    file: file.name.clone(),
                    site: file
                        .sources
                        .first()
                        .map_or(Site::ModelScopeAi, |source| source.site),
                });
            }
            paths.push(path);
        }
        Ok(paths)
    }

    /// Deletes every version of an artifact, partial downloads included.
    /// Waits for a running download to finish, so cancel it first.
    pub fn delete(&self, id: &str) -> Result<(), ModelError> {
        let artifact = self.catalog.get(id)?;
        let _busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        self.delete_artifact_locked(artifact)
    }

    /// Deletes every artifact in `ids`, and then — while still holding the
    /// exclusive store lock — removes `runtime_id` (or writes `remove_marker`
    /// when `runtime_loaded`) if no other non-runtime artifact remains on disk.
    pub fn delete_and_release_runtime(
        &self,
        ids: &[&str],
        runtime_id: &str,
        runtime_loaded: bool,
        remove_marker: &Path,
    ) -> Result<(), ModelError> {
        let artifacts: Vec<&Artifact> = ids
            .iter()
            .map(|id| self.catalog.get(id))
            .collect::<Result<_, _>>()?;
        let runtime = self.catalog.get(runtime_id)?;
        let _busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        for artifact in artifacts {
            self.delete_artifact_locked(artifact)?;
        }
        let used = self
            .catalog
            .artifacts()
            .iter()
            .filter(|artifact| artifact.id != runtime_id)
            .any(|artifact| {
                self.status(&artifact.id)
                    .is_ok_and(|status| !matches!(status, Status::Missing { .. }))
            });
        if !used {
            if runtime_loaded {
                fs::create_dir_all(&self.root)?;
                fs::write(remove_marker, b"")?;
            } else {
                self.delete_artifact_locked(runtime)?;
            }
        }
        Ok(())
    }

    fn delete_artifact_locked(&self, artifact: &Artifact) -> Result<(), ModelError> {
        let mut dir = self.root.clone();
        dir.extend(artifact.id.split('/'));
        match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        // Folders the id leaves empty, such as `ocr/`, go too.
        let mut parent = dir.parent();
        while let Some(folder) = parent
            && folder != self.root
            && folder.starts_with(&self.root)
            && fs::remove_dir(folder).is_ok()
        {
            parent = folder.parent();
        }
        Ok(())
    }

    /// Downloads the artifacts that are not installed yet, blocking until
    /// they are (the app runs this on a blocking thread).
    ///
    /// Every artifact is checked first, so one that cannot be downloaded
    /// fails the call before any byte is fetched. The two sites are then
    /// measured with a small ranged request each, and files come from the
    /// faster one. A dropped connection moves on to the other site,
    /// resuming the same `.part` there; the download gives up once every
    /// site has failed in a row without sending a byte. A file that arrives
    /// whole but with the wrong size or SHA-256 is deleted and fails the
    /// call without trying the other site.
    ///
    /// Setting `cancel` stops it within a read (at most 20 s on a stalled
    /// connection) and keeps the `.part`, so the next call resumes it.
    pub fn download(
        &self,
        ids: &[&str],
        progress: impl Fn(Progress),
        cancel: &AtomicBool,
    ) -> Result<DownloadReport, ModelError> {
        self.download_with_prepare(ids, || Ok(()), progress, cancel)
    }

    /// Like [`download`], but runs `prepare` after acquiring the exclusive
    /// store lock (and checking `cancel`) so runtime-retention markers cannot
    /// race with concurrent deletions.
    pub fn download_with_prepare(
        &self,
        ids: &[&str],
        prepare: impl FnOnce() -> io::Result<()>,
        progress: impl Fn(Progress),
        cancel: &AtomicBool,
    ) -> Result<DownloadReport, ModelError> {
        let _busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        if cancel.load(Ordering::Relaxed) {
            return Err(ModelError::Cancelled);
        }
        prepare()?;
        let mut pending: Vec<(&Artifact, &[ArtifactFile], PathBuf)> = Vec::new();
        for id in ids {
            let artifact = self.catalog.get(id)?;
            let files = artifact.files()?;
            let dir = self.dir(artifact);
            if !pending.iter().any(|(other, ..)| other.id == artifact.id)
                && !is_verified(&dir, files)
            {
                pending.push((artifact, files, dir));
            }
        }
        let mut report = DownloadReport::default();
        if pending.is_empty() {
            return Ok(report);
        }

        let mut counted: Vec<u64> = pending
            .iter()
            .flat_map(|(_, files, dir)| files.iter().map(|file| bytes_on_disk(dir, file)))
            .collect();
        let mut meter = Meter {
            report: &progress,
            total: pending
                .iter()
                .flat_map(|(_, files, _)| *files)
                .map(|file| file.size)
                .sum(),
            last: None,
        };
        meter.update(&counted, true);

        let agent = mirror::agent();
        // Decided by measuring the sites just before the first byte is
        // fetched; a site that drops a connection moves to the back.
        let mut order: Option<Vec<Site>> = None;
        let mut slot = 0;
        for (_, files, dir) in &pending {
            fs::create_dir_all(dir)?;
            for file in *files {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ModelError::Cancelled);
                }
                let path = dir.join(&file.name);
                let part = dir.join(format!("{}.part", file.name));
                // A file in place without the marker, or a whole part left
                // from before, is checked as it is; one that fails was not
                // fetched now, so it is fetched again.
                if fs::metadata(&path).is_ok_and(|meta| meta.len() == file.size)
                    && has_digest(&path, &file.sha256)?
                {
                    counted[slot] = file.size;
                    slot += 1;
                    continue;
                }
                remove_if_present(&path)?;
                if fs::metadata(&part).is_ok_and(|meta| meta.len() == file.size)
                    && !has_digest(&part, &file.sha256)?
                {
                    remove_if_present(&part)?;
                }
                if !fs::metadata(&part).is_ok_and(|meta| meta.len() == file.size) {
                    let order = match &mut order {
                        Some(order) => order,
                        None => {
                            let (ranked, probes) =
                                mirror::rank(&agent, &file.sources, file.size, cancel);
                            if cancel.load(Ordering::Relaxed) {
                                return Err(ModelError::Cancelled);
                            }
                            report.probes = probes;
                            order.insert(ranked)
                        }
                    };
                    let mut on_bytes = |bytes| {
                        counted[slot] = bytes;
                        meter.update(&counted, false);
                    };
                    let site = fetch_file(
                        &agent,
                        file,
                        &part,
                        order,
                        cancel,
                        &mut on_bytes,
                        &mut report,
                    )?;
                    if !has_digest(&part, &file.sha256)? {
                        remove_if_present(&part)?;
                        return Err(ModelError::Damaged {
                            file: file.name.clone(),
                            site,
                        });
                    }
                }
                fs::rename(&part, &path)?;
                counted[slot] = file.size;
                meter.update(&counted, true);
                slot += 1;
            }
            write_marker(dir, files)?;
        }
        meter.update(&counted, true);
        Ok(report)
    }

    /// `<root>/<id>/<version>`, the id's `/` making folders.
    fn dir(&self, artifact: &Artifact) -> PathBuf {
        let mut dir = self.root.clone();
        dir.extend(artifact.id.split('/'));
        dir.push(&artifact.version);
        dir
    }
}

/// Fetches one file into `part`, from the first site in `order` and on to
/// the next whenever a connection fails, and returns the site that
/// finished it.
fn fetch_file(
    agent: &Agent,
    file: &ArtifactFile,
    part: &Path,
    order: &mut [Site],
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
    report: &mut DownloadReport,
) -> Result<Site, ModelError> {
    let mut note = |site: Site, received: u64| {
        report.fetched += received;
        if received > 0 && !report.sites.contains(&site) {
            report.sites.push(site);
        }
    };
    // Failures in a row that did not advance the `.part` file past its
    // previous high-water length. Checking high-water progress (plus a total
    // attempt cap) prevents an infinite retry loop when a server ignores
    // `Range` (`200 OK`, truncating `.part` to 0) and drops mid-transfer.
    let mut high_water = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
    let max_attempts = (order.len().saturating_mul(8)).max(16);
    let mut attempts = 0usize;
    let mut stalls = 0usize;
    let mut last_error = None;
    while stalls < order.len() && attempts < max_attempts {
        if cancel.load(Ordering::Relaxed) {
            return Err(ModelError::Cancelled);
        }
        attempts += 1;
        let site = order[0];
        let Some(source) = file.sources.iter().find(|source| source.site == site) else {
            order.rotate_left(1);
            stalls += 1;
            continue;
        };
        match mirror::fetch(agent, &source.url, part, file.size, cancel, on_bytes) {
            Ok(received) => {
                note(site, received);
                return Ok(site);
            }
            Err(Failure::Network { detail, received }) => {
                note(site, received);
                let current_len = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
                if current_len > high_water {
                    high_water = current_len;
                    stalls = 0;
                } else {
                    stalls += 1;
                }
                order.rotate_left(1);
                last_error = Some(format!("{site}: {detail}"));
            }
            Err(Failure::Oversized) => {
                remove_if_present(part)?;
                return Err(ModelError::Damaged {
                    file: file.name.clone(),
                    site,
                });
            }
            Err(Failure::Fatal(error)) => return Err(error),
        }
    }
    Err(ModelError::Offline {
        detail: last_error.unwrap_or_else(|| format!("no site has {}", file.name)),
    })
}

/// Reports progress at most every [`PROGRESS_INTERVAL`], unless forced.
struct Meter<'a, F> {
    report: &'a F,
    total: u64,
    last: Option<Instant>,
}

impl<F: Fn(Progress)> Meter<'_, F> {
    fn update(&mut self, counted: &[u64], force: bool) {
        if force
            || self
                .last
                .is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL)
        {
            (self.report)(Progress {
                done: counted.iter().sum(),
                total: self.total,
            });
            self.last = Some(Instant::now());
        }
    }
}

/// Whether the marker lists exactly these files and each has its size.
fn is_verified(dir: &Path, files: &[ArtifactFile]) -> bool {
    fs::read_to_string(dir.join(MARKER)).is_ok_and(|text| text == marker_text(files))
        && files.iter().all(|file| {
            fs::metadata(dir.join(&file.name)).is_ok_and(|meta| meta.len() == file.size)
        })
}

fn marker_text(files: &[ArtifactFile]) -> String {
    files
        .iter()
        .map(|file| format!("{} {} {}\n", file.sha256, file.size, file.name))
        .collect()
}

/// Writes the marker whole or not at all.
fn write_marker(dir: &Path, files: &[ArtifactFile]) -> io::Result<()> {
    let temporary = dir.join(format!("{MARKER}.tmp"));
    let mut file = File::create(&temporary)?;
    file.write_all(marker_text(files).as_bytes())?;
    file.sync_all()?;
    fs::rename(temporary, dir.join(MARKER))
}

/// The bytes of a file on disk: all of them when it is in place at its
/// size, else what its `.part` holds.
fn bytes_on_disk(dir: &Path, file: &ArtifactFile) -> u64 {
    let len = |path: PathBuf| fs::metadata(path).ok().map(|meta| meta.len());
    if len(dir.join(&file.name)) == Some(file.size) {
        return file.size;
    }
    len(dir.join(format!("{}.part", file.name)))
        .filter(|&bytes| bytes <= file.size)
        .unwrap_or(0)
}

fn has_digest(path: &Path, sha256: &str) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    Ok(digest.len() * 2 == sha256.len()
        && digest
            .iter()
            .zip(sha256.as_bytes().as_chunks::<2>().0)
            .all(|(byte, hex)| {
                hex[0].to_ascii_lowercase() == HEX[usize::from(byte >> 4)]
                    && hex[1].to_ascii_lowercase() == HEX[usize::from(byte & 0xf)]
            }))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unverified_full_size_files_report_partial_below_total() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let artifact = store.catalog().artifacts().first().unwrap();
        let files = artifact.files().unwrap();
        let target_dir = store.dir(artifact);
        fs::create_dir_all(&target_dir).unwrap();
        for file in files {
            // Create a sparse or exact-length file without `.verified`.
            let f = File::create(target_dir.join(&file.name)).unwrap();
            f.set_len(file.size).unwrap();
        }
        let status = store.status(&artifact.id).unwrap();
        match status {
            Status::Partial { bytes, total } => {
                assert!(bytes < total, "unverified artifact must have bytes < total");
            }
            other => panic!("expected Partial for unverified artifact, got {other:?}"),
        }
    }
}
