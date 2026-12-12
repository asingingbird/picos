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
//! its color the same way. A screenshot taken inside picos or from the tray
//! may wait out the delay set in Settings first, counting down in a window
//! of its own where the user is (`countdown.rs`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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
use crate::countdown::{self, Countdown};
use crate::pin;
use crate::profile::Profile;
use crate::window::{self, MAIN};

/// Overlay windows are named this, then the index of their monitor.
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

/// Event telling the countdown and the main window the seconds left of the
/// screenshot delay; 0, to the main window, when it is over.
pub const COUNTDOWN: &str = "capture-countdown";

/// Event telling the main window why a screenshot the system-wide shortcut
/// or the tray asked for failed, with the error (`CommandError`).
pub const FAILED: &str = "capture-failed";

/// How long the countdown gets to leave the screen before the screen is
/// captured, so the screenshot does not show it.
const COUNTDOWN_GONE: Duration = Duration::from_millis(150);

/// How often, during the delay, the countdown checks which screen the
/// pointer is on, to move there.
const FOLLOW_EVERY: Duration = Duration::from_millis(200);

/// Where capture keeps its frames, the webview data the overlays share with
/// the main window (WebView2 wants one environment per process), and the
/// folder screenshots go to when the profile names one.
pub struct Captures {
    webview_data: Option<PathBuf>,
    screenshots: Option<PathBuf>,
    stage: Mutex<Stage>,
}

/// Where capture is, from a request to Save or Cancel. One request at a
/// time: while one waits or captures, another is not started twice.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// Counting down the screenshot delay. A message on the sender cuts it
    /// short; dropping it cancels the screenshot too.
    Delay(mpsc::Sender<Wake>),
    /// Capturing the screens, until the overlays open.
    Capturing,
    /// The overlays are open.
    Open(Session),
}

/// What ends the screenshot delay early.
enum Wake {
    /// The system-wide shortcut: the screen now.
    Now,
    /// Cancel; `clicked` when the countdown's own Cancel was clicked.
    Cancel { clicked: bool },
}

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
    screens: Vec<Screen>,
    purpose: Purpose,
    /// macOS: the app in front when the overlays opened, unless picos, which
    /// Cancel puts back in front (`leave_accessory`).
    #[cfg(target_os = "macos")]
    in_front: Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>>,
    /// macOS: whether picos switched to an accessory app for this capture
    /// (only when another app was in front, so overlays can enter its
    /// full-screen Space without hiding picos when picos itself is in front).
    #[cfg(target_os = "macos")]
    hid_dock: bool,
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

