//! The `picos://` protocol. Every image byte the webview displays comes
//! through here, never through `invoke` (DESIGN.md §5.4).
//!
//! Routes (the host differs per platform and is ignored):
//!
//! - `/img/{id}/display?w={px}&h={px}` — decoded, oriented, fitted inside
//!   `w` × `h` device pixels, and re-encoded; cached in memory. When the
//!   webview decodes the format and the image already fits or is animated,
//!   the original file is served instead (the webview scales an animation
//!   itself; a rendition would freeze it on its first frame). An edited
//!   version of a file (`registry::Entry::ops`) is always rendered, with
//!   its edits applied; a tool's preview (`edits::edit_preview`) is
//!   rendered from its proxy and not cached.
//! - `/img/{id}/tile?l={level}&x={column}&y={row}` — one tile of the image
//!   (`picos_core::tiles`), lossless PNG; the viewer draws these for formats
//!   decoded in Rust when zoomed past the display rendition. The decoded
//!   image stays in [`TileCache`] until the UI releases it.
//! - `/img/{id}/full` — the original file when the webview decodes its
//!   format, which the viewer swaps in when zoomed past the display
//!   rendition; otherwise a full-resolution rendition decoded in Rust, used
//!   by the measurement mode.
//! - `/img/{id}/motion` — the paired Apple Live Photo `.mov` or embedded
//!   Android Motion Photo MP4 clip, supporting HTTP `Range` requests (`206
//!   Partial Content` / `416 Range Not Satisfiable`) for `<video>` playback.
//! - `/thumb/{id}` — the thumbnail of a folder entry (`FolderEntry.thumb`),
//!   at most 256 px on its longer side, JPEG or PNG, from the disk cache
//!   ([`Thumbnails`]).
//!
//! `display`, `full`, and `tile` accept `enc=jpeg|png|raw` to force a
//! rendition encoding. Raw RGBA responses report their size in
//! `X-Picos-Width` and `X-Picos-Height`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lru::LruCache;
use picos_core::motion::MAX_MOTION_BYTES;
use picos_core::render::{self, Encoded, Encoding};
use picos_core::tiles::MAX_LEVEL;
use picos_core::tiles::Pyramid;
use tauri::http::header::{self, HeaderName, HeaderValue};
use tauri::http::{Method, Request, Response, StatusCode, Uri};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::edits::Edits;
use crate::pin::{PIN, Pins};
use crate::registry::{Entry, Registry};
use crate::thumbnails::Thumbnails;
use crate::tiles::TileCache;
use crate::window::MAIN;

pub const SCHEME: &str = "picos";

/// Memory for cached display renditions.
const CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// Maximum original file size served directly over `picos://`.
const MAX_ORIGINAL_BYTES: u64 = 512 * 1024 * 1024;

/// Largest display rendition side accepted, in device pixels.
const MAX_DISPLAY_SIDE: u32 = 16_384;

/// Maximum bytes returned for an open-ended `Range: bytes=start-` request.
const MAX_RANGE_CHUNK: u64 = 4 * 1024 * 1024;

/// Maximum video size returned whole without a `Range` header (64 MiB).
const MAX_WHOLE_VIDEO_BYTES: u64 = 64 * 1024 * 1024;

const WIDTH_HEADER: HeaderName = HeaderName::from_static("x-picos-width");
const HEIGHT_HEADER: HeaderName = HeaderName::from_static("x-picos-height");

/// Entry point registered with Tauri. Work runs on the blocking pool so
/// decoding never stalls the webview's request thread, and panics are caught
/// so `responder` is always fulfilled (DESIGN.md §8.2).
pub fn handle<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    let webview_label = context.webview_label().to_owned();
    if request.method() == Method::OPTIONS {
        responder.respond(options_response());
        return;
    }
    let head_only = request.method() == Method::HEAD;
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let uri = request.uri().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let response = catch_unwind(AssertUnwindSafe(|| {
            serve(&app, &webview_label, &uri, head_only, range.as_deref())
                .unwrap_or_else(ProtocolError::into_response)
        }))
        .unwrap_or_else(|_| ProtocolError::Internal.into_response());
        responder.respond(response);
    });
}

