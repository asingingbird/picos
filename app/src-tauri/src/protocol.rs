//! The `picos://` protocol. Every image byte the webview displays comes
//! through here, never through `invoke` (DESIGN.md §5.4).
//!
//! Routes (the host differs per platform and is ignored):
//!
//! - `/img/{id}/display?w={px}&h={px}` — decoded, oriented, fitted inside
//!   `w` × `h` device pixels, and re-encoded; cached in memory. When the
//!   image already fits and the webview decodes its format, the original
//!   file is served instead.
//! - `/img/{id}/tile?l={level}&x={column}&y={row}` — one tile of the image
//!   (`picos_core::tiles`), lossless PNG; the viewer draws these for formats
//!   decoded in Rust when zoomed past the display rendition. The decoded
//!   image stays in [`TileCache`] until the UI releases it.
//! - `/img/{id}/full` — the original file when the webview decodes its
//!   format, which the viewer swaps in when zoomed past the display
//!   rendition; otherwise a full-resolution rendition decoded in Rust, used
//!   by the measurement mode.
//!
//! `display`, `full`, and `tile` accept `enc=jpeg|png|raw` to force a
//! rendition encoding. Raw RGBA responses report their size in
//! `X-Picos-Width` and `X-Picos-Height`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lru::LruCache;
use picos_core::render::{self, Encoded, Encoding};
use picos_core::tiles::MAX_LEVEL;
use tauri::http::header::{self, HeaderName, HeaderValue};
use tauri::http::{Request, Response, StatusCode, Uri};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::registry::{Entry, Registry};
use crate::tiles::TileCache;

pub const SCHEME: &str = "picos";

/// Memory for cached display renditions.
const CACHE_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// Largest display rendition side accepted, in device pixels.
const MAX_DISPLAY_SIDE: u32 = 16_384;

const WIDTH_HEADER: HeaderName = HeaderName::from_static("x-picos-width");
const HEIGHT_HEADER: HeaderName = HeaderName::from_static("x-picos-height");

/// Entry point registered with Tauri. Work runs on the blocking pool so
/// decoding never stalls the webview's request thread.
pub fn handle<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let response = serve(&app, request.uri()).unwrap_or_else(ProtocolError::into_response);
        responder.respond(response);
    });
}

fn serve<R: Runtime>(app: &AppHandle<R>, uri: &Uri) -> Result<Response<Vec<u8>>, ProtocolError> {
    let route = Route::parse(uri)?;
    let entry = app
        .state::<Registry>()
        .get(route.id)
        .ok_or(ProtocolError::NotFound)?;
    let native = route.encoding.is_none() && entry.info.format.webview_native();

    match route.variant {
        Variant::Display {
            max_width,
            max_height,
        } => {
            let fits = entry.info.width <= max_width && entry.info.height <= max_height;
            if fits && native {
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
                    let encoded = Arc::new(render::render_file(
                        &entry.path,
                        max_width,
                        max_height,
                        route.encoding,
                    )?);
                    cache.insert(key, Arc::clone(&encoded));
                    encoded
                }
            };
            Ok(rendition(Encoded::clone(&encoded)))
        }
        Variant::Full if native => original(&entry),
        Variant::Full => {
            let encoding = route.encoding.unwrap_or(Encoding::Png);
            let encoded = render::render_file(&entry.path, u32::MAX, u32::MAX, Some(encoding))?;
            Ok(rendition(encoded))
        }
        Variant::Tile { level, x, y } => {
            let pyramid = app.state::<TileCache>().pyramid(route.id, &entry.path)?;
            let encoding = route.encoding.unwrap_or(Encoding::Png);
            let tile = pyramid
                .tile(level, x, y, encoding)?
                .ok_or(ProtocolError::NotFound)?;
            Ok(rendition(tile))
        }
    }
}

fn original(entry: &Entry) -> Result<Response<Vec<u8>>, ProtocolError> {
    let bytes = std::fs::read(&entry.path).map_err(picos_core::Error::from)?;
    Ok(response(
        StatusCode::OK,
        entry.info.format.mime_type(),
        bytes,
    ))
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
    #[error("not found")]
    NotFound,
    #[error("bad request: {0}")]
    BadRequest(&'static str),
    #[error(transparent)]
    Failed(#[from] picos_core::Error),
}

impl ProtocolError {
    fn into_response(self) -> Response<Vec<u8>> {
        let status = match &self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Failed(picos_core::Error::UnsupportedFormat) => {
                StatusCode::UNSUPPORTED_MEDIA_TYPE
            }
            Self::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        response(
            status,
            "text/plain; charset=utf-8",
            self.to_string().into_bytes(),
        )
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
}
