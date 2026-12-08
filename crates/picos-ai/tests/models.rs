//! Downloads from the model mirror, against local servers standing in for
//! the two ModelScope sites.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use picos_ai::models::{
    Artifact, ArtifactFile, Availability, Catalog, ModelError, Progress, Site, Source, Status,
    Store,
};
use sha2::{Digest, Sha256};

const ID: &str = "test/model";

/// How a stand-in site behaves.
#[derive(Clone, Default)]
struct Behavior {
    /// A wait before answering a probe, so the other site measures faster.
    probe_delay: Duration,
    /// The first download it serves stops after this many bytes.
    drop_after: Option<usize>,
    /// A pause after every 16 KiB of a download.
    pace: Option<Duration>,
    /// Serves the files with their last byte changed.
    corrupt: bool,
}

/// A stand-in site serving files by path, with `Range` support.
struct Server {
    base: String,
    /// Each request as `<file name> <Range or ->`.
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(files: &[(&str, &[u8])], behavior: Behavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let files: Arc<HashMap<String, Vec<u8>>> = Arc::new(
            files
                .iter()
                .map(|(name, bytes)| {
                    let mut bytes = bytes.to_vec();
                    if behavior.corrupt {
                        *bytes.last_mut().unwrap() ^= 0xff;
                    }
                    (format!("/{}", mirror_path(name)), bytes)
                })
                .collect(),
        );
        let log = Arc::new(Mutex::new(Vec::new()));
        let dropped = Arc::new(AtomicBool::new(false));
        let shared = (files, Arc::clone(&log), dropped, behavior);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (files, log, dropped, behavior) = shared.clone();
                thread::spawn(move || {
                    let _ = respond(stream.unwrap(), &files, &log, &dropped, &behavior);
                });
            }
        });
        Self { base, log }
    }

    /// The requests that downloaded rather than probed: a probe asks for a
    /// closed range, a download for none or an open one.
    fn downloads(&self) -> Vec<String> {
        let log = self.log.lock().unwrap();
        log.iter()
            .filter(|line| line.ends_with('-'))
            .cloned()
            .collect()
    }
}

fn respond(
    mut stream: TcpStream,
    files: &HashMap<String, Vec<u8>>,
    log: &Mutex<Vec<String>>,
    dropped: &AtomicBool,
    behavior: &Behavior,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut range = None;
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            range = Some(value.trim().to_owned());
        }
    }
    let name = path.rsplit('/').next().unwrap_or_default();
    log.lock()
        .unwrap()
        .push(format!("{name} {}", range.as_deref().unwrap_or("-")));
    let Some(body) = files.get(&path) else {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    };
    let (start, end) = match range
        .as_deref()
        .and_then(|range| range.strip_prefix("bytes="))
    {
        Some(span) => {
            let (start, end) = span.split_once('-').unwrap();
            let end = end
                .parse()
                .map_or(body.len() - 1, |end: usize| end.min(body.len() - 1));
            (start.parse().unwrap(), end)
        }
        None => (0, body.len() - 1),
    };
    let probe = range.as_deref().is_some_and(|range| !range.ends_with('-'));
    if probe {
        thread::sleep(behavior.probe_delay);
    }
    let mut head = if range.is_some() {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\n",
            body.len()
        )
    } else {
        "HTTP/1.1 200 OK\r\n".to_owned()
    };
    head += &format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        end + 1 - start
    );
    stream.write_all(head.as_bytes())?;
    let mut body = &body[start..=end];
    if !probe
        && let Some(limit) = behavior.drop_after
        && !dropped.swap(true, Ordering::SeqCst)
    {
        body = &body[..limit];
    }
    for chunk in body.chunks(16 * 1024) {
        stream.write_all(chunk)?;
        if let (false, Some(pace)) = (probe, behavior.pace) {
            thread::sleep(pace);
        }
    }
    stream.flush()?;
    stream.shutdown(Shutdown::Both)
}

fn mirror_path(name: &str) -> String {
    format!("models/{ID}/v1/{name}")
}

