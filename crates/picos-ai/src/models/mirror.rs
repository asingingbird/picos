//! HTTP for the model mirror (DESIGN.md §6.8): measuring the two sites and
//! downloading one file into its `.part`, resuming from what is there.

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use ureq::http::{Response, StatusCode, Uri, header};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::{ModelError, Site, Source};

/// How much of a file a probe asks for: enough for its speed to mean
/// something, little enough that measuring both sites takes a fraction of a
/// second on a slow link.
const PROBE_BYTES: u64 = 64 * 1024;
/// How long a probe may take in all. A site that is slower than this is
/// measured on what arrived by then; one that sent nothing is unusable.
const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a download waits for more bytes before it treats the
/// connection as dropped. Cancelling a stalled download takes this long.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
const CHUNK: usize = 64 * 1024;

/// What measuring a site found.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub site: Site,
    /// How fast its sample arrived, or `None` when the site could not be
    /// used: it did not answer, ignored the range (so it cannot resume), or
    /// advertised another size than the catalog's.
    pub bytes_per_second: Option<f64>,
}

/// Why one attempt to fetch a file from one site stopped.
pub(super) enum Failure {
    /// The site could not deliver: no connection, an error status, or a
    /// connection that dropped. `received` bytes arrived first.
    Network { detail: String, received: u64 },
    /// The site sent more bytes than the file has: it is the wrong file.
    Oversized,
    /// Anything that ends the download: the disk, or the user's cancel.
    Fatal(ModelError),
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Failure::Fatal(error.into())
    }
}

/// The HTTP client for model downloads. It reads the standard proxy
/// variables (`ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`, SOCKS
/// included) and verifies certificates against the OS's trust store, so a
/// proxy that inspects TLS with a certificate the OS trusts works too.
pub(super) fn agent() -> Agent {
    // rustls deprecates ring's provider for lacking post-quantum key
    // exchange, which guards the secrecy of what is sent. The mirror's files
    // are public and each is checked against a SHA-256 compiled into picos,
    // so secrecy buys nothing here, and ring is the smaller backend.
    #[allow(deprecated)]
    let crypto = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(crypto))
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .user_agent(concat!("picos/", env!("CARGO_PKG_VERSION")))
        // Compressed bytes would not line up with the ranges asked for.
        .accept_encoding("identity")
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        .build()
        .new_agent()
}

/// Measures every source of a file at once and returns the sites in the
/// order to try them: usable ones fastest first, then the rest in catalog
/// order, which stay as fallbacks. Only what the network does decides;
/// nothing guesses where the user is.
pub(super) fn rank(
    agent: &Agent,
    sources: &[Source],
    size: u64,
    cancel: &AtomicBool,
) -> (Vec<Site>, Vec<Probe>) {
    if cancel.load(Ordering::Relaxed) {
        let probes = sources
            .iter()
            .map(|source| Probe {
                site: source.site,
                bytes_per_second: None,
            })
            .collect();
        return (sources.iter().map(|source| source.site).collect(), probes);
    }
    let probes: Vec<Probe> = std::thread::scope(|scope| {
        let running: Vec<_> = sources
            .iter()
            .map(|source| scope.spawn(move || probe(agent, source, size, cancel)))
            .collect();
        running
            .into_iter()
            .zip(sources)
            .map(|(probe, source)| Probe {
                site: source.site,
                bytes_per_second: probe.join().ok().flatten(),
            })
            .collect()
    });
    let mut ranked = probes.clone();
    // Stable, so sites that could not be measured keep catalog order.
    ranked.sort_by(|a, b| match (a.bytes_per_second, b.bytes_per_second) {
        (Some(a), Some(b)) => b.total_cmp(&a),
        (a, b) => b.is_some().cmp(&a.is_some()),
    });
    (ranked.iter().map(|probe| probe.site).collect(), probes)
}

/// Asks a source for the first [`PROBE_BYTES`] of the file and returns how
/// fast they came, or `None` if the source cannot serve the download.
fn probe(agent: &Agent, source: &Source, size: u64, cancel: &AtomicBool) -> Option<f64> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let started = Instant::now();
    let last = PROBE_BYTES.min(size).checked_sub(1)?;
    let mut response = get(
        agent,
        &source.url,
        Some(format!("bytes=0-{last}")),
        Some(PROBE_TIMEOUT),
    )
    .ok()?;
    // The range must be honored, by a 206 or by a 200 that says where its
    // bytes start (ModelScope answers so for small files), and the total
    // must be the catalog's: a site that cannot resume or serves another
    // size cannot be used, however fast it is.
    let range = content_range(&response);
    let honored = match response.status() {
        StatusCode::PARTIAL_CONTENT => true,
        StatusCode::OK => range.is_some_and(|(start, _)| start == 0),
        _ => false,
    };
    if !honored || range.is_some_and(|(_, total)| total.is_some_and(|total| total != size)) {
        return None;
    }
    let mut reader = response.body_mut().as_reader();
    let mut buffer = [0; 16 * 1024];
    let mut received = 0;
    while received < PROBE_BYTES {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => received += n as u64,
            // Out of time mid-sample: measured on what came.
            Err(_) if received > 0 => break,
            Err(_) => return None,
        }
    }
    let seconds = started.elapsed().as_secs_f64().max(1e-6);
    (received > 0).then(|| received as f64 / seconds)
}

