// Release builds on Windows must not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bench;
mod commands;
mod open;
mod protocol;
mod registry;
mod tiles;
mod window;

use std::time::Instant;

use tauri::Manager;

fn main() {
    let started = Instant::now();
    let app = tauri::Builder::default()
        // Must come first so a second launch hands over before doing any work.
        .plugin(tauri_plugin_single_instance::init(open::second_instance))
        .plugin(tauri_plugin_dialog::init())
        .manage(registry::Registry::default())
        .manage(protocol::RenditionCache::default())
        .manage(tiles::TileCache::default())
        .manage(bench::Bench::from_env(started))
        .manage(open::PendingOpen::default())
        .register_asynchronous_uri_scheme_protocol(protocol::SCHEME, protocol::handle)
        .invoke_handler(tauri::generate_handler![
            commands::open_image,
            commands::list_folder,
            commands::supported_extensions,
            open::take_pending_open,
            open::resolve_open,
            tiles::release_tiles,
            bench::bench_config,
            bench::bench_report,
        ])
        .setup(|app| {
            let cwd = std::env::current_dir()?;
            if let Some(path) = open::path_from_args(std::env::args().skip(1), &cwd) {
                app.state::<open::PendingOpen>().request(app.handle(), path);
            }
            window::create_main(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("picos failed to start");

    app.run(|_app, _event| {
        // macOS delivers "Open With" and double-clicked files as events, not
        // as command-line arguments.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = _event {
            let path = urls.into_iter().find_map(|url| url.to_file_path().ok());
            if let Some(path) = path {
                _app.state::<open::PendingOpen>().request(_app, path);
            }
        }
    });
}