/// Bytes that differ everywhere, so a misplaced range shows.
fn bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A catalog of one artifact, `test/model` v1, served by `sites` in order.
fn catalog(files: &[(&str, &[u8])], sites: &[(Site, &Server)]) -> Catalog {
    let files = files
        .iter()
        .map(|(name, bytes)| ArtifactFile {
            name: (*name).to_owned(),
            mirror_path: mirror_path(name),
            size: bytes.len() as u64,
            sha256: sha256_hex(bytes),
            sources: sites
                .iter()
                .map(|(site, server)| Source {
                    site: *site,
                    url: format!("{}/{}", server.base, mirror_path(name)),
                })
                .collect(),
        })
        .collect();
    Catalog::new(vec![Artifact {
        id: ID.to_owned(),
        version: "v1".to_owned(),
        license: "MIT".to_owned(),
        availability: Availability::Published(files),
    }])
}

fn installed(store: &Store) -> Vec<Vec<u8>> {
    store
        .installed_files(ID)
        .unwrap()
        .iter()
        .map(|path| fs::read(path).unwrap())
        .collect()
}

fn not_cancelled() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn resumes_a_partial_file_with_a_range_request() {
    let (a, b) = (bytes(300_000, 1), bytes(100_000, 2));
    let files: [(&str, &[u8]); 2] = [("a.bin", &a), ("b.bin", &b)];
    let server = Server::start(&files, Behavior::default());
    let root = tempfile::tempdir().unwrap();
    let store = Store::with_catalog(
        root.path(),
        catalog(&files, &[(Site::ModelScopeCn, &server)]),
    );
    let dir = root.path().join("test/model/v1");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.bin.part"), &a[..120_000]).unwrap();
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Partial {
            bytes: 120_000,
            total: 400_000
        }
    );

    let last = Mutex::new(None);
    let report = store
        .download(
            &[ID],
            |progress| *last.lock().unwrap() = Some(progress),
            &not_cancelled(),
        )
        .unwrap();

    assert_eq!(server.downloads(), ["a.bin bytes=120000-", "b.bin -"]);
    assert_eq!(report.fetched, 280_000);
    assert_eq!(
        *last.lock().unwrap(),
        Some(Progress {
            done: 400_000,
            total: 400_000
        })
    );
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Installed { total: 400_000 }
    );
    assert_eq!(installed(&store), [a, b]);
}

#[test]
fn falls_back_to_the_other_site_after_a_dropped_connection() {
    let (a, b) = (bytes(300_000, 3), bytes(100_000, 4));
    let files: [(&str, &[u8]); 2] = [("a.bin", &a), ("b.bin", &b)];
    let dropping = Server::start(
        &files,
        Behavior {
            drop_after: Some(150_000),
            ..Behavior::default()
        },
    );
    let slower = Server::start(
        &files,
        Behavior {
            probe_delay: Duration::from_millis(300),
            ..Behavior::default()
        },
    );
    let root = tempfile::tempdir().unwrap();
    let sites = [
        (Site::ModelScopeCn, &dropping),
        (Site::ModelScopeAi, &slower),
    ];
    let store = Store::with_catalog(root.path(), catalog(&files, &sites));

    let report = store.download(&[ID], |_| {}, &not_cancelled()).unwrap();

    assert_eq!(report.sites, [Site::ModelScopeCn, Site::ModelScopeAi]);
    assert_eq!(dropping.downloads(), ["a.bin -"]);
    // The other site continues the same part, and keeps the next file.
    assert_eq!(slower.downloads(), ["a.bin bytes=150000-", "b.bin -"]);
    assert_eq!(installed(&store), [a, b]);
}

#[test]
fn rejects_a_damaged_file_without_trying_the_other_site() {
    let (a, b) = (bytes(200_000, 5), bytes(50_000, 6));
    let files: [(&str, &[u8]); 2] = [("a.bin", &a), ("b.bin", &b)];
    let damaged = Server::start(
        &files,
        Behavior {
            corrupt: true,
            ..Behavior::default()
        },
    );
    let slower = Server::start(
        &files,
        Behavior {
            probe_delay: Duration::from_millis(300),
            ..Behavior::default()
        },
    );
    let root = tempfile::tempdir().unwrap();
    let sites = [
        (Site::ModelScopeCn, &damaged),
        (Site::ModelScopeAi, &slower),
    ];
    let store = Store::with_catalog(root.path(), catalog(&files, &sites));

    let error = store.download(&[ID], |_| {}, &not_cancelled()).unwrap_err();

    assert!(
        matches!(&error, ModelError::Damaged { file, site: Site::ModelScopeCn } if file == "a.bin"),
        "{error:?}"
    );
    assert!(slower.downloads().is_empty());
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Missing { total: 250_000 }
    );
    assert!(matches!(
        store.installed_files(ID),
        Err(ModelError::NotInstalled { .. })
    ));
}

