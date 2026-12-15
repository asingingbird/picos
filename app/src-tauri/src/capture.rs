//! Screenshots (DESIGN.md §6.5). Every monitor is captured at once, picos's
//! own windows included, before any overlay is on screen; each frozen frame
//! is written to the cache and registered like any opened file, so its
//! overlay window shows it through `picos://` as the viewer shows images.
//! The overlay returns a rectangle in the frame's pixels, which is cut from
//! the frame kept in memory. A screenshot is saved as a PNG in the
//! Screenshots folder and the main window opens it in the annotate tool; a
//! QR scan (§6.6) reads the codes in the rectangle and sends them to the
//! main window, saving nothing; a color pick (§6.10) reads the one pixel
//! clicked, converts it from the display's color profile to sRGB, and sends
//! its color the same way.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "macos")]
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use image::{DynamicImage, RgbImage};
use picos_capture::{Area, Units};
use picos_core::color::{Color, ToSrgb};
use picos_core::export::{self, Embedded, ExportFormat, ExportOptions};
use picos_core::qr::{self, Found};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, State, Webview, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
#[cfg(not(target_os = "macos"))]
use tauri::{PhysicalPosition, PhysicalSize};

use crate::color::PickedColor;
use crate::commands::CommandError;
use crate::pin;
use crate::profile::Profile;
use crate::window::{self, MAIN};

/// Overlay windows are named this, then their capture's `Session::id`, a
/// hyphen, and the index of their monitor.
pub const OVERLAY: &str = "capture-";

/// The overlays' title, which no other picos window has, so a window list
/// never offers an overlay as one of picos's windows (`offered_titles`).
const OVERLAY_TITLE: &str = "picos capture";

/// Event telling the main window a screenshot was saved, with its path.
pub const CAPTURED: &str = "capture-saved";

/// Event giving the main window the codes a screen-area scan found.
pub const SCANNED: &str = "capture-scanned";

/// Event giving the main window the color of the screen pixel picked.
pub const PICKED: &str = "capture-picked";

/// Event telling the main window why a screenshot the system-wide shortcut
/// or the tray asked for failed, with the error (`CommandError`).
pub const FAILED: &str = "capture-failed";

/// How often, while the overlays are open, macOS checks whether the user
/// went to another Space, to bring the capture there (`follow_spaces`).
#[cfg(target_os = "macos")]
const SPACE_CHECK_EVERY: Duration = Duration::from_millis(50);

/// Where capture keeps its frames, the webview data the overlays share with
/// the main window (WebView2 wants one environment per process), and the
/// folder screenshots go to when the profile names one.
pub struct Captures {
    webview_data: Option<PathBuf>,
    screenshots: Option<PathBuf>,
    stage: Mutex<Stage>,
}

/// Where capture is, from a request to Save or Cancel. One request at a
/// time: while one captures, another is not started twice.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// Capturing the screens, until the overlays open.
    Capturing,
    /// The overlays are open.
    Open(Session),
}

/// The next capture's [`Session::id`].
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

impl Stage {
    fn session(&self) -> Result<&Session, CommandError> {
        match self {
            Self::Open(session) => Ok(session),
            _ => Err(CommandError::NoCapture),
        }
    }
}

/// One capture, from the overlays opening to Save or Cancel.
struct Session {
    /// In its overlays' labels, so the overlays of a capture another request
    /// replaced, or that the capture left as it followed the user to another
    /// Space (macOS), never act for it. New each time it opens overlays.
    id: u64,
    /// macOS: the `id` the capture first had, which stays as it follows the
    /// user from Space to Space (`follow_spaces`).
    #[cfg(target_os = "macos")]
    capture: u64,
    screens: Vec<Screen>,
    purpose: Purpose,
    /// macOS: whether picos is an accessory app for this capture: when
    /// another app was in front as it opened, so overlays can enter its
    /// full-screen Space without hiding picos when picos itself is in
    /// front, and while it follows the user over a full-screen app.
    #[cfg(target_os = "macos")]
    hid_dock: bool,
}

impl Session {
    /// The index of the screen whose overlay takes the keyboard: the primary
    /// monitor's, or the first when none is primary.
    fn primary(&self) -> usize {
        self.screens
            .iter()
            .position(|screen| screen.primary)
            .unwrap_or(0)
    }

    /// Whether overlay `window` is one of this capture's current overlays.
    fn shows_in(&self, window: &WebviewWindow<impl Runtime>) -> bool {
        screen_index(window).is_some_and(|index| window.label() == overlay_label(self.id, index))
    }

    /// Whether this capture made picos an accessory app (macOS).
    fn hid_dock(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.hid_dock
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
}

/// What a capture is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    /// Capture a chosen window (hover highlights windows, click captures).
    ScreenshotWindow,
    /// Capture a dragged rectangular area.
    ScreenshotArea,
    /// Capture the entire screen under the pointer right away (after delay).
    ScreenshotFullscreen,
    /// The codes in the area chosen, read and nothing saved.
    ScanQr,
    /// The color of the pixel clicked, read and nothing saved.
    PickColor,
}

/// How a capture ended, for the main window.
enum Outcome {
    Saved(PathBuf),
    Scanned(Vec<Found>),
    Picked(PickedColor),
}

struct Screen {
    monitor_id: u32,
    /// The color profile this display's values are in (`None`: sRGB).
    icc_profile: Option<Arc<[u8]>>,
    width: u32,
    height: u32,
    units: Units,
    place: (i32, i32, u32, u32),
    primary: bool,
    windows: Vec<Area>,
}

