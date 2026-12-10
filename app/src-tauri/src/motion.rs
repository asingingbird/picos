//! The macOS "Reduce motion" setting (System Settings > Accessibility >
//! Display; DESIGN.md §7.6). In WKWebView, `prefers-reduced-motion` keeps
//! the value the setting had when the webview started (macOS 27), so a
//! change would take effect only after a restart. picos reads the setting:
//! each window's startup script carries it (`window::platform_script`), and
//! whenever a picos window gains focus, as one does when the user comes back
//! from System Settings, it is read again and a change goes to every webview
//! as [`REDUCE_MOTION_CHANGED`]. Windows and Linux need none of this: their
//! webviews follow the media query live.
//!
//! AppKit refreshes the value the moment the setting changes, even while
//! picos is in the background. Following its change notification instead of
//! focus would need an observer block, which is `unsafe` to register.

use std::sync::atomic::{AtomicBool, Ordering};

use objc2_app_kit::NSWorkspace;
use tauri::{Emitter, Manager, Runtime, Window, WindowEvent};

/// Event to every webview with the new value of [`reduced`].
pub const REDUCE_MOTION_CHANGED: &str = "reduce-motion-changed";

/// Whether the user asks for reduced motion.
pub fn reduced() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The value the webviews last received, so only a change is sent.
pub struct ReduceMotion(AtomicBool);

impl Default for ReduceMotion {
    fn default() -> Self {
        Self(AtomicBool::new(reduced()))
    }
}

/// Reads the setting again when a picos window gains focus and tells every
/// webview if it changed.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if !matches!(event, WindowEvent::Focused(true)) {
        return;
    }
    let reduced = reduced();
    let sent = window.state::<ReduceMotion>();
    if sent.0.swap(reduced, Ordering::Relaxed) != reduced {
        // Nothing to report if a webview is gone: it no longer animates.
        let _ = window.app_handle().emit(REDUCE_MOTION_CHANGED, reduced);
    }
}