#[test]
fn cancel_keeps_a_part_that_the_next_download_resumes() {
    let a = bytes(1_000_000, 7);
    let files: [(&str, &[u8]); 1] = [("a.bin", &a)];
    let server = Server::start(
        &files,
        Behavior {
            pace: Some(Duration::from_millis(10)),
            ..Behavior::default()
        },
    );
    let root = tempfile::tempdir().unwrap();
    let store = Store::with_catalog(
        root.path(),
        catalog(&files, &[(Site::ModelScopeCn, &server)]),
    );

    let cancel = AtomicBool::new(false);
    let error = store
        .download(
            &[ID],
            |progress| {
                if progress.done > 0 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            &cancel,
        )
        .unwrap_err();
    assert!(matches!(error, ModelError::Cancelled), "{error:?}");
    let Status::Partial { bytes, total } = store.status(ID).unwrap() else {
        panic!("{:?}", store.status(ID));
    };
    assert!(bytes > 0 && bytes < total, "{bytes} of {total}");

    store.download(&[ID], |_| {}, &not_cancelled()).unwrap();

    assert_eq!(
        server.downloads().last().unwrap(),
        &format!("a.bin bytes={bytes}-")
    );
    assert_eq!(installed(&store), [a]);
}

#[test]
fn status_needs_every_file_whole_and_delete_removes_everything() {
    let (a, b) = (bytes(70_000, 8), bytes(30_000, 9));
    let files: [(&str, &[u8]); 2] = [("a.bin", &a), ("b.bin", &b)];
    let server = Server::start(&files, Behavior::default());
    let root = tempfile::tempdir().unwrap();
    let store = Store::with_catalog(
        root.path(),
        catalog(&files, &[(Site::ModelScopeCn, &server)]),
    );
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Missing { total: 100_000 }
    );
    store.download(&[ID], |_| {}, &not_cancelled()).unwrap();
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Installed { total: 100_000 }
    );

    // A file cut short after installing is no longer installed.
    let paths = store.installed_files(ID).unwrap();
    fs::write(&paths[1], &b[..10_000]).unwrap();
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Partial {
            bytes: 70_000,
            total: 100_000
        }
    );
    assert!(matches!(
        store.installed_files(ID),
        Err(ModelError::NotInstalled { .. })
    ));

    store.delete(ID).unwrap();
    assert_eq!(
        store.status(ID).unwrap(),
        Status::Missing { total: 100_000 }
    );
    assert!(is_empty(root.path()));
    store.delete(ID).unwrap();
}

#[test]
fn an_artifact_that_cannot_be_downloaded_fails_the_set_before_any_fetch() {
    let a = bytes(10_000, 10);
    let files: [(&str, &[u8]); 1] = [("a.bin", &a)];
    let server = Server::start(&files, Behavior::default());
    let mut catalog = catalog(&files, &[(Site::ModelScopeCn, &server)]);
    let mut artifacts = catalog.artifacts().to_vec();
    artifacts.push(Artifact {
        id: "test/planned".to_owned(),
        version: "v1".to_owned(),
        license: "MIT".to_owned(),
        availability: Availability::NotPublished,
    });
    catalog = Catalog::new(artifacts);
    let root = tempfile::tempdir().unwrap();
    let store = Store::with_catalog(root.path(), catalog);

    let error = store
        .download(&[ID, "test/planned"], |_| {}, &not_cancelled())
        .unwrap_err();
    assert!(
        matches!(&error, ModelError::NotPublished { id } if id == "test/planned"),
        "{error:?}"
    );
    assert!(matches!(
        store.status("test/planned"),
        Err(ModelError::NotPublished { .. })
    ));
    assert!(matches!(
        store.status("test/unknown"),
        Err(ModelError::Unknown { .. })
    ));
    assert!(server.log.lock().unwrap().is_empty());
    assert!(is_empty(root.path()));
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().next().is_none()
}
