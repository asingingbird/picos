//! The screenshot delay's countdown (DESIGN.md §6.5): a small window that
//! counts the seconds down, with Cancel, where the user is: on the desktop,
//! Space, or workspace in front, over a full-screen app on macOS too, and in
//! the middle of the screen the pointer is on, moving when the pointer goes
//! to another. Rust keeps the time (`capture::count_down`).

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, Monitor, Runtime, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::capture;
use crate::commands::CommandError;
use crate::window::{self, MAIN};

/// The countdown window's label.
pub const LABEL: &str = "countdown";

/// Its title, which no other picos window has.
const TITLE: &str = "picos countdown";

/// How recently picos must have become the active app for a click on the
/// countdown's Cancel to have made it so (macOS).
#[cfg(target_os = "macos")]
const CLICK: std::time::Duration = std::time::Duration::from_secs(1);

/// The seconds left, which the countdown's page asks for as it opens, and
/// where its window is.
#[derive(Default)]
pub struct Countdowns {
    seconds: AtomicU32,
    placed: Mutex<Placed>,
}

impl Countdowns {
    fn placed(&self) -> MutexGuard<'_, Placed> {
        self.placed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct Placed {
    /// The panel's size, which the page measures; none until it has.
    size: Option<LogicalSize<f64>>,
    /// The window's corner as last placed, in `middle`'s units.
    at: Option<(i32, i32)>,
}

/// The countdown on screen, from the delay's start to its end.
pub struct Countdown<R: Runtime> {
    app: AppHandle<R>,
    window: Option<WebviewWindow<R>>,
    esc_registered: bool,
    #[cfg(target_os = "macos")]
    front: Front,
    #[cfg(target_os = "macos")]
    hid_dock: bool,
}

impl<R: Runtime> Countdown<R> {
    /// Opens the countdown with `seconds` left; its page places it once it
    /// has measured its panel (`place_countdown`). On macOS picos becomes an
    /// accessory app only when another app is in front (so the countdown can
    /// enter a full-screen Space without hiding picos when picos itself is in
    /// front). Should the window fail to open, the delay still counts down,
    /// and Esc still cancels it.
    pub fn open(app: &AppHandle<R>, webview_data: Option<&Path>, seconds: u32) -> Self {
        let countdowns = app.state::<Countdowns>();
        countdowns.seconds.store(seconds, Ordering::Relaxed);
        *countdowns.placed() = Placed::default();
        #[cfg(target_os = "macos")]
        let (front, hid_dock) = {
            let mut front = Front::default();
            front.note();
            let hid = front.other.is_some() && crate::dock::hide(app).is_ok();
            (front, hid)
        };
        let esc_registered = register_esc(app);
        Self {
            app: app.clone(),
            window: build(app, webview_data).ok(),
            esc_registered,
            #[cfg(target_os = "macos")]
            front,
            #[cfg(target_os = "macos")]
            hid_dock,
        }
    }

    /// Whether this countdown hid picos from the Dock on macOS.
    pub fn hid_dock(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.hid_dock
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// Shows `left` seconds, in the countdown and in the main window, where
    /// Esc cancels.
    pub fn tick(&self, left: u32) {
        self.app
            .state::<Countdowns>()
            .seconds
            .store(left, Ordering::Relaxed);
        let _ = self.app.emit_to(LABEL, capture::COUNTDOWN, left);
        let _ = self.app.emit_to(MAIN, capture::COUNTDOWN, left);
    }

    /// Moves the countdown to the screen the pointer is on, should the
    /// pointer have gone to another; on macOS, notes the app in front and
    /// switches to accessory only once the user leaves picos so the countdown
    /// can follow into another app's full-screen Space.
    pub fn follow(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.front.note();
            if self.front.other.is_some() && !self.hid_dock && crate::dock::hide(&self.app).is_ok()
            {
                self.hid_dock = true;
            }
        }
        if let Some(window) = &self.window {
            let _ = place(
                &self.app,
                window,
                &mut self.app.state::<Countdowns>().placed(),
            );
        }
    }

    /// Takes the countdown off screen; the main window hears 0.
    pub fn close(&mut self) {
        if self.esc_registered {
            self.esc_registered = false;
            unregister_esc(&self.app);
        }
        if let Some(window) = self.window.take() {
            let _ = window.destroy();
        }
        let _ = self.app.emit_to(MAIN, capture::COUNTDOWN, 0);
    }

