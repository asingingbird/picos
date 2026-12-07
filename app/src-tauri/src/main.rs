// Release builds on Windows must not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bench;
mod commands;
mod protocol;
mod registry;
mod window;

use std::time::Instant;

fn main() {
    let started = Instant::now();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(registry::Registry::default())
        .manage(protocol::RenditionCache::default())
        .manage(bench::Bench::from_env(started))
        .register_asynchronous_uri_scheme_protocol(protocol::SCHEME, protocol::handle)
        .invoke_handler(tauri::generate_handler![
            commands::open_image,
            commands::list_folder,
            commands::supported_extensions,
            bench::bench_config,
            bench::bench_report,
        ])
        .setup(|app| {
            window::create_main(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("picos failed to start");
}