fn serve<R: Runtime>(
    app: &AppHandle<R>,
    webview_label: &str,
    uri: &Uri,
    head_only: bool,
    range_header: Option<&str>,
) -> Result<Response<Vec<u8>>, ProtocolError> {
    if let Some(id) = thumb_id(uri) {
        authorize_thumb(webview_label)?;
        return thumbnail(app, id?);
    }
    let route = Route::parse(uri)?;
    authorize_image(app, webview_label, route.id)?;
    let entry = app
        .state::<Registry>()
        .get(route.id)
        .ok_or(ProtocolError::NotFound)?;
    let native = route.encoding.is_none() && entry.shows_original();
    let edits = app.state::<Edits>();

    match route.variant {
        Variant::Display {
            max_width,
            max_height,
        } => {
            if display_serves_original(&entry, route.encoding, max_width, max_height) {
                return original(&entry);
            }
            let key = CacheKey {
                id: route.id,
                max_width,
                max_height,
                encoding: route.encoding,
            };
            let cache = app.state::<RenditionCache>();
            let encoded = match cache.get(&key) {
                Some(encoded) => encoded,
                None => {
                    let decoded = edits.decode(&entry)?;
                    let encoded = Arc::new(render::render(
                        decoded,
                        max_width,
                        max_height,
                        route.encoding,
                    )?);
                    // A tool's previews are each shown once (`edit_preview`).
                    if !edits.is_preview(&entry) {
                        cache.insert(key, Arc::clone(&encoded));
                    }
                    encoded
                }
            };
            Ok(rendition(Encoded::clone(&encoded)))
        }
        Variant::Full if native => original(&entry),
        Variant::Full => {
            let encoding = route.encoding.unwrap_or(Encoding::Png);
            let encoded =
                render::render(edits.decode(&entry)?, u32::MAX, u32::MAX, Some(encoding))?;
            Ok(rendition(encoded))
        }
        Variant::Tile { level, x, y } => {
            let pyramid = app
                .state::<TileCache>()
                .pyramid(route.id, || edits.decode(&entry).map(Pyramid::new))?;
            let encoding = route.encoding.unwrap_or(Encoding::Png);
            let tile = pyramid
                .tile(level, x, y, encoding)?
                .ok_or(ProtocolError::NotFound)?;
            Ok(rendition(tile))
        }
        Variant::Motion => serve_motion(&entry, head_only, range_header),
        Variant::Video => {
            let registry = app.state::<Registry>();
            let _io = registry.read_video_guard();
            serve_video(&entry, head_only, range_header)
        }
    }
}

fn options_response() -> Response<Vec<u8>> {
    let mut resp = Response::new(Vec::new());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    let headers = resp.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Range"),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static(
            "Content-Range, Content-Length, Accept-Ranges, x-picos-width, x-picos-height",
        ),
    );
    resp
}

fn serve_video(
    entry: &Entry,
    head_only: bool,
    range_header: Option<&str>,
) -> Result<Response<Vec<u8>>, ProtocolError> {
    if !entry.info.format.is_video() {
        return Err(ProtocolError::NotFound);
    }
    let mut file = File::open(&entry.path).map_err(picos_core::Error::from)?;
    let meta = file.metadata().map_err(picos_core::Error::from)?;
    if !meta.is_file() {
        return Err(ProtocolError::BadRequest("not a regular file"));
    }
    let total = meta.len();
    let mime = entry.info.format.mime_type();

    if let Some(raw_range) = range_header {
        match parse_byte_range(raw_range, total, MAX_RANGE_CHUNK) {
            ParsedRange::Satisfiable(start, end) => {
                return video_range_response(&mut file, total, mime, start, end, head_only);
            }
            ParsedRange::Unsatisfiable => {
                return Err(ProtocolError::RangeNotSatisfiable(total));
            }
            ParsedRange::Ignore => {}
        }
    }

    if head_only {
        let mut resp = response(StatusCode::OK, mime, Vec::new());
        let headers = resp.headers_mut();
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(total));
        return Ok(resp);
    }

    if total <= MAX_WHOLE_VIDEO_BYTES {
        let mut body = Vec::new();
        let cap = usize::try_from(total).unwrap_or(0);
        body.try_reserve_exact(cap)
            .map_err(|_| ProtocolError::PayloadTooLarge)?;
        file.take(total)
            .read_to_end(&mut body)
            .map_err(picos_core::Error::from)?;
        if body.len() as u64 != total {
            return Err(picos_core::Error::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "video truncated while reading",
            ))
            .into());
        }
        let mut resp = response(StatusCode::OK, mime, body);
        let headers = resp.headers_mut();
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(total));
        return Ok(resp);
    }

    // Never return an unsolicited 206 Partial Content to an unranged GET (RFC 9110 §15.3.7).
    Err(ProtocolError::PayloadTooLarge)
}

