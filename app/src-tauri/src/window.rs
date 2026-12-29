//! Window creation. picos draws its own title bar, with the system's window
//! buttons on macOS and Windows (DESIGN.md §7.2).

use std::path::Path;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

/// The UI shows the window after its first paint, which avoids a blank
/// flash, or before it where the webview paints nothing for a hidden window
/// (WKWebView). If the UI fails to load, the window is shown anyway after
/// this delay so the app never stays invisible.
const SHOW_FALLBACK: Duration = Duration::from_secs(3);

/// Tells the UI which OS it runs on, whether OCR and AI upscale are offered
/// here (DESIGN.md §6.8), and on macOS whether the user asks for reduced
/// motion (`motion.rs`), before any of it loads, so it can pick its window
/// chrome, keys, actions, and motion synchronously at startup.
pub fn platform_script() -> String {
    // Windows and Linux: the UI follows `prefers-reduced-motion`.
    #[cfg(target_os = "macos")]
    let reduce_motion = format!(", reduceMotion: {}", crate::motion::reduced());
    #[cfg(not(target_os = "macos"))]
    let reduce_motion = "";
    format!(
        "window.__PICOS__ = {{ platform: {:?}, ai: {}, upscale: {}, photosPicker: {}{reduce_motion} }};",
        std::env::consts::OS,
        crate::ai::offered(),
        crate::upscale::offered(),
        crate::photos::offered()
    )
}

/// Creates the hidden main window. `webview_data` replaces the webview's
/// default data directory (`Profile::webview`).
pub fn create_main<R: Runtime>(
    app: &AppHandle<R>,
    webview_data: Option<&Path>,
) -> tauri::Result<()> {
    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("picos")
        .inner_size(1120.0, 760.0)
        // Keeps enough canvas beside a docked inspector and room for modal
        // sheets while still fitting half-screen snap on scaled 1080p screens.
        .min_inner_size(640.0, 480.0)
        .visible(false)
        .initialization_script(platform_script());
    if let Some(dir) = webview_data {
        builder = builder.data_directory(dir.to_owned());
    }

    // macOS keeps its native traffic lights inside our 44 px title bar. tao
    // makes the title bar container y taller than a button, and the buttons
    // sit 10 pt above its bottom, so y = 24 centers them on the bar.
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 24.0));

    // Windows keeps its native title bar: Snap Layouts only appear on a
    // maximize button the system knows about. Linux gets caption buttons
    // drawn by the UI.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let builder = builder.decorations(false);

    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    let main = builder.build()?;
    #[cfg(target_os = "linux")]
    reload_when_web_process_dies(&main)?;

    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        if let Some(window) = app.get_webview_window(MAIN)
            && !window.is_visible().unwrap_or(true)
        {
            let _ = window.show();
        }
    });
    Ok(())
}

/// Shows the main window in front, out of the Dock or taskbar if it was
/// minimized.
pub fn bring_forward<R: Runtime>(main: &tauri::WebviewWindow<R>) {
    let _ = main.unminimize();
    let _ = main.show();
    let _ = main.set_focus();
}

/// Linux: when WebKit's web process dies, the window stays frozen on its
/// last frame for good (seen once in five browse runs with NVIDIA's driver,
/// DESIGN.md §8.1). Reloading starts the page again in a new one; not twice
/// within 10 s, so a page that kills it every time does not reload forever.
#[cfg(target_os = "linux")]
fn reload_when_web_process_dies<R: Runtime>(window: &tauri::WebviewWindow<R>) -> tauri::Result<()> {
    window.with_webview(|webview| {
        use std::cell::Cell;
        use std::time::Instant;
        use webkit2gtk::WebViewExt;

        let last = Cell::new(None::<Instant>);
        webview
            .inner()
            .connect_web_process_terminated(move |webview, _reason| {
                if last
                    .get()
                    .is_none_or(|at| at.elapsed() >= Duration::from_secs(10))
                {
                    last.set(Some(Instant::now()));
                    webview.reload();
                }
            });
    })
}

/// Has the screen reader say `text` (DESIGN.md §7.6). WebKitGTK sends no
/// accessibility event when a live region's text changes, so Orca never
/// spoke picos's; on Linux picos raises ATK's `announcement` on the window
/// instead, which AT-SPI passes on (ATK 2.46 and later; older ones lack it
/// and stay silent). Elsewhere the page's live regions speak, and this does
/// nothing.
#[tauri::command]
pub fn announce<R: Runtime>(window: tauri::WebviewWindow<R>, text: String) {
    #[cfg(target_os = "linux")]
    {
        use gtk::glib::subclass::signal::SignalId;
        use gtk::prelude::*;

        if let Ok(gtk_window) = window.gtk_window()
            && let Some(accessible) = gtk_window.accessible()
            && SignalId::lookup("announcement", accessible.type_()).is_some()
        {
            accessible.emit_by_name::<()>("announcement", &[&text]);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (window, text);
}
