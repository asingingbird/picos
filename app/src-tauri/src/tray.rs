//! The tray icon (DESIGN.md §5.3): picos in the macOS menu bar, the Windows
//! notification area, or a Linux tray while it runs and the Settings switch
//! is on, with a menu of the tools that need no image open. The UI sets it,
//! with the menu's labels in the language it shows, whenever the switch or
//! the language changes. It goes when picos quits, as picos does when its
//! last window closes.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::menu::MenuEvent;
#[cfg(not(target_os = "macos"))]
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
const ID: &str = "picos";

/// How long the menu takes to leave the screen after a click, so a capture
/// started from it does not show it.
const MENU_GONE: Duration = Duration::from_millis(250);

// The menu's items.
pub const SCREENSHOT_WINDOW: &str = "tray-screenshot-window";
pub const SCREENSHOT_AREA: &str = "tray-screenshot-area";
pub const SCREENSHOT_FULLSCREEN: &str = "tray-screenshot-fullscreen";
pub const SCAN_QR_IMAGE: &str = "tray-scan-qr-image";
pub const SCAN_QR_SCREEN: &str = "tray-scan-qr-screen";
pub const SCAN_QR_CLIPBOARD: &str = "tray-scan-qr-clipboard";
pub const PICK_COLOR: &str = "tray-pick-color";
pub const SHOW: &str = "tray-show";
pub const OPEN: &str = "tray-open";
pub const SETTINGS: &str = "tray-settings";
pub const QUIT: &str = "tray-quit";

/// The menu's labels, in the language the UI shows.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Labels {
    pub screenshot: String,
    pub screenshot_window: String,
    pub screenshot_area: String,
    pub screenshot_fullscreen: String,
    pub scan_qr: String,
    pub scan_qr_image: String,
    pub scan_qr_screen: String,
    pub scan_qr_clipboard: String,
    pub has_image: bool,
    pub pick_screen_color: String,
    pub show: String,
    pub open: String,
    pub settings: String,
    pub quit: String,
}

/// Shows the tray icon with a menu of `labels`, or removes it for `None`.
/// On macOS this delegates to the windowless `.accessory` helper process
/// (`tray_helper.rs`) so the native menu opens over other apps' full-screen
/// Spaces on macOS 27.2+.
#[tauri::command]
pub fn set_tray<R: Runtime>(labels: Option<Labels>, app: AppHandle<R>) -> Result<(), CommandError> {
    #[cfg(target_os = "macos")]
    {
        app.state::<crate::tray_helper::TrayHelper>()
            .set(&app, labels.as_ref())
            .map_err(picos_core::Error::Io)?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(labels) = labels else {
            app.remove_tray_by_id(ID);
            return Ok(());
        };
        let menu = menu(&app, &labels)?;
        if let Some(tray) = app.tray_by_id(ID) {
            tray.set_menu(Some(menu))?;
            return Ok(());
        }
        TrayIconBuilder::with_id(ID)
            .tooltip("picos")
            .menu(&menu)
            // A click on a notification area or tray icon shows the app, and
            // the menu is a right-click away.
            .show_menu_on_left_click(false)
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
            })
            .build(&app)?;
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn menu<R: Runtime>(app: &AppHandle<R>, labels: &Labels) -> tauri::Result<Menu<R>> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let screenshot_sub = Submenu::with_items(
        app,
        &labels.screenshot,
        true,
        &[
            &item(SCREENSHOT_WINDOW, &labels.screenshot_window)?,
            &item(SCREENSHOT_AREA, &labels.screenshot_area)?,
            &item(SCREENSHOT_FULLSCREEN, &labels.screenshot_fullscreen)?,
        ],
    )?;
    let scan_image = MenuItem::with_id(
        app,
        SCAN_QR_IMAGE,
        &labels.scan_qr_image,
        labels.has_image,
        None::<&str>,
    )?;
    let scan_qr_sub = Submenu::with_items(
        app,
        &labels.scan_qr,
        true,
        &[
            &scan_image,
            &item(SCAN_QR_SCREEN, &labels.scan_qr_screen)?,
            &item(SCAN_QR_CLIPBOARD, &labels.scan_qr_clipboard)?,
        ],
    )?;
    Menu::with_items(
        app,
        &[
            &screenshot_sub,
            &scan_qr_sub,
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
    handle_id(app, event.id().as_ref());
}

/// Dispatches a clicked tray menu item ID (either from Tauri's in-process menu
/// or from the macOS `.accessory` tray helper).
pub fn handle_id<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        SCREENSHOT_WINDOW => capture_screen(app, Purpose::ScreenshotWindow),
        SCREENSHOT_AREA => capture_screen(app, Purpose::ScreenshotArea),
        SCREENSHOT_FULLSCREEN => capture_screen(app, Purpose::ScreenshotFullscreen),
        SCAN_QR_IMAGE => run_in_main(app, "scanImageQr"),
        SCAN_QR_SCREEN => capture_screen(app, Purpose::ScanQr),
        SCAN_QR_CLIPBOARD => run_in_main(app, "scanClipboardQr"),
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
        let delay = if purpose.is_screenshot() {
            app.state::<SettingsFile>().load().screenshot_delay
        } else {
            0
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