fn video_range_response(
    file: &mut File,
    total: u64,
    mime: &'static str,
    start: u64,
    end: u64,
    head_only: bool,
) -> Result<Response<Vec<u8>>, ProtocolError> {
    let len = end - start + 1;
    let body = if head_only {
        Vec::new()
    } else {
        file.seek(SeekFrom::Start(start))
            .map_err(picos_core::Error::from)?;
        let mut buf = Vec::new();
        let cap = usize::try_from(len).unwrap_or(0);
        buf.try_reserve_exact(cap)
            .map_err(|_| ProtocolError::PayloadTooLarge)?;
        file.take(len)
            .read_to_end(&mut buf)
            .map_err(picos_core::Error::from)?;
        if buf.len() as u64 != len {
            return Err(picos_core::Error::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "video range truncated while reading",
            ))
            .into());
        }
        buf
    };
    let mut resp = response(StatusCode::PARTIAL_CONTENT, mime, body);
    let headers = resp.headers_mut();
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
        headers.insert(header::CONTENT_RANGE, value);
    }
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    Ok(resp)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParsedRange {
    Satisfiable(u64, u64),
    Unsatisfiable,
    Ignore,
}

/// Parses an HTTP `Range: bytes=...` header against a file of `total` bytes,
/// returning `(start, inclusive_end)`. All ranges (including explicit closed
/// `bytes=start-end`) are capped to `max_chunk` bytes so `<video>` streaming
/// never loads a multi-GB clip at once. Multi-range or non-`bytes` units are
/// ignored per RFC 9110 §14.2.
fn parse_byte_range(header: &str, total: u64, max_chunk: u64) -> ParsedRange {
    let trimmed = header.trim();
    let Some((unit, spec)) = trimmed.split_once('=') else {
        return ParsedRange::Ignore;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return ParsedRange::Ignore;
    }
    let spec = spec.trim();
    // Ignore multi-range requests per RFC 9110 §14.2 (serve full representation).
    if spec.contains(',') {
        return ParsedRange::Ignore;
    }
    if total == 0 {
        return ParsedRange::Unsatisfiable;
    }
    let Some((raw_start, raw_end)) = spec.split_once('-') else {
        return ParsedRange::Unsatisfiable;
    };
    let (raw_start, raw_end) = (raw_start.trim(), raw_end.trim());
    let chunk_span = max_chunk.saturating_sub(1);

    match (raw_start.is_empty(), raw_end.is_empty()) {
        // `bytes=start-end`
        (false, false) => {
            let (Ok(start), Ok(end)) = (raw_start.parse::<u64>(), raw_end.parse::<u64>()) else {
                return ParsedRange::Unsatisfiable;
            };
            if start >= total || start > end {
                return ParsedRange::Unsatisfiable;
            }
            let capped_end = start.saturating_add(chunk_span).min(end).min(total - 1);
            ParsedRange::Satisfiable(start, capped_end)
        }
        // `bytes=start-`
        (false, true) => {
            let Ok(start) = raw_start.parse::<u64>() else {
                return ParsedRange::Unsatisfiable;
            };
            if start >= total {
                return ParsedRange::Unsatisfiable;
            }
            let capped_end = start.saturating_add(chunk_span).min(total - 1);
            ParsedRange::Satisfiable(start, capped_end)
        }
        // `bytes=-suffix`
        (true, false) => {
            let Ok(suffix) = raw_end.parse::<u64>() else {
                return ParsedRange::Unsatisfiable;
            };
            if suffix == 0 {
                return ParsedRange::Unsatisfiable;
            }
            let len = suffix.min(total).min(max_chunk);
            ParsedRange::Satisfiable(total - len, total - 1)
        }
        (true, true) => ParsedRange::Unsatisfiable,
    }
}

fn serve_motion(
    entry: &Entry,
    head_only: bool,
    range_header: Option<&str>,
) -> Result<Response<Vec<u8>>, ProtocolError> {
    let motion = entry.motion.as_ref().ok_or(ProtocolError::NotFound)?;
    let total = motion.size();
    if total > MAX_MOTION_BYTES {
        return Err(ProtocolError::PayloadTooLarge);
    }
    let mime = motion.mime_type();

    if let Some(raw_range) = range_header {
        match parse_byte_range(raw_range, total, MAX_RANGE_CHUNK) {
            ParsedRange::Satisfiable(start, end) => {
                let len = end - start + 1;
                let body = if head_only {
                    Vec::new()
                } else {
                    motion
                        .read_range(&entry.path, start, len)
                        .map_err(picos_core::Error::from)?
                };
                let mut resp = response(StatusCode::PARTIAL_CONTENT, mime, body);
                let headers = resp.headers_mut();
                headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
                    headers.insert(header::CONTENT_RANGE, value);
                }
                headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
                return Ok(resp);
            }
            ParsedRange::Unsatisfiable => {
                return Err(ProtocolError::RangeNotSatisfiable(total));
            }
            ParsedRange::Ignore => {}
        }
    }

    let body = if head_only {
        Vec::new()
    } else {
        motion
            .read_range(&entry.path, 0, total)
            .map_err(picos_core::Error::from)?
    };
    let mut resp = response(StatusCode::OK, mime, body);
    let headers = resp.headers_mut();
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(total));
    Ok(resp)
}

