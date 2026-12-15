//! Pin windows (DESIGN.md §6.5): the image as shown, floating above every
//! other window in a borderless, transparent window of its own, so it can
//! be moved, zoomed, faded, and made to let clicks through. Pins belong to
//! the picos session: they close with the main window, so picos never keeps
//! running without one (G2).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
#[cfg(target_os = "macos")]
use tauri::{LogicalPosition, LogicalSize};

use crate::commands::CommandError;
use crate::profile::Profile;
use crate::registry::Registry;
use crate::window::{self, MAIN};

/// Pin windows are named this, then a number.
pub const PIN: &str = "pin-";

/// Event telling the main window how many pins are open (`PinsState`).
pub const PINS_CHANGED: &str = "pins-changed";

/// Event telling a pin that clicks reach it again.
pub const PIN_RELEASED: &str = "pin-released";

/// A new pin covers at most this share of its screen's work area.
const FIT: f64 = 2.0 / 3.0;

/// Each new pin is moved this far (logical pixels) from the last, so pins
/// made one after another do not hide each other.
const CASCADE: f64 = 24.0;

pub struct Pins {
    webview_data: Option<PathBuf>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    made: u64,
    open: HashMap<String, Pin>,
}

#[derive(Debug, Clone, Copy)]
struct Pin {
    image: u64,
    width: u32,
    height: u32,
    /// Screen pixels per image pixel when the pin opened.
    scale: f64,
    click_through: bool,
}

/// What a pin window shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinInfo {
    /// The registry ID of the image, for `picos://` and Copy.
    pub image: u64,
    /// The image's size as shown, in its pixels.
    pub width: u32,
    pub height: u32,
    /// Screen pixels per image pixel the window opened at.
    pub scale: f64,
}

/// The open pins, for the main window's Make Pins Clickable and Close All
/// Pins.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinsState {
    pub count: usize,
    pub click_through: usize,
}

impl Pins {
    pub fn new(profile: &Profile) -> Self {
        Self {
            webview_data: profile.webview.clone(),
            inner: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> PinsState {
        let inner = self.lock();
        PinsState {
            count: inner.open.len(),
            click_through: inner.open.values().filter(|pin| pin.click_through).count(),
        }
    }

    /// The registry image ID shown by pin window `label`, if that pin is open.
    pub(crate) fn image_for(&self, label: &str) -> Option<u64> {
        self.lock().open.get(label).map(|pin| pin.image)
    }
}

/// Pins the image `id` as it shows (its edits applied), at one screen pixel
/// per image pixel unless that is more than two thirds of the main window's
/// screen, centered on that screen. Async: on Windows, building a window in
/// a synchronous command deadlocks (WebView2; Tauri's `WebviewWindowBuilder`
/// documents it).
#[tauri::command]
pub async fn pin_image<R: Runtime>(
    id: u64,
    app: AppHandle<R>,
    registry: State<'_, Registry>,
    pins: State<'_, Pins>,
) -> Result<(), CommandError> {
    let entry = registry.get(id).ok_or(CommandError::UnknownImage(id))?;
    let (width, height) = (entry.info.width.max(1), entry.info.height.max(1));
    let monitor = app
        .get_webview_window(MAIN)
        .and_then(|main| main.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let made = {
        let mut inner = pins.lock();
        inner.made += 1;
        inner.made
    };
    let (scale, target_scale, size, position) = match &monitor {
        Some(monitor) => {
            let area = monitor.work_area();
            let target_scale = monitor.scale_factor().max(1.0);
            let (area_width, area_height) =
                (f64::from(area.size.width), f64::from(area.size.height));
            let scale = (FIT * area_width / f64::from(width))
                .min(FIT * area_height / f64::from(height))
                .min(1.0);
            let size = PhysicalSize::new(scaled(width, scale), scaled(height, scale));
            // The cascade wraps after eight pins so they stay on screen.
            let step = CASCADE * target_scale * ((made - 1) % 8) as f64;
            let position = PhysicalPosition::new(
                area.position.x + ((area_width - f64::from(size.width)) / 2.0 + step) as i32,
                area.position.y + ((area_height - f64::from(size.height)) / 2.0 + step) as i32,
            );
            (scale, target_scale, size, Some(position))
        }
        None => (1.0, 1.0, PhysicalSize::new(width, height), None),
    };
    #[cfg(not(target_os = "macos"))]
    let _ = target_scale;

    let label = format!("{PIN}{made}");
    let name = entry.path.file_name().map_or_else(
        || "picos".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::default())
        .title(name)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .initialization_script(window::platform_script());
    // GTK never makes a window that cannot be resized smaller than the size
    // it was built at, Tauri's 800 × 600 when none is given, so a smaller
    // pin was stretched to that and could not shrink below it. Built at one
    // point, it takes any size `set_size` gives it.
    #[cfg(target_os = "linux")]
    let builder = builder.inner_size(1.0, 1.0);
    let builder = match &pins.webview_data {
        Some(dir) => builder.data_directory(dir.clone()),
        None => builder,
    };
    // Insert the pin record BEFORE building the webview so an early `pin_info`
    // call during mount never races ahead of state insertion (#38).
    pins.lock().open.insert(
        label.clone(),
        Pin {
            image: id,
            width,
            height,
            scale,
            click_through: false,
        },
    );
    let setup = (|| -> tauri::Result<WebviewWindow<R>> {
        let window = builder.build()?;
        // Position onto the target monitor BEFORE sizing so mixed-DPI setups
        // do not apply the primary monitor's scale factor to the target size.
        // On macOS, pass Logical coordinates derived from the target monitor's
        // scale factor so `tao` does not divide by the primary monitor's scale (#37).
        #[cfg(target_os = "macos")]
        {
            if let Some(position) = position {
                window.set_position(LogicalPosition::new(
                    f64::from(position.x) / target_scale,
                    f64::from(position.y) / target_scale,
                ))?;
            }
            window.set_size(LogicalSize::new(
                f64::from(size.width) / target_scale,
                f64::from(size.height) / target_scale,
            ))?;
        }
        #[cfg(not(target_os = "macos"))]
        {
            if let Some(position) = position {
                window.set_position(position)?;
            }
            window.set_size(size)?;
        }
        Ok(window)
    })();
    let window = match setup {
        Ok(window) => window,
        Err(error) => {
            pins.lock().open.remove(&label);
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.destroy();
            }
            return Err(error.into());
        }
    };
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            handle.state::<Pins>().lock().open.remove(&label);
            changed(&handle);
        }
    });
    changed(&app);
    Ok(())
}