impl Captures {
    pub fn new(profile: &Profile) -> Self {
        Self {
            webview_data: profile.webview.clone(),
            screenshots: profile.screenshots.clone(),
            stage: Mutex::new(Stage::Idle),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a transparent live overlay needs: its monitor's capture pixel size,
/// the windows on it, and what the capture is for.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlay {
    pub width: u32,
    pub height: u32,
    /// Front to back, in capture pixels.
    pub windows: Vec<OverlayWindow>,
    /// What the capture is for, which the overlay's hint tells.
    pub purpose: Purpose,
}

/// Live 15×15 sRGB pixel patch around the pointer for the Pick Color loupe.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoupePatch {
    pub size: u32,
    /// Row-major sRGB RGBA bytes (`size * size * 4`).
    pub pixels: Vec<u8>,
    /// Center pixel's hex color (`#RRGGBB`).
    pub hex: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayWindow {
    pub title: String,
    pub app: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A rectangle of a frame, in its pixels.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Selection {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Captures every monitor and covers each with an overlay to choose from.
/// While a capture is open, another request closes its overlays and starts
/// anew where the user is; one while the screens are described starts
/// nothing.
#[tauri::command]
pub async fn start_capture<R: Runtime>(
    purpose: Purpose,
    app: AppHandle<R>,
) -> Result<(), CommandError> {
    start(&app, purpose).await
}

/// A capture asked for outside the main window, from the tray menu
/// (`tray.rs`). picos may be behind other apps or on another desktop, so a
/// failure brings the main window forward to say why.
pub async fn start_outside<R: Runtime>(app: &AppHandle<R>, purpose: Purpose) {
    if let Err(error) = start(app, purpose).await
        && let Some(main) = app.get_webview_window(MAIN)
    {
        window::bring_forward(&main);
        let _ = app.emit_to(MAIN, FAILED, &error);
    }
}

/// Ends any capture without a screenshot: the main window is gone.
pub fn cancel<R: Runtime>(app: &AppHandle<R>) {
    end(app, None);
}

async fn start<R: Runtime>(app: &AppHandle<R>, purpose: Purpose) -> Result<(), CommandError> {
    let captures = app.state::<Captures>();
    let replaced = {
        let mut stage = captures.lock();
        let replaced = match std::mem::take(&mut *stage) {
            Stage::Idle => None,
            // Another request while the overlays are open, as from the tray
            // on another desktop, workspace, or Space, where they need not
            // show: they close, and the new capture opens where the user is.
            Stage::Open(session) => Some(session),
            // A second request while one is under way.
            Stage::Capturing => {
                *stage = Stage::Capturing;
                return Ok(());
            }
        };
        *stage = Stage::Capturing;
        replaced
    };
    // macOS: whether the capture replaced left picos an accessory app.
    let accessory = replaced.is_some_and(|session| {
        for (label, overlay) in app.webview_windows() {
            if label.starts_with(OVERLAY) {
                let _ = overlay.destroy();
            }
        }
        session.hid_dock()
    });
    let started = begin(app, &captures, purpose, accessory).await;
    if started.is_err() {
        // Nothing to choose from: close what opened.
        end(app, None);
        // macOS: the capture replaced may have left picos an accessory app.
        #[cfg(target_os = "macos")]
        if accessory {
            crate::dock::show(app);
        }
    }
    started
}

/// Opens the overlays; `accessory` when picos already is an accessory app
/// (macOS), left so by the capture this one replaced.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
async fn begin<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    purpose: Purpose,
    accessory: bool,
) -> Result<(), CommandError> {
    if purpose == Purpose::ScreenshotFullscreen {
        return capture_fullscreen(app, captures, accessory).await;
    }
    let titles = offered_titles(app);
    let screens = tauri::async_runtime::spawn_blocking(move || describe_screens(&titles)).await??;
    // In place before the overlays load, which ask for it.
    let places: Vec<_> = screens
        .iter()
        .map(|screen| (screen.units, screen.place))
        .collect();
    // macOS draws no regular app's window over another app's full-screen
    // Space, whatever its collection behavior, but an accessory app's it
    // does (DESIGN.md §6.5). Only switch to accessory when another app is in
    // front (or picos already is one), so taking a screenshot while picos
    // itself is in front never hides picos or flickers its Dock icon.
    #[cfg(target_os = "macos")]
    let need_accessory = accessory || app_in_front().is_some();
    let session_id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    *captures.lock() = Stage::Open(Session {
        id: session_id,
        #[cfg(target_os = "macos")]
        capture: session_id,
        screens,
        purpose,
        #[cfg(target_os = "macos")]
        hid_dock: need_accessory,
    });
    #[cfg(target_os = "macos")]
    if need_accessory && !accessory {
        crate::dock::hide(app)?;
    }
    for (index, (units, place)) in places.into_iter().enumerate() {
        open_overlay(app, captures, session_id, index, units, place)?;
    }
    #[cfg(target_os = "macos")]
    follow_spaces(app.clone(), session_id);
    Ok(())
}

/// macOS: where an overlay is as the user moves between Spaces.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whereabouts {
    /// Not on screen yet, or gone.
    Unknown,
    /// Out of sight, on another Space than the one the user is on.
    Elsewhere,
    /// Out of sight on the user's Space, as while the Space changes.
    OutOfSight,
    /// On screen.
    InSight,
}

/// macOS: where overlay `window` is. AppKit wants this on the main thread,
/// where only the window's address goes: finding its `NSWindow` among the
/// app's windows needs no `unsafe`.
#[cfg(target_os = "macos")]
fn whereabouts<R: Runtime>(window: &WebviewWindow<R>) -> Whereabouts {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindow, NSWindowOcclusionState};

    let Ok(address) = window.ns_window().map(|window| window.addr()) else {
        return Whereabouts::Unknown;
    };
    let (done, answer) = mpsc::sync_channel(1);
    let asked = window.run_on_main_thread(move || {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let place = NSApplication::sharedApplication(main_thread)
            .windows()
            .to_vec()
            .into_iter()
            .find(|window| std::ptr::from_ref::<NSWindow>(window).addr() == address)
            .filter(|window| window.isVisible())
            .map_or(Whereabouts::Unknown, |window| {
                // In sight first: with a Space per display, whether the
                // current Space of a display other than the one with the
                // keyboard counts as active is not documented, and an
                // overlay the user sees is never replaced.
                if window
                    .occlusionState()
                    .contains(NSWindowOcclusionState::Visible)
                {
                    Whereabouts::InSight
                } else if !window.isOnActiveSpace() {
                    Whereabouts::Elsewhere
                } else {
                    Whereabouts::OutOfSight
                }
            });
        let _ = done.send(place);
    });
    if asked.is_err() {
        return Whereabouts::Unknown;
    }
    answer
        .recv_timeout(Duration::from_millis(500))
        .unwrap_or(Whereabouts::Unknown)
}

/// macOS: shows the crosshair, the overlays' only cursor (`cursor:
/// crosshair` in `CaptureOverlay.svelte`), as overlay `window` is on screen.
/// WebKit sets it as the window takes the keyboard, but a window coming on
/// screen under a pointer that does not move resets the cursor to the
/// arrow, which can come after (macOS 27.2, 2026-12-12: 2 of 14 Space
/// switches, the arrow 2 ms after the window was on screen and 8 ms after
/// WebKit's crosshair), and WebKit sets it again only when the pointer
/// moves.
#[cfg(target_os = "macos")]
fn show_crosshair<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.run_on_main_thread(|| objc2_app_kit::NSCursor::crosshairCursor().set());
}