/// The ID in a `/thumb/{id}` URL, or `None` for any other route.
fn thumb_id(uri: &Uri) -> Option<Result<u64, ProtocolError>> {
    let id = uri.path().trim_matches('/').strip_prefix("thumb/")?;
    Some(
        id.parse()
            .map_err(|_| ProtocolError::BadRequest("invalid id")),
    )
}

/// Thumbnail `id`, rendered first if it is not cached yet.
fn thumbnail<R: Runtime>(app: &AppHandle<R>, id: u64) -> Result<Response<Vec<u8>>, ProtocolError> {
    let thumb = app
        .state::<Thumbnails>()
        .get(id)
        .ok_or(ProtocolError::NotFound)??;
    Ok(response(StatusCode::OK, thumb.mime_type, thumb.bytes))
}

/// Whether the display route serves the original file instead of a
/// rendition: no encoding is forced, the webview may show the file itself
/// (`Entry::shows_original`), and the image either fits inside
/// `max_width` × `max_height` or is animated.
fn display_serves_original(
    entry: &Entry,
    encoding: Option<Encoding>,
    max_width: u32,
    max_height: u32,
) -> bool {
    let info = &entry.info;
    let fits = info.width <= max_width && info.height <= max_height;
    encoding.is_none() && entry.shows_original() && (fits || info.animated)
}

/// Only the main window may read folder thumbnails (DESIGN.md §8.2).
fn authorize_thumb(webview_label: &str) -> Result<(), ProtocolError> {
    if webview_label == MAIN {
        Ok(())
    } else {
        Err(ProtocolError::Forbidden)
    }
}

/// Only the main window may read arbitrary registered images; a pin window may
/// read only the single image it was created to display; capture overlays and
/// unknown webviews may read none (DESIGN.md §8.2).
fn authorize_image<R: Runtime>(
    app: &AppHandle<R>,
    webview_label: &str,
    image_id: u64,
) -> Result<(), ProtocolError> {
    let pin_image = webview_label
        .starts_with(PIN)
        .then(|| app.state::<Pins>().image_for(webview_label))
        .flatten();
    authorize_image_with(webview_label, pin_image, image_id)
}

fn authorize_image_with(
    webview_label: &str,
    pin_image: Option<u64>,
    image_id: u64,
) -> Result<(), ProtocolError> {
    if webview_label == MAIN {
        return Ok(());
    }
    if webview_label.starts_with(PIN) && pin_image == Some(image_id) {
        return Ok(());
    }
    Err(ProtocolError::Forbidden)
}

fn original(entry: &Entry) -> Result<Response<Vec<u8>>, ProtocolError> {
    let bytes = read_bounded_file(&entry.path, MAX_ORIGINAL_BYTES)?;
    Ok(response(
        StatusCode::OK,
        entry.info.format.mime_type(),
        bytes,
    ))
}

fn read_bounded_file(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, ProtocolError> {
    let file = File::open(path).map_err(picos_core::Error::from)?;
    let meta = file.metadata().map_err(picos_core::Error::from)?;
    if !meta.is_file() {
        return Err(ProtocolError::BadRequest("not a regular file"));
    }
    if meta.len() > limit {
        return Err(ProtocolError::PayloadTooLarge);
    }
    let mut bytes = Vec::new();
    let capacity = usize::try_from(meta.len().min(limit)).unwrap_or(0);
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| ProtocolError::PayloadTooLarge)?;
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(picos_core::Error::from)?;
    if bytes.len() as u64 > limit {
        return Err(ProtocolError::PayloadTooLarge);
    }
    Ok(bytes)
}

fn rendition(encoded: Encoded) -> Response<Vec<u8>> {
    let mut response = response(StatusCode::OK, encoded.mime_type, encoded.bytes);
    let headers = response.headers_mut();
    headers.insert(WIDTH_HEADER, HeaderValue::from(encoded.width));
    headers.insert(HEIGHT_HEADER, HeaderValue::from(encoded.height));
    response
}

fn response(status: StatusCode, mime_type: &'static str, body: Vec<u8>) -> Response<Vec<u8>> {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_type));
    // IDs change whenever the file changes, so responses never go stale.
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    // The page origin differs from the protocol's, and `fetch` needs these.
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static(
            "content-range, content-length, accept-ranges, x-picos-width, x-picos-height",
        ),
    );
    response
}