fn scaled(pixels: u32, scale: f64) -> u32 {
    ((f64::from(pixels) * scale).round() as u32).max(1)
}

/// What the pin window calling it shows.
#[tauri::command]
pub fn pin_info<R: Runtime>(
    window: WebviewWindow<R>,
    pins: State<'_, Pins>,
) -> Result<PinInfo, CommandError> {
    let pin = *pins
        .lock()
        .open
        .get(window.label())
        .ok_or(CommandError::NoPin)?;
    Ok(PinInfo {
        image: pin.image,
        width: pin.width,
        height: pin.height,
        scale: pin.scale,
    })
}

/// Shows the pin window calling it once its image is on screen.
#[tauri::command]
pub fn show_pin<R: Runtime>(
    window: WebviewWindow<R>,
    pins: State<'_, Pins>,
) -> Result<(), CommandError> {
    let label = window.label();
    if !label.starts_with(PIN) || !pins.lock().open.contains_key(label) {
        return Err(CommandError::NoPin);
    }
    window.show()?;
    window.set_focus()?;
    Ok(())
}

/// Lets clicks through the pin window calling it to whatever is below, or
/// stops; while they go through, only the main window can stop it.
#[tauri::command]
pub fn set_pin_click_through<R: Runtime>(
    on: bool,
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    pins: State<'_, Pins>,
) -> Result<(), CommandError> {
    let label = window.label();
    if !label.starts_with(PIN) || !pins.lock().open.contains_key(label) {
        return Err(CommandError::NoPin);
    }
    window.set_ignore_cursor_events(on)?;
    if let Some(pin) = pins.lock().open.get_mut(label) {
        pin.click_through = on;
    }
    changed(&app);
    Ok(())
}

/// Makes every pin take clicks again.
#[tauri::command]
pub fn release_pins<R: Runtime>(
    app: AppHandle<R>,
    pins: State<'_, Pins>,
) -> Result<(), CommandError> {
    let targets: Vec<String> = pins
        .lock()
        .open
        .iter()
        .filter(|(_, pin)| pin.click_through)
        .map(|(label, _)| label.clone())
        .collect();
    let mut first_error = None;
    for label in targets {
        let Some(window) = app.get_webview_window(&label) else {
            if let Some(pin) = pins.lock().open.get_mut(&label) {
                pin.click_through = false;
            }
            continue;
        };
        match window.set_ignore_cursor_events(false) {
            Ok(()) => {
                if let Some(pin) = pins.lock().open.get_mut(&label) {
                    pin.click_through = false;
                }
                let _ = app.emit_to(label.as_str(), PIN_RELEASED, ());
            }
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(CommandError::Task(error));
                }
            }
        }
    }
    changed(&app);
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Closes every pin.
#[tauri::command]
pub fn close_pins<R: Runtime>(app: AppHandle<R>) {
    close_all(&app);
}

/// The open pins.
#[tauri::command]
pub fn pins_state(pins: State<'_, Pins>) -> PinsState {
    pins.state()
}

/// Closes every pin window: Close All Pins, and the main window closing.
pub fn close_all<R: Runtime>(app: &AppHandle<R>) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(PIN) {
            let _ = window.destroy();
        }
    }
}

fn changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit_to(MAIN, PINS_CHANGED, app.state::<Pins>().state());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_isolate_image_ids_and_track_click_through_state() {
        let pins = Pins {
            webview_data: None,
            inner: Mutex::default(),
        };
        assert_eq!(pins.image_for("pin-1"), None);
        assert_eq!(pins.state().count, 0);
        assert_eq!(pins.state().click_through, 0);

        {
            let mut inner = pins.lock();
            inner.open.insert(
                "pin-1".into(),
                Pin {
                    image: 10,
                    width: 100,
                    height: 80,
                    scale: 1.0,
                    click_through: false,
                },
            );
            inner.open.insert(
                "pin-2".into(),
                Pin {
                    image: 20,
                    width: 200,
                    height: 150,
                    scale: 1.0,
                    click_through: true,
                },
            );
        }

        assert_eq!(pins.image_for("pin-1"), Some(10));
        assert_eq!(pins.image_for("pin-2"), Some(20));
        assert_eq!(pins.image_for("pin-3"), None);
        let state = pins.state();
        assert_eq!(state.count, 2);
        assert_eq!(state.click_through, 1);
    }
}
