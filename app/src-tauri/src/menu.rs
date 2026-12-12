//! The macOS menu bar (DESIGN.md §10.5): Tauri's default one, whose About
//! item opens picos's About sheet rather than the standard About panel,
//! which shows neither picos's license nor its third-party notices.

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Runtime};

/// Asks the main window to show the About sheet.
pub const ABOUT_REQUESTED: &str = "about-requested";

/// The menu ID of picos's About item.
const ABOUT: &str = "about";

/// Tauri's default menu bar with the first item of the app menu, the
/// standard About item, replaced by one of picos's own with the same label.
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() {
        app_menu.remove_at(0)?;
        let label = format!("About {}", app.package_info().name);
        let about = MenuItem::with_id(app, ABOUT, label, true, None::<&str>)?;
        app_menu.insert(&about, 0)?;
    }
    Ok(menu)
}

/// Handles a click on one of picos's own menu bar items.
pub fn handle<R: Runtime>(app: &AppHandle<R>, event: &MenuEvent) {
    if event.id().as_ref() == ABOUT {
        // Nothing to report if the window is gone: the app is closing.
        let _ = app.emit(ABOUT_REQUESTED, ());
    }
}
