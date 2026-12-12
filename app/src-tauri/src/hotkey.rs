//! The system-wide screenshot shortcut (DESIGN.md §6.5): Take Screenshot's
//! chord, registered with the OS while picos runs, so it captures the
//! screen when another app is in front, on another virtual desktop or
//! workspace, or over a full-screen app. The UI resolves the chord
//! (`lib/shortcuts.ts`) and sets it here whenever it or the Settings switch
//! changes. Wayland offers an app no shortcut of its own to register, so
//! there it is unavailable.

use std::sync::{Mutex, PoisonError, mpsc};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_global_shortcut::{
    Builder, GlobalShortcut, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
};

use crate::capture;
use crate::commands::CommandError;
use crate::window::MAIN;

/// Event telling the main window its chord was pressed while it had the
/// keyboard. The OS gave the key press to the system-wide shortcut instead
/// of the page, so the page takes it as the key press it was: picos's own
/// shortcut, with the screenshot delay.
pub const PRESSED: &str = "screenshot-shortcut";

/// What became of the chord asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Registered: pressing it anywhere takes a screenshot.
    On,
    /// None was asked for.
    Off,
    /// The OS refused it, as when another app has it.
    Taken,
    /// A chord picos does not register system-wide (`shortcut`).
    Unsuitable,
    /// This system gives apps no shortcuts of their own (Wayland).
    Unavailable,
}

/// The shortcut registered now.
#[derive(Default)]
pub struct Registered(Mutex<Option<Shortcut>>);

/// Registers `chord` system-wide in place of the one before, or none for
/// `None`.
#[tauri::command]
pub async fn set_screenshot_shortcut<R: Runtime>(
    chord: Option<String>,
    app: AppHandle<R>,
    registered: State<'_, Registered>,
) -> Result<Status, CommandError> {
    if wayland() {
        return Ok(Status::Unavailable);
    }
    let wanted = chord.map(|chord| shortcut(&chord, cfg!(target_os = "macos")));
    let next = wanted.flatten();
    let mut current = registered.0.lock().unwrap_or_else(PoisonError::into_inner);
    if next.is_some() && *current == next {
        return Ok(Status::On);
    }
    if let Some(old) = current.take() {
        let _ = app.global_shortcut().unregister(old);
    }
    let Some(next) = next else {
        return Ok(if wanted.is_some() {
            Status::Unsuitable
        } else {
            Status::Off
        });
    };
    if !start_plugin(&app) {
        return Ok(Status::Unavailable);
    }
    Ok(match app.global_shortcut().register(next) {
        Ok(()) => {
            *current = Some(next);
            Status::On
        }
        Err(_) => Status::Taken,
    })
}

/// The OS shortcut for a picos chord such as `Mod+Shift+X`, `Mod` being ⌘
/// on macOS (`mac`) and Ctrl elsewhere. `None` for a chord picos keeps to
/// itself: one without ⌘, Ctrl, or Alt would take a key every app types
/// with (but a function key or Print Screen), and a symbol (`/`, `?`) is
/// on a different key in each keyboard layout.
fn shortcut(chord: &str, mac: bool) -> Option<Shortcut> {
    // A chord ending in `+` (`Mod++`) leaves its key empty here.
    let (modifiers, key) = chord.rsplit_once('+').unwrap_or(("", chord));
    if key.chars().count() == 1 && !key.chars().all(|char| char.is_ascii_alphanumeric()) {
        return None;
    }
    let mut mods = Modifiers::empty();
    for modifier in modifiers.split('+').filter(|part| !part.is_empty()) {
        mods |= match modifier {
            "Mod" if mac => Modifiers::SUPER,
            "Mod" | "Ctrl" => Modifiers::CONTROL,
            "Alt" => Modifiers::ALT,
            "Shift" => Modifiers::SHIFT,
            _ => return None,
        };
    }
    let code = key.parse::<Shortcut>().ok()?.key;
    let free_key = key == "PrintScreen"
        || key
            .strip_prefix('F')
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=24).contains(&number));
    let held = mods.intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT);
    (held || free_key).then(|| Shortcut::new(Some(mods), code))
}

/// Starts the plugin the first time a shortcut is set, on the main thread,
/// where the OS delivers hot keys on Windows and macOS; false if it could
/// not start. Not at launch: on X11 its thread wakes every 50 ms, which a
/// user who turned the shortcut off should not pay for.
fn start_plugin<R: Runtime>(app: &AppHandle<R>) -> bool {
    if app.try_state::<GlobalShortcut<R>>().is_some() {
        return true;
    }
    let (started, done) = mpsc::channel();
    let handle = app.clone();
    let sent = app.run_on_main_thread(move || {
        let plugin = Builder::new()
            .with_handler(|app, _, event| {
                if event.state == ShortcutState::Pressed {
                    pressed(app);
                }
            })
            .build();
        let _ = started.send(handle.plugin(plugin).is_ok());
    });
    sent.is_ok() && done.recv().unwrap_or(false)
}

/// With picos in front the press is picos's own shortcut, which the page
/// handles; otherwise it captures the screen as it is now.
fn pressed<R: Runtime>(app: &AppHandle<R>) {
    let in_front = app
        .get_webview_window(MAIN)
        .is_some_and(|main| main.is_focused().unwrap_or(false));
    if in_front {
        let _ = app.emit_to(MAIN, PRESSED, ());
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        capture::start_outside(&app, capture::Purpose::Screenshot, 0).await;
    });
}

/// Whether this is a Wayland session, where only the compositor binds keys
/// for every app.
#[cfg(target_os = "linux")]
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var_os("XDG_SESSION_TYPE").is_some_and(|session| session == "wayland")
}

#[cfg(not(target_os = "linux"))]
fn wayland() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use tauri_plugin_global_shortcut::Code;

    use super::*;

    #[test]
    fn mod_is_command_on_macos_and_ctrl_elsewhere() {
        assert_eq!(
            shortcut("Mod+Shift+X", true),
            Some(Shortcut::new(
                Some(Modifiers::SUPER | Modifiers::SHIFT),
                Code::KeyX
            ))
        );
        assert_eq!(
            shortcut("Mod+Shift+X", false),
            Some(Shortcut::new(
                Some(Modifiers::CONTROL | Modifiers::SHIFT),
                Code::KeyX
            ))
        );
        assert_eq!(
            shortcut("Ctrl+Alt+5", true),
            Some(Shortcut::new(
                Some(Modifiers::CONTROL | Modifiers::ALT),
                Code::Digit5
            ))
        );
        assert_eq!(
            shortcut("Mod+ArrowRight", false),
            Some(Shortcut::new(Some(Modifiers::CONTROL), Code::ArrowRight))
        );
    }

    #[test]
    fn keys_other_apps_type_with_are_not_taken() {
        // A function key on its own is fine.
        assert_eq!(shortcut("F8", false), Some(Shortcut::new(None, Code::F8)));
        // A letter on its own, or with Shift only.
        assert_eq!(shortcut("S", false), None);
        assert_eq!(shortcut("Shift+R", false), None);
        // Symbols, whose key depends on the keyboard layout.
        assert_eq!(shortcut("Mod+?", false), None);
        assert_eq!(shortcut("Mod++", false), None);
        assert_eq!(shortcut("Mod+/", false), None);
        // What the OS cannot name.
        assert_eq!(shortcut("Mod+Shift+ContextMenu", false), None);
        assert_eq!(shortcut("Hyper+X", false), None);
    }
}