/// macOS: brings capture `capture` along as the user goes to another Space,
/// as macOS's own screenshot does, until it ends. An overlay stays on the
/// Space it opened on, unless macOS takes it along: it does when picos is
/// the active app as the user leaves a full-screen Space, and never into
/// one. Either way the capture opens its overlays anew where the user is
/// (`follow`), with that Space's windows to offer, once the switch is over:
/// when an overlay is out of sight on another Space, as on a display whose
/// Space alone changed, or back in sight after being out of it. Once the
/// overlays of each opening are on screen, it shows the crosshair.
#[cfg(target_os = "macos")]
fn follow_spaces<R: Runtime>(app: AppHandle<R>, capture: u64) {
    std::thread::spawn(move || {
        let mut watched = 0;
        let mut crosshair_set = false;
        let mut seen = std::collections::HashSet::new();
        let mut away = std::collections::HashSet::new();
        loop {
            std::thread::sleep(SPACE_CHECK_EVERY);
            let labels: Vec<String> = {
                let captures = app.state::<Captures>();
                let stage = captures.lock();
                let Stage::Open(session) = &*stage else {
                    return;
                };
                if session.capture != capture {
                    return;
                }
                if session.id != watched {
                    watched = session.id;
                    crosshair_set = false;
                    seen.clear();
                    away.clear();
                }
                (0..session.screens.len())
                    .map(|index| overlay_label(session.id, index))
                    .collect()
            };
            let mut moved = false;
            let mut needs_accessory = false;
            for label in labels {
                let Some(overlay) = app.get_webview_window(&label) else {
                    continue;
                };
                match whereabouts(&overlay) {
                    Whereabouts::Unknown => {}
                    Whereabouts::Elsewhere => {
                        moved = true;
                        // An overlay that never came in sight on its monitor
                        // could not enter that monitor's Space (e.g. Split View
                        // on a secondary display), so promote to accessory mode.
                        if !seen.contains(&label) {
                            needs_accessory = true;
                        }
                    }
                    Whereabouts::OutOfSight => {
                        away.insert(label);
                    }
                    Whereabouts::InSight => {
                        seen.insert(label.clone());
                        moved |= away.remove(&label);
                        if !crosshair_set {
                            crosshair_set = true;
                            show_crosshair(&overlay);
                        }
                    }
                }
            }
            if moved {
                follow(&app, capture, needs_accessory);
            }
        }
    });
}

/// macOS: whether the Space the user is on is a full-screen app's: on some
/// screen, the frontmost window covers all of it, as no window on a desktop
/// does below the menu bar (2026-12-12: full-screen Chrome and VS Code at
/// 0,0 and the screen's size, a zoomed window from y = 62 at 2×).
#[cfg(target_os = "macos")]
fn full_screen_app(screens: &[Screen]) -> bool {
    screens.iter().any(|screen| {
        screen.windows.first().is_some_and(|window| {
            window.x == 0
                && window.y == 0
                && window.width >= screen.width
                && window.height >= screen.height
        })
    })
}

#[cfg(target_os = "macos")]
fn is_active_session(captures: &Captures, capture: u64, session_id: u64) -> bool {
    matches!(
        &*captures.lock(),
        Stage::Open(session) if session.capture == capture && session.id == session_id
    )
}