impl Purpose {
    pub fn is_screenshot(self) -> bool {
        matches!(
            self,
            Self::ScreenshotWindow | Self::ScreenshotArea | Self::ScreenshotFullscreen
        )
    }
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

/// Captures every monitor and covers each with an overlay to choose from. A
/// screenshot taken inside picos waits `delay` seconds first, counting down
/// where the user is. While a capture is open, another request brings its
/// overlays forward; one during the delay or the capture starts nothing.
#[tauri::command]
pub async fn start_capture<R: Runtime>(
    purpose: Purpose,
    delay: u32,
    app: AppHandle<R>,
) -> Result<(), CommandError> {
    start(&app, purpose, delay).await
}

/// A capture asked for outside the main window: by the system-wide shortcut
/// (`hotkey.rs`) or the tray menu (`tray.rs`). picos may be behind other
/// apps or on another desktop, so a failure brings the main window forward
/// to say why.
pub async fn start_outside<R: Runtime>(app: &AppHandle<R>, purpose: Purpose, delay: u32) {
    if let Err(error) = start(app, purpose, delay).await
        && let Some(main) = app.get_webview_window(MAIN)
    {
        window::bring_forward(&main);
        let _ = app.emit_to(MAIN, FAILED, &error);
    }
}

/// Ends any capture, or the delay before one, without a screenshot: the
/// main window is gone.
pub fn cancel<R: Runtime>(app: &AppHandle<R>) {
    end(app, None);
}

/// Ends only an active screenshot delay (never open capture overlays), used
/// by the temporary Esc hotkey while the countdown is on screen.
pub fn cancel_delay<R: Runtime>(app: &AppHandle<R>) {
    let captures = app.state::<Captures>();
    let mut stage = captures.lock();
    if let Stage::Delay(wake) = &*stage {
        let _ = wake.send(Wake::Cancel { clicked: false });
        *stage = Stage::Idle;
    }
}

async fn start<R: Runtime>(
    app: &AppHandle<R>,
    purpose: Purpose,
    delay: u32,
) -> Result<(), CommandError> {
    let captures = app.state::<Captures>();
    let delayed = {
        let mut stage = captures.lock();
        match &*stage {
            Stage::Idle => {}
            Stage::Open(_) => {
                drop(stage);
                focus_overlays(app);
                return Ok(());
            }
            // The system-wide shortcut during the delay: the screen now.
            Stage::Delay(wake) if delay == 0 => {
                let _ = wake.send(Wake::Now);
                return Ok(());
            }
            // The same key press twice (the system-wide shortcut and the
            // page's), or a second request while one is under way.
            Stage::Delay(_) | Stage::Capturing => return Ok(()),
        }
        if delay == 0 {
            *stage = Stage::Capturing;
            None
        } else {
            let (now, wait) = mpsc::channel();
            *stage = Stage::Delay(now);
            Some(wait)
        }
    };
    let mut countdown_hid_dock = false;
    if let Some(wait) = delayed {
        let counter = app.clone();
        let (waited, hid_dock) =
            tauri::async_runtime::spawn_blocking(move || count_down(&counter, delay, &wait))
                .await?;
        countdown_hid_dock = hid_dock;
        let mut stage = captures.lock();
        if !waited || !matches!(*stage, Stage::Delay(_)) {
            // macOS: no overlays will make picos a regular app again.
            #[cfg(target_os = "macos")]
            if waited && countdown_hid_dock {
                crate::dock::show(app);
            }
            return Ok(());
        }
        *stage = Stage::Capturing;
    }
    let started = begin(app, &captures, purpose, countdown_hid_dock).await;
    if started.is_err() {
        // Nothing to choose from: close what opened.
        end(app, None);
        // macOS: the countdown may have made picos an accessory app.
        #[cfg(target_os = "macos")]
        if countdown_hid_dock {
            crate::dock::show(app);
        }
    }
    started
}

/// Counts `seconds` down, one a second, in the countdown window, which
/// follows the pointer from screen to screen, then gives it time to leave
/// the screen; false when the screenshot was cancelled. The time is kept
/// here, not in a page: a webview that is not on screen, as when the user
/// switches to another desktop or Space, slows its timers down.
fn count_down<R: Runtime>(
    app: &AppHandle<R>,
    seconds: u32,
    wake: &mpsc::Receiver<Wake>,
) -> (bool, bool) {
    let webview_data = app.state::<Captures>().webview_data.clone();
    let mut countdown = Countdown::open(app, webview_data.as_deref(), seconds);
    let mut cancelled = None;
    'count: for left in (1..=seconds).rev() {
        countdown.tick(left);
        let second = Instant::now() + Duration::from_secs(1);
        while let Some(rest) = second.checked_duration_since(Instant::now()) {
            match wake.recv_timeout(rest.min(FOLLOW_EVERY)) {
                Err(RecvTimeoutError::Timeout) => countdown.follow(),
                Ok(Wake::Now) => break 'count,
                Ok(Wake::Cancel { clicked }) => {
                    cancelled = Some(clicked);
                    break 'count;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    cancelled = Some(false);
                    break 'count;
                }
            }
        }
    }
    if cancelled.is_none() {
        countdown.close();
        cancelled = match wake.recv_timeout(COUNTDOWN_GONE) {
            Ok(Wake::Cancel { clicked }) => Some(clicked),
            Err(RecvTimeoutError::Disconnected) => Some(false),
            Ok(Wake::Now) | Err(RecvTimeoutError::Timeout) => None,
        };
    }
    let hid_dock = countdown.hid_dock();
    match cancelled {
        Some(clicked) => {
            countdown.cancelled(clicked);
            (false, false)
        }
        None => (true, hid_dock),
    }
}

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
async fn begin<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    purpose: Purpose,
    countdown_hid_dock: bool,
) -> Result<(), CommandError> {
    if purpose == Purpose::ScreenshotFullscreen {
        return capture_fullscreen(app, captures, countdown_hid_dock).await;
    }
    let titles = offered_titles(app);
    let screens = tauri::async_runtime::spawn_blocking(move || describe_screens(&titles)).await??;
    // In place before the overlays load, which ask for it.
    let places: Vec<_> = screens
        .iter()
        .map(|screen| (screen.units, screen.place))
        .collect();
    #[cfg(target_os = "macos")]
    let in_front = app_in_front();
    // macOS draws no regular app's window over another app's full-screen
    // Space, whatever its collection behavior, but an accessory app's it
    // does (DESIGN.md §6.5). Only switch to accessory when another app is in
    // front (or the countdown already did), so taking a screenshot while
    // picos itself is in front never hides picos or flickers its Dock icon.
    #[cfg(target_os = "macos")]
    let need_accessory = countdown_hid_dock || in_front.is_some();
    *captures.lock() = Stage::Open(Session {
        screens,
        purpose,
        #[cfg(target_os = "macos")]
        in_front,
        #[cfg(target_os = "macos")]
        hid_dock: need_accessory,
    });
    #[cfg(target_os = "macos")]
    if need_accessory && !countdown_hid_dock {
        crate::dock::hide(app)?;
    }
    for (index, (units, place)) in places.into_iter().enumerate() {
        open_overlay(app, captures, index, units, place)?;
    }
    Ok(())
}