    /// Closes the countdown of a cancelled screenshot, cancelled with a
    /// click on its Cancel when `clicked`. On macOS picos is a regular app
    /// again, and after such a click, which made picos the active app, the
    /// app in front before it gets the keyboard back: as the countdown
    /// closes, macOS would otherwise make picos's main window key and switch
    /// to its Space, away from the app or desktop the user was on.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub fn cancelled(mut self, clicked: bool) {
        self.close();
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSApplicationActivationOptions;

            let had_other = self.front.other.is_some();
            if clicked && let Some(front) = self.front.before_click() {
                // Queued on the main thread after the window's destruction.
                let _ = self.app.run_on_main_thread(move || {
                    front.activateWithOptions(NSApplicationActivationOptions::empty());
                });
            }
            if self.hid_dock {
                crate::dock::show(&self.app);
            }
            // If the user stayed in picos and cancelled with Esc, make sure
            // the main window has keyboard focus without switching Spaces when
            // another app was in front.
            if !clicked
                && !had_other
                && let Some(main) = self.app.get_webview_window(MAIN)
            {
                let _ = main.set_focus();
            }
        }
    }
}

impl<R: Runtime> Drop for Countdown<R> {
    fn drop(&mut self) {
        if self.esc_registered {
            self.esc_registered = false;
            unregister_esc(&self.app);
        }
    }
}

// Main-thread-owned hotkey manager used only while the screenshot delay is
// counting down.
thread_local! {
    static ESC_MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

fn esc_hotkey() -> HotKey {
    HotKey::new(None, Code::Escape)
}

/// Temporarily registers Esc for the duration of the countdown so pressing
/// Esc cancels even when another app, Space, or full-screen app has focus.
fn register_esc<R: Runtime>(app: &AppHandle<R>) -> bool {
    let hotkey = esc_hotkey();
    let esc_id = hotkey.id();
    let handle = app.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id == esc_id && event.state == HotKeyState::Pressed {
            capture::cancel_delay(&handle);
        }
    }));
    let (done, wait) = mpsc::sync_channel(1);
    if app
        .run_on_main_thread(move || {
            let ok = ESC_MANAGER.with(|slot| {
                let mut guard = slot.borrow_mut();
                if guard.is_none() {
                    *guard = GlobalHotKeyManager::new().ok();
                }
                guard
                    .as_ref()
                    .is_some_and(|manager| manager.register(hotkey).is_ok())
            });
            let _ = done.send(ok);
        })
        .is_err()
    {
        return false;
    }
    wait.recv_timeout(Duration::from_millis(500))
        .unwrap_or(false)
}

/// Unregisters the temporary Esc hotkey once the countdown ends or cancels,
/// before capture overlays open and take Esc themselves.
fn unregister_esc<R: Runtime>(app: &AppHandle<R>) {
    let hotkey = esc_hotkey();
    let (done, wait) = mpsc::sync_channel(1);
    if app
        .run_on_main_thread(move || {
            ESC_MANAGER.with(|slot| {
                if let Some(manager) = slot.borrow().as_ref() {
                    let _ = manager.unregister(hotkey);
                }
            });
            let _ = done.send(());
        })
        .is_ok()
    {
        let _ = wait.recv_timeout(Duration::from_millis(500));
    }
    GlobalHotKeyEvent::set_event_handler(None::<fn(GlobalHotKeyEvent)>);
}

/// macOS: the app the user was in before picos became the active app.
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Front {
    /// The app last seen in front, other than picos.
    other: Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>>,
    /// Since when picos has been the active app, while it is.
    picos_since: Option<std::time::Instant>,
}

#[cfg(target_os = "macos")]
impl Front {
    fn note(&mut self) {
        match capture::app_in_front() {
            Some(app) => {
                self.other = Some(app);
                self.picos_since = None;
            }
            None => {
                self.picos_since.get_or_insert_with(std::time::Instant::now);
            }
        }
    }

    /// The app to give the keyboard back to after a click on Cancel: the
    /// one in front until picos became active, if that was just now.
    fn before_click(&mut self) -> Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> {
        let just_now = self.picos_since.is_none_or(|since| since.elapsed() < CLICK);
        self.other.take().filter(|_| just_now)
    }
}