/// macOS: opens capture `capture`'s overlays again on the Space the user is
/// on. Over a full-screen app (`full_screen_app`, or `accessory`) picos is
/// an accessory app, as macOS lets only an accessory app's windows into its
/// Space; elsewhere it is a regular one, its Dock icon on screen. The new
/// overlays show at once, before their page loads, and the primary one
/// takes the keyboard; the ones left close as the first new page shows
/// (`show_overlay`).
#[cfg(target_os = "macos")]
fn follow<R: Runtime>(app: &AppHandle<R>, capture: u64, accessory: bool) {
    let Ok(screens) = describe_screens(&offered_titles(app)) else {
        return;
    };
    let places: Vec<_> = screens
        .iter()
        .map(|screen| (screen.units, screen.place))
        .collect();
    let accessory = accessory || full_screen_app(&screens);
    let captures = app.state::<Captures>();
    let (session_id, primary, was_accessory) = {
        let mut stage = captures.lock();
        let Stage::Open(session) = &mut *stage else {
            return;
        };
        if session.capture != capture {
            return;
        }
        session.id = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        session.screens = screens;
        (
            session.id,
            session.primary(),
            std::mem::replace(&mut session.hid_dock, accessory),
        )
    };
    // Re-check session ownership around Dock and overlay mutations so a
    // concurrent cancel/finish cannot be stranded in Accessory mode or left
    // with zombie overlays (#35).
    if !is_active_session(&captures, capture, session_id) {
        return;
    }
    match (was_accessory, accessory) {
        (false, true) => {
            let _ = crate::dock::hide(app);
            if !is_active_session(&captures, capture, session_id) {
                crate::dock::show(app);
                return;
            }
        }
        (true, false) => crate::dock::show(app),
        _ => {}
    }
    for (index, (units, place)) in places.into_iter().enumerate() {
        if !is_active_session(&captures, capture, session_id) {
            break;
        }
        if open_overlay(app, &captures, session_id, index, units, place).is_err() {
            continue;
        }
        let Some(overlay) = app.get_webview_window(&overlay_label(session_id, index)) else {
            continue;
        };
        if !is_active_session(&captures, capture, session_id) {
            let _ = overlay.destroy();
            break;
        }
        // Transparent until its page loads (about 50 ms; WKWebView draws
        // no background), so the crosshair (`follow_spaces`) and the
        // keyboard are there that much sooner; a key pressed before the
        // page loads is lost.
        let _ = overlay.show();
        if index == primary {
            let _ = overlay.set_focus();
            let _ = AsRef::<Webview<R>>::as_ref(&overlay).set_focus();
        }
    }
}

/// Captures the full monitor the pointer is currently on (falling back to the
/// primary monitor), saves it immediately to Screenshots, and hands it to the
/// main window without opening selection overlays; `accessory` as in
/// `begin`.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
async fn capture_fullscreen<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    accessory: bool,
) -> Result<(), CommandError> {
    let titles = offered_titles(app);
    let pointer = pointer_position(app);
    let screens = tauri::async_runtime::spawn_blocking(move || {
        picos_capture::capture(picos_capture::Own {
            pid: std::process::id(),
            titles: &titles,
        })
    })
    .await??;
    let chosen = pick_fullscreen_screen(screens, pointer, cfg!(target_os = "macos"))
        .ok_or(CommandError::NoCapture)?;
    let image = DynamicImage::ImageRgba8(chosen.image).to_rgb8();
    let folder = screenshots_folder(app, captures)?;
    let path = tauri::async_runtime::spawn_blocking(move || save(&folder, &image)).await??;
    app.state::<crate::grants::PathGrants>()
        .grant_read_file(&path);
    *captures.lock() = Stage::Idle;
    #[cfg(target_os = "macos")]
    if accessory {
        crate::dock::show(app);
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        window::bring_forward(&main);
        let _ = app.emit_to(MAIN, CAPTURED, path.to_string_lossy());
    }
    Ok(())
}

/// The pointer's position in the same coordinates `xcap` uses for monitors:
/// logical points on macOS, physical pixels elsewhere.
fn pointer_position<R: Runtime>(app: &AppHandle<R>) -> Option<(f64, f64)> {
    let pointer = app.cursor_position().ok()?;
    let scale = if cfg!(target_os = "macos") {
        app.primary_monitor().ok()??.scale_factor()
    } else {
        1.0
    };
    Some((pointer.x / scale, pointer.y / scale))
}

fn pick_fullscreen_screen(
    screens: Vec<picos_capture::Screen>,
    pointer: Option<(f64, f64)>,
    logical_pointer: bool,
) -> Option<picos_capture::Screen> {
    if let Some((px, py)) = pointer
        && let Some(pos) = screens.iter().position(|s| {
            // On HiDPI Linux, `cursor_position()` is in physical pixels while
            // `xcap` reports `Units::Logical` bounds; scale Logical bounds to
            // physical pixels when comparing against a physical pointer (#36).
            let scale = match (s.units, logical_pointer) {
                (Units::Logical, false) => f64::from(s.scale_factor).max(1.0),
                _ => 1.0,
            };
            let left = f64::from(s.x) * scale;
            let top = f64::from(s.y) * scale;
            let width = f64::from(s.width) * scale;
            let height = f64::from(s.height) * scale;
            (left..left + width).contains(&px) && (top..top + height).contains(&py)
        })
    {
        return Some(screens.into_iter().nth(pos).unwrap());
    }
    if let Some(pos) = screens.iter().position(|s| s.primary) {
        return Some(screens.into_iter().nth(pos).unwrap());
    }
    screens.into_iter().next()
}

/// The titles of picos's own windows the overlay offers for a click like
/// any other window: the main window and the pins. Never an overlay's,
/// which is titled [`OVERLAY_TITLE`] so no listing can take it for one.
fn offered_titles<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| label == MAIN || label.starts_with(pin::PIN))
        .filter_map(|(_, window)| window.title().ok())
        .collect()
}

/// Every monitor's live geometry and windows, without capturing pixels until
/// the user confirms.
fn describe_screens(titles: &[String]) -> Result<Vec<Screen>, CommandError> {
    let screens = picos_capture::describe(picos_capture::Own {
        pid: std::process::id(),
        titles,
    })?;
    Ok(screens
        .into_iter()
        .map(|screen| Screen {
            monitor_id: screen.id,
            icc_profile: screen.icc_profile.map(Arc::from),
            width: screen.pixel_width,
            height: screen.pixel_height,
            units: screen.units,
            place: (screen.x, screen.y, screen.width, screen.height),
            primary: screen.primary,
            windows: screen.windows,
        })
        .collect())
}

/// The label of capture `session_id`'s overlay for monitor `index`.
fn overlay_label(session_id: u64, index: usize) -> String {
    format!("{OVERLAY}{session_id}-{index}")
}

