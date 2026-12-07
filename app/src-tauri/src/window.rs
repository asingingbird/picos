//! Window creation. picos draws its own title bar (DESIGN.md §7.2).

use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

/// The UI shows the window after its first paint, which avoids a blank
/// flash, or before it where the webview paints nothing for a hidden window
/// (WKWebView). If the UI fails to load, the window is shown anyway after
/// this delay so the app never stays invisible.
const SHOW_FALLBACK: Duration = Duration::from_secs(3);

pub fn create_main<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("picos")
        .inner_size(1120.0, 760.0)
        .min_inner_size(520.0, 360.0)
        .visible(false)
        // Lets the UI pick its window chrome synchronously at startup.
        .initialization_script(format!(
            "window.__PICOS__ = {{ platform: {:?} }};",
            std::env::consts::OS
        ));

    // macOS keeps its native traffic lights inside our 44 px title bar. tao
    // makes the title bar container y taller than a button, and the buttons
    // sit 10 pt above its bottom, so y = 24 centers them on the bar.
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 24.0));

    // Windows and Linux get caption buttons drawn by the UI.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);

    builder.build()?;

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
