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
    #[cfg(dev)]
    draw_icon(app);
}

/// Development builds run the bare executable, whose Dock icon is macOS's
/// generic one ("exec"). Tauri sets picos's icon once at launch, and macOS
/// forgets it whenever an accessory app becomes a regular one, so after
/// every capture the Dock showed "exec"; picos's icon is drawn as the Dock
/// tile's content instead, which macOS keeps. A bundled picos takes its
/// icon from the bundle and keeps it. Queued on the main thread after the
/// policy change, which AppKit wants there too.
#[cfg(dev)]
fn draw_icon<R: Runtime>(app: &AppHandle<R>) {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage, NSImageView};
    use objc2_foundation::NSData;

    let _ = app.run_on_main_thread(|| {
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(include_bytes!("../icons/icon.icns"));
        let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
            return;
        };
        let tile = NSApplication::sharedApplication(main_thread).dockTile();
        tile.setContentView(Some(&NSImageView::imageViewWithImage(&icon, main_thread)));
        tile.display();
    });
}