/// Opens the hidden overlay for monitor `index`, laid exactly over it. It
/// shows itself once its frame has loaded (`show_overlay`).
#[cfg_attr(target_os = "macos", allow(unused_variables))]
fn open_overlay<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    session_id: u64,
    index: usize,
    units: Units,
    (x, y, width, height): (i32, i32, u32, u32),
) -> Result<(), CommandError> {
    let label = overlay_label(session_id, index);
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::default())
        .title(OVERLAY_TITLE)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        // On the desktop, workspace, or Space the user is on, wherever the
        // main window is: X11 window managers keep it on every workspace;
        // macOS and Windows open new windows on the current Space or
        // desktop anyway. On macOS it stays on that one Space, and the
        // capture opens anew where the user goes (`follow_spaces`): one that
        // joined every Space showed on each but kept the keyboard on none,
        // and entered no full-screen Space it was not built on.
        .visible_on_all_workspaces(cfg!(not(target_os = "macos")))
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        // On macOS a click on a window that is not key only makes it key,
        // unless its view takes that first click, and WKWebView sends no
        // pointer moves to a window that is not key. Should the overlay
        // show without becoming key (macOS may delay or refuse picos's
        // activation), the first click or drag still selects.
        .accept_first_mouse(true)
        .initialization_script(window::platform_script());
    if let Some(dir) = &captures.webview_data {
        builder = builder.data_directory(dir.clone());
    }
    let overlay = builder.build()?;
    #[cfg(target_os = "macos")]
    configure_overlay_on_macos(&overlay, (x, y, width, height))?;
    #[cfg(not(target_os = "macos"))]
    match units {
        Units::Physical => {
            overlay.set_position(PhysicalPosition::new(x, y))?;
            overlay.set_size(PhysicalSize::new(width, height))?;
        }
        Units::Logical => {
            overlay.set_position(tauri::LogicalPosition::new(f64::from(x), f64::from(y)))?;
            overlay.set_size(tauri::LogicalSize::new(f64::from(width), f64::from(height)))?;
        }
    }
    // Closed some other way (Alt+F4), an overlay ends the capture as Cancel
    // does, unless another request has replaced that capture.
    let app = app.clone();
    overlay.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            let matches_current = matches!(
                &*app.state::<Captures>().lock(),
                Stage::Open(session) if session.id == session_id
            );
            if matches_current {
                end(&app, None);
            }
        }
    });
    Ok(())
}

/// macOS: puts the capture overlay above both the Menu Bar (level 24) and the
/// Dock (level 20), lets it into the full-screen Space it opens on (picos is
/// an accessory app then, `begin`), and sets its exact
/// full-monitor AppKit frame after raising the level so AppKit never clamps it
/// below the menu bar. That way the frozen frame aligns 1:1 with the screen
/// and the pointer can pick colors or drag regions over the Dock and menu bar.
#[cfg(target_os = "macos")]
fn configure_overlay_on_macos<R: Runtime>(
    window: &WebviewWindow<R>,
    (x, y, width, height): (i32, i32, u32, u32),
) -> tauri::Result<()> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSColor, NSScreen, NSScreenSaverWindowLevel, NSWindow,
        NSWindowCollectionBehavior, NSWindowSharingType,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    let address = window.ns_window()?.addr();
    let (done, wait) = mpsc::sync_channel(1);
    window.run_on_main_thread(move || {
        let Some(main_thread) = MainThreadMarker::new() else {
            let _ = done.send(());
            return;
        };
        let windows = NSApplication::sharedApplication(main_thread).windows();
        if let Some(window) = windows
            .to_vec()
            .into_iter()
            .find(|window| std::ptr::from_ref::<NSWindow>(window).addr() == address)
        {
            window.setOpaque(false);
            window.setBackgroundColor(Some(&NSColor::clearColor()));
            // Exclude our transparent overlay from macOS screen capture so the
            // live color loupe and confirm-time capture never see our border or
            // loupe.
            window.setSharingType(NSWindowSharingType::None);
            window.setLevel(NSScreenSaverWindowLevel);
            window.setCollectionBehavior(
                window.collectionBehavior() | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
            if let Some(primary) = NSScreen::screens(main_thread).firstObject() {
                let primary_h = primary.frame().size.height;
                let rect = NSRect::new(
                    NSPoint::new(f64::from(x), primary_h - f64::from(y) - f64::from(height)),
                    NSSize::new(f64::from(width), f64::from(height)),
                );
                window.setFrame_display(rect, true);
            }
        }
        let _ = done.send(());
    })?;
    let _ = wait.recv_timeout(Duration::from_millis(500));
    Ok(())
}

/// macOS: the app in front now, unless it is picos.
#[cfg(target_os = "macos")]
pub fn app_in_front() -> Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> {
    use objc2_app_kit::{NSRunningApplication, NSWorkspace};

    if NSRunningApplication::currentApplication().isActive() {
        return None;
    }
    NSWorkspace::sharedWorkspace().frontmostApplication()
}

/// macOS: makes picos a regular app again (`begin`). On Cancel the app
/// whose window is in front on the Space the user is on comes back first:
/// as the overlay closes, macOS would otherwise make picos's main window key
/// and switch to its Space, away from the full-screen app or the desktop the
/// user was on. Not the app in front as the capture opened, which may be on
/// another Space by then, where macOS would switch.
#[cfg(target_os = "macos")]
fn leave_accessory<R: Runtime>(app: &AppHandle<R>, session: &Session, cancelled: bool) {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};

    let titles = if cancelled {
        offered_titles(app)
    } else {
        Vec::new()
    };
    let front = cancelled
        .then(|| {
            picos_capture::front_app(picos_capture::Own {
                pid: std::process::id(),
                titles: &titles,
            })
        })
        .flatten()
        .and_then(|pid| i32::try_from(pid).ok());
    if let Some(pid) = front {
        // Queued on the main thread after the overlays' destruction.
        let _ = app.run_on_main_thread(move || {
            if let Some(front) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            {
                front.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        });
    }
    if session.hid_dock {
        crate::dock::show(app);
    }
}

