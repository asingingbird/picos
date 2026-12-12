//! The tray icon (DESIGN.md §5.3): picos in the macOS menu bar, the Windows
//! notification area, or a Linux tray while it runs and the Settings switch
//! is on, with a menu of the tools that need no image open. The UI sets it,
//! with the menu's labels in the language it shows, whenever the switch or
//! the language changes. It goes when picos quits, as picos does when its
//! last window closes.

use std::time::Duration;

use serde::Deserialize;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::capture::{self, Purpose};
use crate::commands::CommandError;
use crate::settings::SettingsFile;
use crate::window::{self, MAIN};

/// Event asking the main window to run an action chosen in the tray menu,
/// with its action ID (`lib/shortcuts.ts`).
pub const ACTION: &str = "tray-action";

/// The tray icon's ID.
const ID: &str = "picos";

/// How long the menu takes to leave the screen after a click, so a capture
/// started from it does not show it.
const MENU_GONE: Duration = Duration::from_millis(250);

// The menu's items.
const SCREENSHOT: &str = "tray-screenshot";
const SCAN_QR: &str = "tray-scan-qr";
const PICK_COLOR: &str = "tray-pick-color";
const SHOW: &str = "tray-show";
const OPEN: &str = "tray-open";
const SETTINGS: &str = "tray-settings";
const QUIT: &str = "tray-quit";

/// The menu's labels, in the language the UI shows.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Labels {
    screenshot: String,
    scan_screen_qr: String,
    pick_screen_color: String,
    show: String,
    open: String,
    settings: String,
    quit: String,
}

/// Shows the tray icon with a menu of `labels`, or removes it for `None`.
/// Not async, so on the main thread: Tauri's tray icon is a reference
/// count that is not thread-safe, and AppKit takes the icon out of the menu
/// bar where its last reference drops, which it allows only there (picos
/// crashed when the switch was turned off).
#[tauri::command]
pub fn set_tray<R: Runtime>(labels: Option<Labels>, app: AppHandle<R>) -> Result<(), CommandError> {
    let Some(labels) = labels else {
        app.remove_tray_by_id(ID);
        return Ok(());
    };
    let menu = menu(&app, &labels)?;
    if let Some(tray) = app.tray_by_id(ID) {
        tray.set_menu(Some(menu))?;
        return Ok(());
    }
    let builder = TrayIconBuilder::with_id(ID)
        .tooltip("picos")
        .menu(&menu)
        // The menu bar's icons open their menu on a click; a click on a
        // notification area or tray icon shows the app, and the menu is a
        // right-click away.
        .show_menu_on_left_click(cfg!(target_os = "macos"));
    // macOS draws the template's outline in the menu bar's own color.
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(tauri::include_image!("icons/tray-template.png"));
    #[cfg(not(target_os = "macos"))]
    let builder = builder
        .icon(tauri::include_image!("icons/32x32.png"))
        .on_tray_icon_event(|tray, event| {
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};

            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    builder.build(&app)?;
    Ok(())
}

fn menu<R: Runtime>(app: &AppHandle<R>, labels: &Labels) -> tauri::Result<Menu<R>> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    Menu::with_items(
        app,
        &[
            &item(SCREENSHOT, &labels.screenshot)?,
            &item(SCAN_QR, &labels.scan_screen_qr)?,
            &item(PICK_COLOR, &labels.pick_screen_color)?,
            &PredefinedMenuItem::separator(app)?,
            &item(SHOW, &labels.show)?,
            &item(OPEN, &labels.open)?,
            &item(SETTINGS, &labels.settings)?,
            &PredefinedMenuItem::separator(app)?,
            &item(QUIT, &labels.quit)?,
        ],
    )
}

/// Handles a click on an item of the tray menu. Every menu's events come
/// here, so others are let be.
pub fn handle<R: Runtime>(app: &AppHandle<R>, event: &MenuEvent) {
    match event.id().as_ref() {
        SCREENSHOT => capture_screen(app, Purpose::Screenshot),
        SCAN_QR => capture_screen(app, Purpose::ScanQr),
        PICK_COLOR => capture_screen(app, Purpose::PickColor),
        SHOW => show_main(app),
        OPEN => run_in_main(app, "open"),
        SETTINGS => run_in_main(app, "settings"),
        // As the window's close button does: the settings are saved first,
        // and picos quits with its last window.
        QUIT => match app.get_webview_window(MAIN) {
            Some(main) => {
                let _ = main.close();
            }
            None => app.exit(0),
        },
        _ => {}
    }
}

/// Captures the screen once the menu has left it, a screenshot after the
/// delay set in Settings, as Take Screenshot inside picos waits.
fn capture_screen<R: Runtime>(app: &AppHandle<R>, purpose: Purpose) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let delay = match purpose {
            Purpose::Screenshot => app.state::<SettingsFile>().load().screenshot_delay,
            Purpose::ScanQr | Purpose::PickColor => 0,
        };
        if delay == 0 {
            let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(MENU_GONE)).await;
        }
        capture::start_outside(&app, purpose, delay).await;
    });
}

fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(main) = app.get_webview_window(MAIN) {
        window::bring_forward(&main);
    }
}

/// Brings the main window forward and has it run `action`, which needs it.
fn run_in_main<R: Runtime>(app: &AppHandle<R>, action: &str) {
    show_main(app);
    let _ = app.emit_to(MAIN, ACTION, action);
}