#[derive(Debug, PartialEq, Eq)]
struct Route {
    id: u64,
    variant: Variant,
    encoding: Option<Encoding>,
}

#[derive(Debug, PartialEq, Eq)]
enum Variant {
    Display { max_width: u32, max_height: u32 },
    Tile { level: u32, x: u32, y: u32 },
    Full,
    Motion,
    Video,
}

impl Route {
    fn parse(uri: &Uri) -> Result<Self, ProtocolError> {
        let mut segments = uri.path().trim_matches('/').split('/');
        let (Some("img"), Some(id), Some(variant), None) = (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) else {
            return Err(ProtocolError::BadRequest("unknown route"));
        };
        let id = id
            .parse()
            .map_err(|_| ProtocolError::BadRequest("invalid id"))?;
        let query = uri.query().unwrap_or_default();

        let encoding = match query_value(query, "enc") {
            None => None,
            Some("jpeg") => Some(Encoding::Jpeg {
                quality: render::DISPLAY_JPEG_QUALITY,
            }),
            Some("png") => Some(Encoding::Png),
            Some("raw") => Some(Encoding::RawRgba8),
            Some(_) => return Err(ProtocolError::BadRequest("unknown encoding")),
        };
        let variant = match variant {
            "display" => Variant::Display {
                max_width: side(query_value(query, "w"))?,
                max_height: side(query_value(query, "h"))?,
            },
            "full" => Variant::Full,
            "motion" => Variant::Motion,
            "video" => Variant::Video,
            "tile" => {
                let level = tile_number(query_value(query, "l"))?;
                if level > MAX_LEVEL {
                    return Err(ProtocolError::BadRequest("level out of range"));
                }
                Variant::Tile {
                    level,
                    x: tile_number(query_value(query, "x"))?,
                    y: tile_number(query_value(query, "y"))?,
                }
            }
            _ => return Err(ProtocolError::BadRequest("unknown variant")),
        };
        Ok(Self {
            id,
            variant,
            encoding,
        })
    }
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
}

fn side(value: Option<&str>) -> Result<u32, ProtocolError> {
    let side: u32 = value
        .ok_or(ProtocolError::BadRequest("missing size"))?
        .parse()
        .map_err(|_| ProtocolError::BadRequest("invalid size"))?;
    if side == 0 || side > MAX_DISPLAY_SIDE {
        return Err(ProtocolError::BadRequest("size out of range"));
    }
    Ok(side)
}

fn tile_number(value: Option<&str>) -> Result<u32, ProtocolError> {
    value
        .ok_or(ProtocolError::BadRequest("missing tile position"))?
        .parse()
        .map_err(|_| ProtocolError::BadRequest("invalid tile position"))
}