/// The monitor an overlay window covers, from its label (`capture-{session}-{index}`).
fn screen_index(window: &WebviewWindow<impl Runtime>) -> Option<usize> {
    window
        .label()
        .strip_prefix(OVERLAY)?
        .rsplit('-')
        .next()?
        .parse()
        .ok()
}

/// What the overlay `window` shows.
#[tauri::command]
pub fn capture_overlay<R: Runtime>(
    window: WebviewWindow<R>,
    captures: State<'_, Captures>,
) -> Result<Overlay, CommandError> {
    let stage = captures.lock();
    let session = stage.session()?;
    if !session.shows_in(&window) {
        return Err(CommandError::NoCapture);
    }
    let screen = screen_index(&window)
        .and_then(|index| session.screens.get(index))
        .ok_or(CommandError::NoCapture)?;
    Ok(Overlay {
        width: screen.width,
        height: screen.height,
        windows: screen
            .windows
            .iter()
            .map(|area| OverlayWindow {
                title: area.title.clone(),
                app: area.app.clone(),
                x: area.x,
                y: area.y,
                width: area.width,
                height: area.height,
            })
            .collect(),
        purpose: session.purpose,
    })
}

/// Samples a live 15×15 sRGB pixel patch around physical pixel `(x, y)` on the
/// overlay's monitor, for Pick Color's real-time loupe.
#[tauri::command]
pub async fn capture_loupe<R: Runtime>(
    window: WebviewWindow<R>,
    x: u32,
    y: u32,
    captures: State<'_, Captures>,
) -> Result<LoupePatch, CommandError> {
    const GRID: u32 = 15;
    let (monitor_id, icc_profile) = {
        let stage = captures.lock();
        let session = stage.session()?;
        if !session.shows_in(&window) {
            return Err(CommandError::NoCapture);
        }
        let screen = screen_index(&window)
            .and_then(|index| session.screens.get(index))
            .ok_or(CommandError::NoCapture)?;
        (screen.monitor_id, screen.icc_profile.clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let patch = picos_capture::sample_patch(monitor_id, x, y, GRID)?;
        let converter = ToSrgb::new(icc_profile.as_deref());
        let mut pixels = patch.into_raw();
        let (chunks, _) = pixels.as_chunks_mut::<4>();
        for px in chunks {
            px[3] = 255;
            converter.convert(px);
            px[3] = 255;
        }
        let mid = ((GRID / 2) * GRID + (GRID / 2)) as usize * 4;
        let hex = format!(
            "#{:02X}{:02X}{:02X}",
            pixels[mid],
            pixels[mid + 1],
            pixels[mid + 2]
        );
        Ok(LoupePatch {
            size: GRID,
            pixels,
            hex,
        })
    })
    .await?
}

/// Shows the overlay `window` once its frame is on screen; the one on the
/// primary monitor takes the keyboard, for Esc and Return.
#[tauri::command]
pub fn show_overlay<R: Runtime>(
    window: WebviewWindow<R>,
    captures: State<'_, Captures>,
) -> Result<(), CommandError> {
    let (primary, current) = {
        let stage = captures.lock();
        let session = stage.session()?;
        if !session.shows_in(&window) {
            return Err(CommandError::NoCapture);
        }
        let index = screen_index(&window).ok_or(CommandError::NoCapture)?;
        (
            index == session.primary(),
            format!("{OVERLAY}{}-", session.id),
        )
    };
    #[cfg(target_os = "linux")]
    let presented = present_on_x11(&window, primary);
    #[cfg(not(target_os = "linux"))]
    let presented = false;
    window.show()?;
    // The overlays the capture left as it followed the user to another
    // Space (macOS) close now that this one is there.
    for (label, overlay) in window.app_handle().webview_windows() {
        if label.starts_with(OVERLAY) && !label.starts_with(&current) {
            let _ = overlay.destroy();
        }
    }
    if primary {
        if !presented {
            window.set_focus()?;
        }
        // Built unfocused, the overlay's webview is not the one that takes
        // keys (wry gives it the keyboard only in a window built focused),
        // so Esc, Return, and the arrow keys would wait for a first click.
        AsRef::<Webview<R>>::as_ref(&window).set_focus()?;
    }
    Ok(())
}

/// X11: makes the overlay `window` cover its whole monitor and, when
/// `focus`, take the keyboard. Whether it did: `false` elsewhere, which
/// leaves both to Tauri.
///
/// Window managers keep an ordinary window inside the work area, off the
/// top bar and the dock (mutter maximized the overlay there), which
/// shifted the frozen frame against the screen; a full-screen window
/// covers them. And a shortcut pressed in another app reaches picos on
/// the shortcut's own X connection, so GTK has no time of a user action to
/// activate the overlay with: mutter refused the activation Tauri asks for
/// without one, and the overlay only demanded attention while the keys
/// went on to the other app. The X server's current time is such a time.
#[cfg(target_os = "linux")]
fn present_on_x11<R: Runtime>(window: &WebviewWindow<R>, focus: bool) -> bool {
    use gtk::prelude::*;

    let Ok(gtk_window) = window.gtk_window() else {
        return false;
    };
    gtk_window.realize();
    let Some(x11) = gtk_window
        .window()
        .and_then(|gdk_window| gdk_window.downcast::<gdkx11::X11Window>().ok())
    else {
        return false;
    };
    gtk_window.fullscreen();
    if focus {
        // Tauri builds an unfocused window refusing focus until its first
        // draw, and GTK gives a new window the time of the app's last user
        // action, so the window manager would focus it neither as it maps
        // nor when asked; with focus accepted and the time now, it does
        // both.
        let now = gdkx11::x11_get_server_time(&x11);
        gtk_window.set_accept_focus(true);
        x11.set_user_time(now);
        gtk_window.present_with_time(now);
    }
    true
}

