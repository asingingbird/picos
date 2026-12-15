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
//! - `/thumb/{id}` — the thumbnail of a folder entry (`FolderEntry.thumb`),
//!   at most 256 px on its longer side, JPEG or PNG, from the disk cache
//!   ([`Thumbnails`]).
//!
//! `display`, `full`, and `tile` accept `enc=jpeg|png|raw` to force a
//! rendition encoding. Raw RGBA responses report their size in
//! `X-Picos-Width` and `X-Picos-Height`.

use std::fs::File;
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lru::LruCache;
use picos_core::render::{self, Encoded, Encoding};
use picos_core::tiles::MAX_LEVEL;
use picos_core::tiles::Pyramid;
use tauri::http::header::{self, HeaderName, HeaderValue};
use tauri::http::{Request, Response, StatusCode, Uri};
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
    tauri::async_runtime::spawn_blocking(move || {
        let response = catch_unwind(AssertUnwindSafe(|| {
            serve(&app, &webview_label, request.uri()).unwrap_or_else(ProtocolError::into_response)
        }))
        .unwrap_or_else(|_| ProtocolError::Internal.into_response());
        responder.respond(response);
    });
}

fn serve<R: Runtime>(
    app: &AppHandle<R>,
    webview_label: &str,
    uri: &Uri,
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
    }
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
        HeaderValue::from_static("x-picos-width, x-picos-height"),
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
            },
            source: 1,
            ops: Arc::new([]),
            is_preview: false,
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