#[derive(Debug, thiserror::Error)]
enum ProtocolError {
    #[error("forbidden")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("bad request: {0}")]
    BadRequest(&'static str),
    #[error("file too large")]
    PayloadTooLarge,
    #[error("range not satisfiable")]
    RangeNotSatisfiable(u64),
    #[error("internal protocol error")]
    Internal,
    #[error(transparent)]
    Failed(#[from] picos_core::Error),
}

impl ProtocolError {
    fn into_response(self) -> Response<Vec<u8>> {
        let status = match &self {
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RangeNotSatisfiable(_) => StatusCode::RANGE_NOT_SATISFIABLE,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Failed(picos_core::Error::UnsupportedFormat) => {
                StatusCode::UNSUPPORTED_MEDIA_TYPE
            }
            Self::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let mut response = response(
            status,
            "text/plain; charset=utf-8",
            self.to_string().into_bytes(),
        );
        if let Self::RangeNotSatisfiable(total) = self
            && let Ok(value) = HeaderValue::from_str(&format!("bytes */{total}"))
        {
            response.headers_mut().insert(header::CONTENT_RANGE, value);
        }
        // Unlike a thumbnail or rendition, a failure can pass while its URL
        // stays the same: a file that was locked, a codec installed later.
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    id: u64,
    max_width: u32,
    max_height: u32,
    encoding: Option<Encoding>,
}

/// Least-recently-used cache of display renditions, bounded by bytes.
pub struct RenditionCache {
    budget: usize,
    inner: Mutex<CacheInner>,
}

struct CacheInner {
    entries: LruCache<CacheKey, Arc<Encoded>>,
    bytes: usize,
}

impl Default for RenditionCache {
    fn default() -> Self {
        Self::with_budget(CACHE_BUDGET_BYTES)
    }
}

impl RenditionCache {
    fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            inner: Mutex::new(CacheInner {
                entries: LruCache::unbounded(),
                bytes: 0,
            }),
        }
    }

    fn get(&self, key: &CacheKey) -> Option<Arc<Encoded>> {
        self.lock().entries.get(key).cloned()
    }

    fn insert(&self, key: CacheKey, value: Arc<Encoded>) {
        let size = value.bytes.len();
        if size > self.budget {
            return;
        }
        let mut inner = self.lock();
        if let Some(previous) = inner.entries.put(key, value) {
            inner.bytes -= previous.bytes.len();
        }
        inner.bytes += size;
        while inner.bytes > self.budget {
            let Some((_, evicted)) = inner.entries.pop_lru() else {
                break;
            };
            inner.bytes -= evicted.bytes.len();
        }
    }

    fn lock(&self) -> MutexGuard<'_, CacheInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(uri: &str) -> Result<Route, ProtocolError> {
        Route::parse(&uri.parse().unwrap())
    }

    #[test]
    fn parses_routes_on_every_platform_host() {
        let expected = Route {
            id: 7,
            variant: Variant::Display {
                max_width: 1600,
                max_height: 900,
            },
            encoding: None,
        };
        assert_eq!(
            parse("picos://localhost/img/7/display?w=1600&h=900").unwrap(),
            expected
        );
        assert_eq!(
            parse("http://picos.localhost/img/7/display?h=900&w=1600").unwrap(),
            expected
        );

        let full = parse("picos://localhost/img/3/full?enc=raw").unwrap();
        assert_eq!(full.variant, Variant::Full);
        assert_eq!(full.encoding, Some(Encoding::RawRgba8));

        let tile = parse("http://picos.localhost/img/5/tile?x=3&y=0&l=2").unwrap();
        assert_eq!(
            tile.variant,
            Variant::Tile {
                level: 2,
                x: 3,
                y: 0
            }
        );
        let raw_tile = parse("picos://localhost/img/5/tile?l=0&x=0&y=0&enc=raw").unwrap();
        assert_eq!(raw_tile.encoding, Some(Encoding::RawRgba8));
    }

    #[test]
    fn rejects_malformed_routes() {
        for uri in [
            "picos://localhost/",
            "picos://localhost/img/x/full",
            "picos://localhost/img/1/thumb",
            "picos://localhost/img/1/full/extra",
            "picos://localhost/img/1/display?w=100",
            "picos://localhost/img/1/display?w=0&h=10",
            "picos://localhost/img/1/display?w=99999&h=10",
            "picos://localhost/img/1/full?enc=gif",
            "picos://localhost/img/1/tile?l=0&x=1",
            "picos://localhost/img/1/tile?l=17&x=0&y=0",
            "picos://localhost/img/1/tile?l=0&x=-1&y=0",
            "picos://localhost/etc/passwd",
        ] {
            assert!(
                matches!(parse(uri), Err(ProtocolError::BadRequest(_))),
                "{uri} should be rejected"
            );
        }
    }

    #[test]
    fn parses_thumbnail_routes() {
        let id = |uri: &str| thumb_id(&uri.parse().unwrap());
        assert!(matches!(id("picos://localhost/thumb/42"), Some(Ok(42))));
        assert!(matches!(id("http://picos.localhost/thumb/7"), Some(Ok(7))));
        for uri in [
            "picos://localhost/thumb/x",
            "picos://localhost/thumb/-1",
            "picos://localhost/thumb/1/extra",
        ] {
            assert!(
                matches!(id(uri), Some(Err(ProtocolError::BadRequest(_)))),
                "{uri} should be rejected"
            );
        }
        assert!(id("picos://localhost/img/1/full").is_none());
    }

    #[test]
    fn failures_are_not_cached() {
        let failure = ProtocolError::Failed(picos_core::Error::CodecMissing(
            picos_core::CodecHint::Libheif,
        ))
        .into_response();
        assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(failure.headers()[header::CACHE_CONTROL], "no-store");
    }

    fn entry(format: picos_core::ImageFormat, animated: bool) -> Entry {
        Entry {
            path: "a".into(),
            info: picos_core::ImageInfo {
                format,
                width: 4000,
                height: 3000,
                orientation: 1,
                file_size: 1,
                animated,
                icc_profile: false,
                motion: None,
                video: None,
            },
            source: 1,
            ops: Arc::new([]),
            is_preview: false,
            motion: None,
        }
    }

    #[test]
    fn display_serves_animations_and_fitting_images_as_they_are() {
        use picos_core::ImageFormat::{Gif, Jpeg, Tiff, Webp};

        // Too large for the screen: still images get a rendition,
        // animations the original file at any size.
        assert!(!display_serves_original(
            &entry(Gif, false),
            None,
            1600,
            900
        ));
        assert!(display_serves_original(&entry(Gif, true), None, 1600, 900));
        assert!(display_serves_original(&entry(Webp, true), None, 1600, 900));
        assert!(display_serves_original(
            &entry(Gif, false),
            None,
            4000,
            3000
        ));

        // A forced encoding or a format the webview cannot decode always
        // gets a rendition.
        let png = Some(Encoding::Png);
        assert!(!display_serves_original(&entry(Gif, true), png, 1600, 900));
        assert!(!display_serves_original(
            &entry(Gif, false),
            png,
            4000,
            3000
        ));
        let tiff = entry(Tiff, false);
        assert!(!display_serves_original(&tiff, None, 4000, 3000));

        // So does an edited version, though the file itself would fit.
        let edited = Entry {
            ops: Arc::new([picos_core::edit::Op::Rotate90 { turns: 1 }]),
            ..entry(Jpeg, false)
        };
        assert!(display_serves_original(
            &entry(Jpeg, false),
            None,
            4000,
            3000
        ));
        assert!(!display_serves_original(&edited, None, 4000, 3000));
    }

    fn encoded(bytes: usize) -> Arc<Encoded> {
        Arc::new(Encoded {
            width: 1,
            height: 1,
            mime_type: "image/png",
            bytes: vec![0; bytes],
        })
    }

    fn key(id: u64) -> CacheKey {
        CacheKey {
            id,
            max_width: 1,
            max_height: 1,
            encoding: None,
        }
    }

    #[test]
    fn cache_evicts_least_recently_used_beyond_budget() {
        let cache = RenditionCache::with_budget(100);
        cache.insert(key(1), encoded(40));
        cache.insert(key(2), encoded(40));
        assert!(cache.get(&key(1)).is_some()); // 1 is now the most recent
        cache.insert(key(3), encoded(40));

        assert!(cache.get(&key(2)).is_none());
        assert!(cache.get(&key(1)).is_some());
        assert!(cache.get(&key(3)).is_some());
        assert_eq!(cache.lock().bytes, 80);
    }

    #[test]
    fn cache_skips_items_larger_than_its_budget() {
        let cache = RenditionCache::with_budget(10);
        cache.insert(key(1), encoded(11));
        assert!(cache.get(&key(1)).is_none());
        assert_eq!(cache.lock().bytes, 0);
    }

    #[test]
    fn read_bounded_file_rejects_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.bin");
        std::fs::write(&path, [0u8; 64]).unwrap();
        assert_eq!(read_bounded_file(&path, 64).unwrap().len(), 64);
        assert!(matches!(
            read_bounded_file(&path, 63),
            Err(ProtocolError::PayloadTooLarge)
        ));
        assert!(read_bounded_file(dir.path(), 64).is_err());
    }