/// Builds the countdown window, transparent and empty until its page has
/// placed it and shows its panel.
fn build<R: Runtime>(
    app: &AppHandle<R>,
    webview_data: Option<&Path>,
) -> Result<WebviewWindow<R>, CommandError> {
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title(TITLE)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        // On every Space on macOS and every workspace on X11, so on the one
        // the user goes to. Windows has no such window: one opens on the
        // virtual desktop in front, and stays there.
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .resizable(false)
        // On screen without taking the keyboard from the app the user is in.
        .focused(false)
        // Cancel takes the click that would only make the window key.
        .accept_first_mouse(true)
        // GTK never makes a window smaller than it was built (`pin.rs`).
        .inner_size(1.0, 1.0)
        .initialization_script(window::platform_script());
    if let Some(dir) = webview_data {
        builder = builder.data_directory(dir.to_owned());
    }
    let window = builder.build()?;
    #[cfg(target_os = "macos")]
    capture::join_full_screen_spaces(&window)?;
    Ok(window)
}

/// Puts the window in the middle of the screen the pointer is on, unless it
/// is there already; nothing until the page has measured the panel.
fn place<R: Runtime>(
    app: &AppHandle<R>,
    window: &WebviewWindow<R>,
    placed: &mut Placed,
) -> tauri::Result<()> {
    let Some(size) = placed.size else {
        return Ok(());
    };
    let Some(screen) = pointer_screen(app)
        .or_else(|| app.get_webview_window(MAIN)?.current_monitor().ok()?)
        .or_else(|| app.primary_monitor().ok()?)
    else {
        return Ok(());
    };
    let at = middle(&screen, size);
    if placed.at == Some(at) {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    window.set_position(tauri::LogicalPosition::new(
        f64::from(at.0),
        f64::from(at.1),
    ))?;
    #[cfg(not(target_os = "macos"))]
    window.set_position(tauri::PhysicalPosition::new(at.0, at.1))?;
    window.set_size(size)?;
    placed.at = Some(at);
    Ok(())
}

/// How many of `middle`'s units a screen pixel is: tao gives each macOS
/// screen in its own scale and the pointer in the main screen's, so there
/// they are compared and placed in points; elsewhere in pixels.
fn units_per_pixel(screen: &Monitor) -> f64 {
    if cfg!(target_os = "macos") {
        1.0 / screen.scale_factor()
    } else {
        1.0
    }
}

/// The corner that centers a window of `size` on `screen`.
fn middle(screen: &Monitor, size: LogicalSize<f64>) -> (i32, i32) {
    let unit = units_per_pixel(screen);
    // The window's size in the same units.
    let window = if cfg!(target_os = "macos") {
        1.0
    } else {
        screen.scale_factor()
    };
    let (position, extent) = (screen.position(), screen.size());
    let corner = |start: i32, length: u32, own: f64| {
        let start = f64::from(start) * unit;
        let length = f64::from(length) * unit;
        (start + (length - own * window) / 2.0).round() as i32
    };
    (
        corner(position.x, extent.width, size.width),
        corner(position.y, extent.height, size.height),
    )
}

/// The screen the pointer is on; none where the system does not say where
/// the pointer is (Wayland).
fn pointer_screen<R: Runtime>(app: &AppHandle<R>) -> Option<Monitor> {
    let pointer = app.cursor_position().ok()?;
    let main_scale = if cfg!(target_os = "macos") {
        app.primary_monitor().ok()??.scale_factor()
    } else {
        1.0
    };
    let (x, y) = (pointer.x / main_scale, pointer.y / main_scale);
    app.available_monitors().ok()?.into_iter().find(|screen| {
        let unit = units_per_pixel(screen);
        let (position, extent) = (screen.position(), screen.size());
        let (left, top) = (f64::from(position.x) * unit, f64::from(position.y) * unit);
        (left..left + f64::from(extent.width) * unit).contains(&x)
            && (top..top + f64::from(extent.height) * unit).contains(&y)
    })
}

/// The seconds left of the screenshot delay, for the countdown's page as it
/// opens.
#[tauri::command]
pub fn countdown_seconds(countdowns: State<'_, Countdowns>) -> u32 {
    countdowns.seconds.load(Ordering::Relaxed)
}

/// Sizes the countdown window to its page's panel, `width` × `height` CSS
/// pixels with the room around it, and puts it in the middle of the screen
/// the pointer is on. Async, so off the main thread: placing asks the main
/// thread where the pointer and the screens are.
#[tauri::command]
pub async fn place_countdown<R: Runtime>(
    width: f64,
    height: f64,
    window: WebviewWindow<R>,
    app: AppHandle<R>,
    countdowns: State<'_, Countdowns>,
) -> Result<(), CommandError> {
    if window.label() != LABEL {
        return Ok(());
    }
    let mut placed = countdowns.placed();
    placed.size = Some(LogicalSize::new(width, height));
    placed.at = None;
    Ok(place(&app, &window, &mut placed)?)
}
