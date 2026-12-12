//! macOS: picos without a Dock icon or menu bar while the screenshot delay
//! counts down and the capture overlays are open, and with them again after
//! (DESIGN.md §6.5). macOS draws no regular app's window over another app's
//! full-screen Space, but an accessory app's it does.

use tauri::{ActivationPolicy, AppHandle, Runtime};

/// Makes picos an accessory app: its Dock icon and menu bar leave the screen.
pub fn hide<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    app.set_activation_policy(ActivationPolicy::Accessory)
}

/// Makes picos a regular app again.
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.set_activation_policy(ActivationPolicy::Regular);
}