    #[test]
    fn webview_authorization_isolates_main_pin_and_capture_windows() {
        // Main window may access any registered image and thumbnails.
        assert!(authorize_thumb(MAIN).is_ok());
        assert!(authorize_image_with(MAIN, None, 42).is_ok());

        // Pin windows may read only their own image and never thumbnails.
        assert!(matches!(
            authorize_thumb("pin-1"),
            Err(ProtocolError::Forbidden)
        ));
        assert!(authorize_image_with("pin-1", Some(42), 42).is_ok());
        assert!(matches!(
            authorize_image_with("pin-1", Some(42), 99),
            Err(ProtocolError::Forbidden)
        ));
        assert!(matches!(
            authorize_image_with("pin-1", None, 42),
            Err(ProtocolError::Forbidden)
        ));

        // Capture overlays and unknown labels may read neither images nor thumbnails.
        for label in ["capture-0", "capture-1", "other", ""] {
            assert!(matches!(
                authorize_thumb(label),
                Err(ProtocolError::Forbidden)
            ));
            assert!(matches!(
                authorize_image_with(label, Some(42), 42),
                Err(ProtocolError::Forbidden)
            ));
        }
    }

    #[test]
    fn parses_motion_route_and_byte_ranges() {
        let motion = parse("picos://localhost/img/9/motion").unwrap();
        assert_eq!(motion.id, 9);
        assert_eq!(motion.variant, Variant::Motion);
        assert_eq!(motion.encoding, None);

        // Typical WKWebView 2-byte probe.
        assert_eq!(
            parse_byte_range("bytes=0-1", 100, 32),
            ParsedRange::Satisfiable(0, 1)
        );
        // Case-insensitive range unit.
        assert_eq!(
            parse_byte_range("BYTES=0-5", 100, 32),
            ParsedRange::Satisfiable(0, 5)
        );
        // Closed range capped to max_chunk (protects against WKWebView requesting bytes=0-{total-1}).
        assert_eq!(
            parse_byte_range("bytes=0-99", 100, 32),
            ParsedRange::Satisfiable(0, 31)
        );
        // Open-ended range capped to max_chunk.
        assert_eq!(
            parse_byte_range("bytes=0-", 100, 32),
            ParsedRange::Satisfiable(0, 31)
        );
        assert_eq!(
            parse_byte_range("bytes=90-", 100, 32),
            ParsedRange::Satisfiable(90, 99)
        );
        // Suffix range.
        assert_eq!(
            parse_byte_range("bytes=-16", 100, 32),
            ParsedRange::Satisfiable(84, 99)
        );
        assert_eq!(
            parse_byte_range("bytes=-500", 100, 32),
            ParsedRange::Satisfiable(68, 99)
        );
        // Explicit end clamped to EOF and max_chunk.
        assert_eq!(
            parse_byte_range("bytes=50-500", 100, 32),
            ParsedRange::Satisfiable(50, 81)
        );
        // Unsatisfiable ranges.
        assert_eq!(
            parse_byte_range("bytes=100-110", 100, 32),
            ParsedRange::Unsatisfiable
        );
        assert_eq!(
            parse_byte_range("bytes=10-5", 100, 32),
            ParsedRange::Unsatisfiable
        );
        assert_eq!(
            parse_byte_range("bytes=-0", 100, 32),
            ParsedRange::Unsatisfiable
        );
        assert_eq!(
            parse_byte_range("bytes=0-1", 0, 32),
            ParsedRange::Unsatisfiable
        );
        // Multi-range and non-bytes units are ignored per RFC 9110 §14.2.
        assert_eq!(
            parse_byte_range("bytes=0-1, 4-5", 100, 32),
            ParsedRange::Ignore
        );
        assert_eq!(parse_byte_range("items=0-1", 100, 32), ParsedRange::Ignore);

        let error = ProtocolError::RangeNotSatisfiable(100).into_response();
        assert_eq!(error.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(error.headers()[header::CONTENT_RANGE], "bytes */100");
        assert_eq!(error.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[test]
    fn parses_video_route_and_serves_ranges_and_options() {
        let video = parse("picos://localhost/img/42/video").unwrap();
        assert_eq!(video.id, 42);
        assert_eq!(video.variant, Variant::Video);
        assert_eq!(video.encoding, None);

        let opt = options_response();
        assert_eq!(opt.status(), StatusCode::NO_CONTENT);
        assert_eq!(opt.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        assert!(
            opt.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
                .to_str()
                .unwrap()
                .contains("Range")
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.mp4");
        let payload: Vec<u8> = (0..128u8).collect();
        std::fs::write(&path, &payload).unwrap();
        let mut video_entry = entry(
            picos_core::ImageFormat::Video(picos_core::VideoFormat::Mp4),
            false,
        );
        video_entry.path = path;

        let full = serve_video(&video_entry, false, None).unwrap();
        assert_eq!(full.status(), StatusCode::OK);
        assert_eq!(full.headers()[header::ACCEPT_RANGES], "bytes");
        assert_eq!(full.headers()[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(full.body(), &payload);

        let partial = serve_video(&video_entry, false, Some("bytes=10-19")).unwrap();
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(partial.headers()[header::CONTENT_RANGE], "bytes 10-19/128");
        assert_eq!(partial.body(), &payload[10..20]);

        let head = serve_video(&video_entry, true, Some("bytes=10-19")).unwrap();
        assert_eq!(head.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
        assert!(head.body().is_empty());

        let non_video = entry(picos_core::ImageFormat::Jpeg, false);
        assert!(matches!(
            serve_video(&non_video, false, None),
            Err(ProtocolError::NotFound)
        ));
    }

    #[test]
    fn capture_and_pin_capabilities_cannot_touch_filesystem_or_opener() {
        let capture: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/capture.json")).unwrap();
        let pin: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/pin.json")).unwrap();
        let forbidden = [
            "open_image",
            "save_image",
            "export_image",
            "list_folder",
            "resolve_open",
            "dialog_open_files",
            "dialog_open_folder",
            "dialog_save_file",
            "open_scanned_url",
            "batch_run",
            "stitch_export",
            "pdf_export",
            "scrub_copy",
            "upscale_run",
            "dialog:allow-open",
            "dialog:allow-save",
        ];
        for (name, cap) in [("capture", &capture), ("pin", &pin)] {
            let perms: Vec<&str> = cap["permissions"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
            for cmd in forbidden {
                assert!(
                    !perms.iter().any(|p| p.contains(cmd)),
                    "{name}.json must not grant {cmd}: {perms:?}"
                );
            }
        }
    }
}