/// Captures the full monitor the pointer is currently on (falling back to the
/// primary monitor), saves it immediately to Screenshots, and hands it to the
/// main window without opening selection overlays.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
async fn capture_fullscreen<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    countdown_hid_dock: bool,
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
    let chosen = pick_fullscreen_screen(screens, pointer).ok_or(CommandError::NoCapture)?;
    let image = DynamicImage::ImageRgba8(chosen.image).to_rgb8();
    let folder = screenshots_folder(app, captures)?;
    let path = tauri::async_runtime::spawn_blocking(move || save(&folder, &image)).await??;
    *captures.lock() = Stage::Idle;
    #[cfg(target_os = "macos")]
    if countdown_hid_dock {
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
) -> Option<picos_capture::Screen> {
    if let Some((px, py)) = pointer
        && let Some(pos) = screens.iter().position(|s| {
            let (left, top) = (f64::from(s.x), f64::from(s.y));
            (left..left + f64::from(s.width)).contains(&px)
                && (top..top + f64::from(s.height)).contains(&py)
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

/// Opens the hidden overlay for monitor `index`, laid exactly over it. It
/// shows itself once its frame has loaded (`show_overlay`).
#[cfg_attr(target_os = "macos", allow(unused_variables))]
fn open_overlay<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    index: usize,
    units: Units,
    (x, y, width, height): (i32, i32, u32, u32),
) -> Result<(), CommandError> {
    let label = format!("{OVERLAY}{index}");
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::default())
        .title(OVERLAY_TITLE)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        // On the desktop, workspace, or Space the user is on, wherever the
        // main window is: on macOS it joins every Space, so the one in
        // front too; X11 window managers keep it on every workspace;
        // Windows opens new windows on the current desktop anyway.
        .visible_on_all_workspaces(true)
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
    // Closed some other way (Alt+F4), an overlay ends the capture as Cancel does.
    let app = app.clone();
    overlay.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            end(&app, None);
        }
    });
    Ok(())
}

/// macOS: lets an overlay or the countdown into a full-screen app's Space,
/// which a window that joins every Space does not enter on that alone
/// (`NSWindowCollectionBehaviorFullScreenAuxiliary`); picos must also be an
/// accessory app then (`dock.rs`). AppKit wants this on the main thread,
/// where only the window's address goes: finding its `NSWindow` among the
/// app's windows needs no `unsafe`.
#[cfg(target_os = "macos")]
pub fn join_full_screen_spaces<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSPopUpMenuWindowLevel, NSWindow, NSWindowCollectionBehavior,
    };

    let address = window.ns_window()?.addr();
    window.run_on_main_thread(move || {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let windows = NSApplication::sharedApplication(main_thread).windows();
        if let Some(window) = windows
            .to_vec()
            .into_iter()
            .find(|window| std::ptr::from_ref::<NSWindow>(window).addr() == address)
        {
            window.setLevel(NSPopUpMenuWindowLevel);
            window.setCollectionBehavior(
                window.collectionBehavior()
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::CanJoinAllSpaces,
            );
        }
    })
}

/// macOS: puts the capture overlay above both the Menu Bar (level 24) and the
/// Dock (level 20), lets it enter full-screen Spaces, and sets its exact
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
                window.collectionBehavior()
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::CanJoinAllSpaces,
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

