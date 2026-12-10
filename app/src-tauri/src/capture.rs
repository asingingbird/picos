//! Screenshots (DESIGN.md §6.5). Every monitor is captured at once, before
//! any overlay is on screen; each frozen frame is written to the cache and
//! registered like any opened file, so its overlay window shows it through
//! `picos://` as the viewer shows images. The overlay returns a rectangle in
//! the frame's pixels, which is cut from the frame kept in memory. A
//! screenshot is saved as a PNG in the Screenshots folder and the main
//! window opens it in the annotate tool; a QR scan (§6.6) reads the codes in
//! the rectangle and sends them to the main window, saving nothing; a color
//! pick (§6.10) reads the one pixel clicked, converts it from the display's
//! color profile to sRGB, and sends its color the same way.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use image::{DynamicImage, RgbImage};
use picos_capture::{Area, Units};
use picos_core::color::{Color, ToSrgb};
use picos_core::export::{self, Embedded, ExportFormat, ExportOptions};
use picos_core::qr::{self, Found};
use picos_core::render::{self, Encoding};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, State, Webview,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::color::PickedColor;
use crate::commands::CommandError;
use crate::profile::Profile;
use crate::registry::Registry;
use crate::window::{self, MAIN};

/// Overlay windows are named this, then the index of their monitor.
pub const OVERLAY: &str = "capture-";

/// Event telling the main window a screenshot was saved, with its path.
pub const CAPTURED: &str = "capture-saved";

/// Event giving the main window the codes a screen-area scan found.
pub const SCANNED: &str = "capture-scanned";

/// Event giving the main window the color of the screen pixel picked.
pub const PICKED: &str = "capture-picked";

/// How long the main window gets to disappear before the screen is
/// captured, so a screenshot taken from picos does not show picos.
const HIDE_DELAY: Duration = Duration::from_millis(250);

/// Where capture keeps its frames, the webview data the overlays share with
/// the main window (WebView2 wants one environment per process), and the
/// folder screenshots go to when the profile names one.
pub struct Captures {
    frames: PathBuf,
    webview_data: Option<PathBuf>,
    screenshots: Option<PathBuf>,
    session: Mutex<Option<Session>>,
}

/// One capture, from the shortcut, button, or menu to Save or Cancel.
struct Session {
    screens: Vec<Screen>,
    purpose: Purpose,
    /// Whether the main window was showing, so Cancel brings it back.
    main_was_visible: bool,
}

/// What a capture is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    /// A screenshot, saved and opened for annotating.
    Screenshot,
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
    image: RgbImage,
    /// The color profile `image`'s values are in (`None`: sRGB), which its
    /// frame file carries too.
    icc_profile: Option<Arc<[u8]>>,
    frame: u64,
    file: PathBuf,
    units: Units,
    place: (i32, i32, u32, u32),
    primary: bool,
    windows: Vec<Area>,
}