/// Downloads the rest of a file into `part` from one URL, resuming from
/// the bytes already there, and returns how many bytes arrived.
/// `on_bytes` hears the part's length as it grows.
///
/// A resumed response is appended only when it starts exactly where the
/// part ends and belongs to a file of the catalog's size; one that does
/// not line up would make a file of the right length with the wrong bytes,
/// so the part starts over instead.
pub(super) fn fetch(
    agent: &Agent,
    url: &str,
    part: &Path,
    size: u64,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<u64, Failure> {
    let network = |error: ureq::Error| Failure::Network {
        detail: error.to_string(),
        received: 0,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(part)?;
    let mut offset = file.metadata()?.len();
    if offset > size {
        offset = 0;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Fatal(ModelError::Cancelled));
    }
    let mut response = get(
        agent,
        url,
        (offset > 0).then(|| format!("bytes={offset}-")),
        None,
    )
    .map_err(network)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Fatal(ModelError::Cancelled));
    }
    let status = response.status();
    offset = match (status, content_range(&response)) {
        (StatusCode::OK | StatusCode::PARTIAL_CONTENT, Some((start, total)))
            if start == offset && total.is_none_or(|total| total == size) =>
        {
            offset
        }
        // The server ignored the range and sent the whole file.
        (StatusCode::OK, None) => 0,
        (StatusCode::OK | StatusCode::PARTIAL_CONTENT, _) => {
            drop(response);
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Fatal(ModelError::Cancelled));
            }
            response = get(agent, url, None, None).map_err(network)?;
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Fatal(ModelError::Cancelled));
            }
            if response.status() != StatusCode::OK {
                return Err(Failure::Network {
                    detail: format!("answered {} for the whole file", response.status()),
                    received: 0,
                });
            }
            0
        }
        (status, _) => {
            return Err(Failure::Network {
                detail: format!("answered {status}"),
                received: 0,
            });
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Fatal(ModelError::Cancelled));
    }
    file.set_len(offset)?;
    file.seek(SeekFrom::Start(offset))?;
    on_bytes(offset);

    let mut reader = response.body_mut().as_reader();
    let mut buffer = vec![0; CHUNK];
    let mut received = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Fatal(ModelError::Cancelled));
        }
        let n = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) => {
                return Err(Failure::Network {
                    detail: error.to_string(),
                    received,
                });
            }
        };
        // More than the file has is the wrong file, and one that never
        // ended would fill the disk before any size check.
        if n as u64 > size - offset {
            return Err(Failure::Oversized);
        }
        file.write_all(&buffer[..n])?;
        offset += n as u64;
        received += n as u64;
        on_bytes(offset);
    }
    if offset < size {
        return Err(Failure::Network {
            detail: format!("the connection closed after {offset} of {size} bytes"),
            received,
        });
    }
    file.sync_all()?;
    Ok(received)
}

fn get(
    agent: &Agent,
    url: &str,
    range: Option<String>,
    timeout: Option<Duration>,
) -> Result<Response<Body>, ureq::Error> {
    let mut request = agent.get(url);
    if let Some(range) = range {
        request = request.header(header::RANGE, range);
    }
    let mut config = request.config();
    // Never allow an HTTPS mirror request to downgrade to plaintext HTTP on redirect.
    if url.starts_with("https://") {
        config = config.https_only(true);
    }
    // A proxy cannot reach this machine's own addresses.
    if is_loopback(url) {
        config = config.proxy(None);
    }
    if let Some(timeout) = timeout {
        config = config.timeout_global(Some(timeout));
    }
    config.build().call()
}

fn is_loopback(url: &str) -> bool {
    let Some(host) = url
        .parse::<Uri>()
        .ok()
        .and_then(|uri| uri.host().map(str::to_owned))
    else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The start and total of `Content-Range: bytes <start>-<end>/<total>`;
/// the total is `None` when the server sent `*`.
fn content_range(response: &Response<Body>) -> Option<(u64, Option<u64>)> {
    let value = response
        .headers()
        .get(header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let (unit, rest) = value.trim().split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (span, total) = rest.trim().split_once('/')?;
    let (start, end) = span.split_once('-')?;
    let start = start.parse().ok()?;
    end.parse::<u64>().ok()?;
    let total = match total {
        "*" => None,
        total => Some(total.parse().ok()?),
    };
    Some((start, total))
}