/// Ends the capture with `selection` of the frame the overlay `window`
/// shows: a screenshot is saved as a PNG in the Screenshots folder and the
/// main window told to open it for annotating; a scan reads the codes in it
/// and gives them to the main window; a color pick, whose selection is the
/// pixel clicked, gives the main window that pixel's color.
#[tauri::command]
pub async fn finish_capture<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    selection: Selection,
    captures: State<'_, Captures>,
) -> Result<(), CommandError> {
    let index = screen_index(&window).ok_or(CommandError::NoCapture)?;
    // Take ownership of the session and destroy the transparent overlays FIRST
    // so the live screen is captured cleanly only at confirm time, with no
    // selection border or loupe in the pixels.
    let session = {
        let mut stage = captures.lock();
        if !matches!(&*stage, Stage::Open(session) if session.shows_in(&window)) {
            return Err(CommandError::NoCapture);
        }
        let Stage::Open(session) = std::mem::take(&mut *stage) else {
            unreachable!();
        };
        session
    };
    let Some(screen) = session.screens.get(index) else {
        #[cfg(target_os = "macos")]
        leave_accessory(&app, &session, true);
        return Err(CommandError::NoCapture);
    };
    let monitor_id = screen.monitor_id;
    let icc_profile = screen.icc_profile.clone();
    let purpose = session.purpose;

    // On macOS, guarantee `leave_accessory` runs on every exit path (including
    // errors or panics) so picos is never stranded without its Dock icon (#34).
    #[cfg(target_os = "macos")]
    struct AccessoryGuard<R: Runtime> {
        app: AppHandle<R>,
        session: Session,
    }
    #[cfg(target_os = "macos")]
    impl<R: Runtime> Drop for AccessoryGuard<R> {
        fn drop(&mut self) {
            leave_accessory(&self.app, &self.session, false);
        }
    }
    #[cfg(target_os = "macos")]
    let accessory_guard = AccessoryGuard {
        app: app.clone(),
        session,
    };

    for (label, overlay) in app.webview_windows() {
        if label.starts_with(OVERLAY) {
            let _ = overlay.destroy();
        }
    }
    // On Windows/Linux give the compositor a brief beat to drop the overlay
    // window before grabbing live screen pixels. On macOS `NSWindowSharingType::None`
    // already excludes the overlay from screen capture.
    #[cfg(not(target_os = "macos"))]
    let _ = tauri::async_runtime::spawn_blocking(|| {
        std::thread::sleep(Duration::from_millis(60));
    })
    .await;

    let outcome: Result<Outcome, CommandError> = async {
        match purpose {
            Purpose::PickColor => {
                let color = tauri::async_runtime::spawn_blocking(move || {
                    let patch =
                        picos_capture::sample_patch(monitor_id, selection.x, selection.y, 1)?;
                    let px = patch.get_pixel(0, 0).0;
                    Ok::<_, CommandError>(PickedColor::from(screen_color(
                        [px[0], px[1], px[2]],
                        icc_profile.as_deref(),
                    )))
                })
                .await??;
                Ok(Outcome::Picked(color))
            }
            Purpose::ScreenshotWindow | Purpose::ScreenshotArea | Purpose::ScreenshotFullscreen => {
                let folder = screenshots_folder(&app, &captures)?;
                let path = tauri::async_runtime::spawn_blocking(move || {
                    let raw = picos_capture::capture_monitor(monitor_id)?;
                    let full = DynamicImage::ImageRgba8(raw).to_rgb8();
                    let cropped = cut(&full, selection).ok_or(CommandError::NoCapture)?;
                    save(&folder, &cropped)
                })
                .await??;
                Ok(Outcome::Saved(path))
            }
            Purpose::ScanQr => {
                let found = tauri::async_runtime::spawn_blocking(move || {
                    let raw = picos_capture::capture_monitor(monitor_id)?;
                    let full = DynamicImage::ImageRgba8(raw).to_rgb8();
                    let cropped = cut(&full, selection).ok_or(CommandError::NoCapture)?;
                    Ok::<_, CommandError>(qr::decode(&DynamicImage::ImageRgb8(cropped)))
                })
                .await??;
                app.state::<crate::qr::ScannedUrls>().record(&found);
                Ok(Outcome::Scanned(found))
            }
        }
    }
    .await;

    // Restore regular activation policy before bringing `MAIN` forward.
    #[cfg(target_os = "macos")]
    drop(accessory_guard);

    if let Some(main) = app.get_webview_window(MAIN) {
        window::bring_forward(&main);
        match outcome {
            Ok(Outcome::Saved(path)) => {
                app.state::<crate::grants::PathGrants>()
                    .grant_read_file(&path);
                let _ = app.emit_to(MAIN, CAPTURED, path.to_string_lossy());
            }
            Ok(Outcome::Scanned(found)) => {
                let _ = app.emit_to(MAIN, SCANNED, found);
            }
            Ok(Outcome::Picked(color)) => {
                let _ = app.emit_to(MAIN, PICKED, color);
            }
            Err(error) => {
                let _ = app.emit_to(MAIN, FAILED, &error);
            }
        }
    }
    Ok(())
}

/// Ends the capture without a screenshot.
#[tauri::command]
pub fn cancel_capture<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    // An overlay the capture has left, or one that opened as it ended,
    // closes alone.
    if window.label().starts_with(OVERLAY)
        && !matches!(&*app.state::<Captures>().lock(), Stage::Open(session) if session.shows_in(&window))
    {
        let _ = window.destroy();
        return;
    }
    end(&app, None);
}

/// The part of `image` that `selection` covers, kept inside it; `None` when
/// that is empty.
fn cut(image: &RgbImage, selection: Selection) -> Option<RgbImage> {
    let x = selection.x.min(image.width());
    let y = selection.y.min(image.height());
    let width = selection.width.min(image.width() - x);
    let height = selection.height.min(image.height() - y);
    (width > 0 && height > 0)
        .then(|| image::imageops::crop_imm(image, x, y, width, height).to_image())
}