impl Captures {
    pub fn new(profile: &Profile) -> Self {
        Self {
            frames: profile.cache.join("captures"),
            webview_data: profile.webview.clone(),
            screenshots: profile.screenshots.clone(),
            session: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What an overlay shows: its monitor's frozen frame, and the windows on it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlay {
    /// The frame's registry ID, for `picos://`.
    pub frame: u64,
    pub width: u32,
    pub height: u32,
    /// Front to back, in the frame's pixels.
    pub windows: Vec<OverlayWindow>,
    /// What the capture is for, which the overlay's hint tells.
    pub purpose: Purpose,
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
/// While a capture is open, another request brings its overlays forward.
#[tauri::command]
pub async fn start_capture<R: Runtime>(
    purpose: Purpose,
    app: AppHandle<R>,
    captures: State<'_, Captures>,
    registry: State<'_, Registry>,
) -> Result<(), CommandError> {
    if captures.lock().is_some() {
        focus_overlays(&app);
        return Ok(());
    }
    let main = app.get_webview_window(MAIN);
    let main_was_visible = main.as_ref().is_some_and(|main| {
        main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(false)
    });
    if main_was_visible && let Some(main) = &main {
        main.hide()?;
    }
    let started = begin(&app, &captures, &registry, purpose, main_was_visible).await;
    if started.is_err() {
        // Nothing to choose from: picos comes back as it was.
        end(&app, None);
        if main_was_visible && let Some(main) = &main {
            let _ = main.show();
        }
    }
    started
}

async fn begin<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    registry: &Registry,
    purpose: Purpose,
    main_was_visible: bool,
) -> Result<(), CommandError> {
    let frames = captures.frames.clone();
    let mut screens = tauri::async_runtime::spawn_blocking(move || {
        if main_was_visible {
            std::thread::sleep(HIDE_DELAY);
        }
        capture_screens(&frames)
    })
    .await??;
    for screen in &mut screens {
        let info = picos_core::probe::probe_file(&screen.file)?;
        let modified = fs::metadata(&screen.file)
            .and_then(|meta| meta.modified())
            .ok();
        screen.frame = registry.register(&screen.file, info, modified);
    }
    // In place before the overlays load, which ask for it.
    let places: Vec<_> = screens
        .iter()
        .map(|screen| (screen.units, screen.place))
        .collect();
    *captures.lock() = Some(Session {
        screens,
        purpose,
        main_was_visible,
    });
    for (index, (units, place)) in places.into_iter().enumerate() {
        open_overlay(app, captures, index, units, place)?;
    }
    Ok(())
}

/// Every monitor's pixels, each also written to `frames` as a fast PNG for
/// its overlay to show. The PNG carries the display's profile, so the
/// overlay shows the frozen screen in the colors the screen had.
fn capture_screens(frames: &Path) -> Result<Vec<Screen>, CommandError> {
    let screens = picos_capture::capture(std::process::id())?;
    fs::create_dir_all(frames)?;
    screens
        .into_iter()
        .enumerate()
        .map(|(index, screen)| {
            // Screens have no transparency, whatever alpha the OS reports.
            let image = DynamicImage::ImageRgba8(screen.image).to_rgb8();
            let file = frames.join(format!("frame-{index}.png"));
            let encoded = render::encode(
                &DynamicImage::ImageRgb8(image.clone()),
                screen.icc_profile.as_deref(),
                Encoding::Png,
            )?;
            fs::write(&file, encoded.bytes)?;
            Ok(Screen {
                image,
                icc_profile: screen.icc_profile.map(Arc::from),
                frame: 0,
                file,
                units: screen.units,
                place: (screen.x, screen.y, screen.width, screen.height),
                primary: screen.primary,
                windows: screen.windows,
            })
        })
        .collect()
}

/// Opens the hidden overlay for monitor `index`, laid exactly over it. It
/// shows itself once its frame has loaded (`show_overlay`).
fn open_overlay<R: Runtime>(
    app: &AppHandle<R>,
    captures: &Captures,
    index: usize,
    units: Units,
    (x, y, width, height): (i32, i32, u32, u32),
) -> Result<(), CommandError> {
    let label = format!("{OVERLAY}{index}");
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::default())
        .title("picos")
        .decorations(false)
        .always_on_top(true)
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
    let session = captures.lock();
    let session = session.as_ref().ok_or(CommandError::NoCapture)?;
    let screen = screen_index(&window)
        .and_then(|index| session.screens.get(index))
        .ok_or(CommandError::NoCapture)?;
    Ok(Overlay {
        frame: screen.frame,
        width: screen.image.width(),
        height: screen.image.height(),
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

/// Shows the overlay `window` once its frame is on screen; the one on the
/// primary monitor takes the keyboard, for Esc and Return.
#[tauri::command]
pub fn show_overlay<R: Runtime>(
    window: WebviewWindow<R>,
    captures: State<'_, Captures>,
) -> Result<(), CommandError> {
    let primary = {
        let session = captures.lock();
        let screens = &session.as_ref().ok_or(CommandError::NoCapture)?.screens;
        let index = screen_index(&window).ok_or(CommandError::NoCapture)?;
        screens.get(index).is_some_and(|screen| screen.primary)
            || (index == 0 && !screens.iter().any(|screen| screen.primary))
    };
    window.show()?;
    if primary {
        window.set_focus()?;
        // Built unfocused, the overlay's webview is not the one that takes
        // keys (wry gives it the keyboard only in a window built focused),
        // so Esc, Return, and the arrow keys would wait for a first click.
        AsRef::<Webview<R>>::as_ref(&window).set_focus()?;
    }
    Ok(())
}

fn focus_overlays<R: Runtime>(app: &AppHandle<R>) {
    for (label, overlay) in app.webview_windows() {
        if label.starts_with(OVERLAY) {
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
    let (image, icc_profile, purpose) = {
        let session = captures.lock();
        let session = session.as_ref().ok_or(CommandError::NoCapture)?;
        let screen = session.screens.get(index).ok_or(CommandError::NoCapture)?;
        (
            cut(&screen.image, selection).ok_or(CommandError::NoCapture)?,
            screen.icc_profile.clone(),
            session.purpose,
        )
    };
    let outcome = match purpose {
        Purpose::Screenshot => {
            let folder = screenshots_folder(&app, &captures)?;
            let path =
                tauri::async_runtime::spawn_blocking(move || save(&folder, &image)).await??;
            Outcome::Saved(path)
        }
        Purpose::ScanQr => Outcome::Scanned(
            tauri::async_runtime::spawn_blocking(move || {
                qr::decode(&DynamicImage::ImageRgb8(image))
            })
            .await?,
        ),
        Purpose::PickColor => Outcome::Picked(PickedColor::from(screen_color(
            image.get_pixel(0, 0).0,
            icc_profile.as_deref(),
        ))),
    };
    end(&app, Some(outcome));
    Ok(())
}

/// Ends the capture without a screenshot.
#[tauri::command]
pub fn cancel_capture<R: Runtime>(app: AppHandle<R>) {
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

/// Closes the overlays, removes the frames, and brings the main window back
/// with the capture's outcome, or as it was when there is none.
fn end<R: Runtime>(app: &AppHandle<R>, outcome: Option<Outcome>) {
    let Some(session) = app.state::<Captures>().lock().take() else {
        return;
    };
    for (label, overlay) in app.webview_windows() {
        if label.starts_with(OVERLAY) {
            let _ = overlay.destroy();
        }
    }
    for screen in &session.screens {
        let _ = fs::remove_file(&screen.file);
    }
    let Some(main) = app.get_webview_window(MAIN) else {
        return;
    };
    if outcome.is_some() || session.main_was_visible {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
    let _ = match outcome {
        Some(Outcome::Saved(path)) => app.emit_to(MAIN, CAPTURED, path.to_string_lossy()),
        Some(Outcome::Scanned(found)) => app.emit_to(MAIN, SCANNED, found),
        Some(Outcome::Picked(color)) => app.emit_to(MAIN, PICKED, color),
        None => Ok(()),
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