/// macOS: makes picos a regular app again (`begin`). On Cancel the app that
/// was in front comes back first: as the overlay closes, macOS would
/// otherwise make picos's main window key and switch to its Space, away
/// from the full-screen app or the desktop the user was on.
#[cfg(target_os = "macos")]
fn leave_accessory<R: Runtime>(app: &AppHandle<R>, session: &Session, cancelled: bool) {
    use objc2_app_kit::NSApplicationActivationOptions;

    if cancelled && let Some(front) = session.in_front.clone() {
        // Queued on the main thread after the overlays' destruction.
        let _ = app.run_on_main_thread(move || {
            front.activateWithOptions(NSApplicationActivationOptions::empty());
        });
    }
    if session.hid_dock {
        crate::dock::show(app);
    }
}

/// The monitor an overlay window covers, from its label.
fn screen_index(window: &WebviewWindow<impl Runtime>) -> Option<usize> {
    window.label().strip_prefix(OVERLAY)?.parse().ok()
}

/// What the overlay `window` shows.
#[tauri::command]
pub fn capture_overlay<R: Runtime>(
    window: WebviewWindow<R>,
    captures: State<'_, Captures>,
) -> Result<Overlay, CommandError> {
    let stage = captures.lock();
    let session = stage.session()?;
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
    let primary = {
        let stage = captures.lock();
        let screens = &stage.session()?.screens;
        let index = screen_index(&window).ok_or(CommandError::NoCapture)?;
        screens.get(index).is_some_and(|screen| screen.primary)
            || (index == 0 && !screens.iter().any(|screen| screen.primary))
    };
    #[cfg(target_os = "linux")]
    let presented = present_on_x11(&window, primary);
    #[cfg(not(target_os = "linux"))]
    let presented = false;
    window.show()?;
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

fn focus_overlays<R: Runtime>(app: &AppHandle<R>) {
    for (label, overlay) in app.webview_windows() {
        if label.starts_with(OVERLAY) {
            #[cfg(target_os = "linux")]
            {
                let window = overlay.clone();
                let _ = overlay.run_on_main_thread(move || {
                    if !present_on_x11(&window, true) {
                        let _ = window.set_focus();
                    }
                });
            }
            #[cfg(not(target_os = "linux"))]
            let _ = overlay.set_focus();
        }
    }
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
        if !matches!(*stage, Stage::Open(_)) {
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

    let outcome = match purpose {
        Purpose::PickColor => {
            let color = tauri::async_runtime::spawn_blocking(move || {
                let patch = picos_capture::sample_patch(monitor_id, selection.x, selection.y, 1)?;
                let px = patch.get_pixel(0, 0).0;
                Ok::<_, CommandError>(PickedColor::from(screen_color(
                    [px[0], px[1], px[2]],
                    icc_profile.as_deref(),
                )))
            })
            .await??;
            Outcome::Picked(color)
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
            Outcome::Saved(path)
        }
        Purpose::ScanQr => {
            let found = tauri::async_runtime::spawn_blocking(move || {
                let raw = picos_capture::capture_monitor(monitor_id)?;
                let full = DynamicImage::ImageRgba8(raw).to_rgb8();
                let cropped = cut(&full, selection).ok_or(CommandError::NoCapture)?;
                Ok::<_, CommandError>(qr::decode(&DynamicImage::ImageRgb8(cropped)))
            })
            .await??;
            Outcome::Scanned(found)
        }
    };

    #[cfg(target_os = "macos")]
    leave_accessory(&app, &session, false);
    if let Some(main) = app.get_webview_window(MAIN) {
        window::bring_forward(&main);
        let _ = match outcome {
            Outcome::Saved(path) => app.emit_to(MAIN, CAPTURED, path.to_string_lossy()),
            Outcome::Scanned(found) => app.emit_to(MAIN, SCANNED, found),
            Outcome::Picked(color) => app.emit_to(MAIN, PICKED, color),
        };
    }
    Ok(())
}

/// Ends the capture, or the screenshot delay before it, without a
/// screenshot.
#[tauri::command]
pub fn cancel_capture<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    // The countdown's own Cancel: `count_down` hands the keyboard back.
    if window.label() == countdown::LABEL
        && let Stage::Delay(wake) = &*app.state::<Captures>().lock()
    {
        let _ = wake.send(Wake::Cancel { clicked: true });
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
/// is none. During the delay it cancels the screenshot; while the screens
/// are captured, it only makes way for another request.
fn end<R: Runtime>(app: &AppHandle<R>, outcome: Option<Outcome>) {
    // Leaving `Delay` drops its sender, which ends the wait.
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
}