/// A screen pixel, `rgb` in the display's `icc_profile` (`None`: sRGB), in
/// sRGB, as Digital Color Meter reads it in sRGB and as the main window
/// shows colors. On a wide-gamut display the two differ: on one Mac's,
/// sRGB (200, 60, 40) showed as (165, 67, 41).
fn screen_color([red, green, blue]: [u8; 3], icc_profile: Option<&[u8]>) -> Color {
    let mut pixel = [red, green, blue, u8::MAX];
    ToSrgb::new(icc_profile).convert(&mut pixel);
    let [red, green, blue, _] = pixel;
    Color::opaque([red, green, blue])
}

/// The profile's screenshots folder (`PICOS_PROFILE_DIR`), else the
/// Screenshots folder in the user's Pictures folder, as Windows and GNOME
/// name it; picos creates it if needed.
fn screenshots_folder<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
) -> Result<PathBuf, CommandError> {
    match &captures.screenshots {
        Some(folder) => Ok(folder.clone()),
        None => Ok(app.path().picture_dir()?.join("Screenshots")),
    }
}

/// Writes `image` as `Screenshot YYYY-MM-DD HHMMSS.png` (local time) in
/// `folder`, adding ` (2)`, ` (3)`, … when that name is taken.
fn save(folder: &Path, image: &RgbImage) -> Result<PathBuf, CommandError> {
    fs::create_dir_all(folder)?;
    let stem = chrono::Local::now()
        .format("Screenshot %Y-%m-%d %H%M%S")
        .to_string();
    let path = free_name(folder, &stem);
    let options = ExportOptions {
        format: ExportFormat::Png,
        quality: 100,
        keep_metadata: false,
    };
    let bytes = export::encode(
        &DynamicImage::ImageRgb8(image.clone()),
        None,
        &Embedded::default(),
        options,
    )?;
    crate::export::write_image_file(&path, &bytes)?;
    Ok(path)
}

fn free_name(folder: &Path, stem: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.png"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|count| folder.join(format!("{stem} ({count}).png")))
        .find(|path| !path.exists())
        .expect("some count is free")
}

/// Closes the overlays, removes the frames, and brings the main window
/// forward with the capture's outcome; picos stays where it was when there
/// is none. While the screens are described, it only makes way for another
/// request.
fn end<R: Runtime>(app: &AppHandle<R>, outcome: Option<Outcome>) {
    let Stage::Open(session) = std::mem::take(&mut *app.state::<Captures>().lock()) else {
        return;
    };
    for (label, overlay) in app.webview_windows() {
        if label.starts_with(OVERLAY) {
            let _ = overlay.destroy();
        }
    }
    #[cfg(target_os = "macos")]
    leave_accessory(app, &session, outcome.is_none());
    #[cfg(not(target_os = "macos"))]
    let _ = session;
    let Some(outcome) = outcome else {
        return;
    };
    let Some(main) = app.get_webview_window(MAIN) else {
        return;
    };
    window::bring_forward(&main);
    let _ = match outcome {
        Outcome::Saved(path) => app.emit_to(MAIN, CAPTURED, path.to_string_lossy()),
        Outcome::Scanned(found) => app.emit_to(MAIN, SCANNED, found),
        Outcome::Picked(color) => app.emit_to(MAIN, PICKED, color),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_kept_inside_the_frame() {
        let image = RgbImage::from_fn(100, 50, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let part = cut(
            &image,
            Selection {
                x: 90,
                y: 40,
                width: 50,
                height: 50,
            },
        )
        .unwrap();
        assert_eq!(part.dimensions(), (10, 10));
        assert_eq!(part.get_pixel(0, 0), &image::Rgb([90, 40, 0]));
        assert!(
            cut(
                &image,
                Selection {
                    x: 100,
                    y: 0,
                    width: 5,
                    height: 5
                }
            )
            .is_none()
        );
        assert!(
            cut(
                &image,
                Selection {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 5
                }
            )
            .is_none()
        );
    }

    #[test]
    fn screenshot_names_never_replace_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let stem = "Screenshot 2026-12-08 183012";
        assert_eq!(
            free_name(dir.path(), stem),
            dir.path().join(format!("{stem}.png"))
        );
        fs::write(dir.path().join(format!("{stem}.png")), b"taken").unwrap();
        fs::write(dir.path().join(format!("{stem} (2).png")), b"taken").unwrap();
        assert_eq!(
            free_name(dir.path(), stem),
            dir.path().join(format!("{stem} (3).png"))
        );
    }

    #[test]
    fn pick_fullscreen_screen_handles_hidpi_linux_logical_bounds() {
        let make =
            |name: &str, primary: bool, x: i32, w: u32, h: u32, scale: f32| picos_capture::Screen {
                name: name.to_owned(),
                primary,
                x,
                y: 0,
                width: w,
                height: h,
                units: Units::Logical,
                scale_factor: scale,
                image: image::RgbaImage::new(1, 1),
                icc_profile: None,
                windows: Vec::new(),
            };
        // HiDPI Linux (2×): logical primary [0..1920), logical secondary [1920..3840).
        // Physical pointer at x = 4500 lands on secondary [3840..7680).
        let screens = vec![
            make("primary", true, 0, 1920, 1080, 2.0),
            make("secondary", false, 1920, 1920, 1080, 2.0),
        ];
        let picked = pick_fullscreen_screen(screens, Some((4500.0, 500.0)), false).unwrap();
        assert_eq!(picked.name, "secondary");

        // macOS (logical pointer): logical pointer at x = 2500 lands on secondary [1920..3840).
        let screens = vec![
            make("primary", true, 0, 1920, 1080, 2.0),
            make("secondary", false, 1920, 1920, 1080, 1.0),
        ];
        let picked = pick_fullscreen_screen(screens, Some((2500.0, 500.0)), true).unwrap();
        assert_eq!(picked.name, "secondary");
    }
}
