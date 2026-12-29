// Release builds on Windows must not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod batch;
mod bench;
mod capture;
mod color;
mod commands;
#[cfg(target_os = "macos")]
mod dock;
mod edits;
mod export;
mod files;
mod grants;
mod launch;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "macos")]
mod motion;
mod open;
mod pdf;
mod photos;
mod pin;
mod profile;
mod protocol;
mod qr;
mod recent;
mod registry;
mod scrub;
mod settings;
mod stitch;
mod thumbnails;
mod tiles;
mod tray;
#[cfg(target_os = "macos")]
mod tray_helper;
mod update;
mod upscale;
mod watermark;
mod window;

use std::time::Instant;

use tauri::Manager;

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == tray_helper::FLAG)
    {
        tray_helper::run();
        return;
    }
    // Before anything reads the environment or spawns threads: sets
    // `ORT_DISABLE_TELEMETRY=1` (all OSes) and memory tuning vars (Unix).
    launch::ensure();
    let started = Instant::now();
    let builder = tauri::Builder::default()
        // Must come first so a second launch hands over before doing any work.
        .plugin(tauri_plugin_single_instance::init(open::second_instance))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        // Its config, the public key and `latest.json`'s address, is in
        // tauri.conf.json; picos calls it from `update.rs` only.
        .plugin(tauri_plugin_updater::Builder::new().build());
    // End-to-end test builds (`--features e2e`) embed a WebDriver server. It
    // listens only when the test runner sets `TAURI_WEBDRIVER_PORT`.
    #[cfg(feature = "e2e")]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());
    // macOS's menu bar: Tauri's default, whose About item opens the About
    // sheet (`menu.rs`). Windows and Linux have no menu bar.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::build);
    // Every menu's clicks, the menu bar's and the tray menu's (`tray.rs`).
    let builder = builder.on_menu_event(|app, event| {
        #[cfg(target_os = "macos")]
        menu::handle(app, &event);
        tray::handle(app, &event);
    });
    // macOS's "Reduce motion" setting, which WKWebView does not follow while
    // it runs: read again whenever a window gains focus (`motion.rs`).
    #[cfg(target_os = "macos")]
    let builder = builder
        .manage(motion::ReduceMotion::default())
        .on_window_event(motion::on_window_event);
    let app = builder
        .manage(registry::Registry::default())
        .manage(protocol::RenditionCache::default())
        .manage(tiles::TileCache::default())
        .manage(bench::Bench::from_env(started))
        .manage(open::PendingOpen::default())
        .manage(edits::Edits::default())
        .manage(batch::Batch::default())
        .manage(pdf::MadePdf::default())
        .manage(color::Palettes::default())
        .manage(grants::PathGrants::default())
        .manage(qr::ScannedUrls::default())
        .manage(update::Download::default())
        .register_asynchronous_uri_scheme_protocol(protocol::SCHEME, protocol::handle)
        .invoke_handler(tauri::generate_handler![
            commands::open_image,
            commands::image_metadata,
            commands::list_folder,
            commands::supported_extensions,
            open::take_pending_open,
            open::resolve_open,
            tiles::release_tiles,
            edits::edit_state,
            edits::edit_push,
            edits::edit_preview,
            edits::edit_crop,
            edits::edit_undo,
            edits::edit_redo,
            edits::edit_revert,
            export::export_image,
            export::save_image,
            export::export_motion_video,
            export::export_video,
            export::save_video,
            export::save_video_frame,
            settings::get_settings,
            settings::set_settings,
            recent::recent_files,
            recent::add_recent,
            recent::clear_recent,
            files::copy_image,
            files::copy_video_frame,
            files::copy_path,
            files::reveal_in_folder,
            files::move_to_trash,
            grants::dialog_open_files,
            grants::dialog_open_folder,
            grants::dialog_save_file,
            photos::dialog_open_photos,
            bench::bench_config,
            bench::bench_report,
            capture::start_capture,
            capture::capture_overlay,
            capture::capture_loupe,
            capture::show_overlay,
            capture::finish_capture,
            capture::cancel_capture,
            tray::set_tray,
            color::color_sample,
            color::color_palette,
            color::color_export_strip,
            stitch::stitch_plan,
            stitch::stitch_export,
            batch::batch_plan,
            batch::batch_run,
            batch::batch_cancel,
            batch::batch_reveal,
            scrub::scrub_report,
            scrub::scrub_copy,
            scrub::scrub_original,
            pdf::pdf_plan,
            pdf::pdf_export,
            pdf::pdf_reveal,
            qr::qr_scan,
            qr::qr_scan_clipboard,
            qr::qr_preview,
            qr::qr_export,
            qr::copy_text,
            qr::open_scanned_url,
            pin::pin_image,
            pin::pin_info,
            pin::show_pin,
            pin::set_pin_click_through,
            pin::release_pins,
            pin::close_pins,
            pin::pins_state,
            ai::ocr_status,
            ai::ocr_download,
            ai::ocr_cancel_download,
            ai::ocr_recognize,
            ai::ocr_cancel,
            ai::ocr_delete,
            upscale::upscale_status,
            upscale::upscale_download,
            upscale::upscale_cancel_download,
            upscale::upscale_delete,
            upscale::upscale_run,
            upscale::upscale_cancel,
            watermark::watermark_image,
            watermark::watermark_area,
            watermark::watermark_stamp,
            watermark::list_fonts,
            update::update_check,
            update::update_install,
            update::update_cancel,
            window::announce,
        ])
        .setup(|app| {
            let profile = profile::Profile::resolve(app.handle())?;
            app.manage(settings::SettingsFile::new(&profile.config));
            app.manage(recent::RecentList::new(&profile.data));
            let ai = ai::Ai::new(&profile);
            app.manage(upscale::Upscale::new(&ai));
            app.manage(ai);
            app.manage(thumbnails::Thumbnails::new(
                profile.cache.join("thumbnails"),
            ));
            let photos_staging = photos::PhotosStaging::new(profile.cache.join("photos-import"));
            let cleanup_root = photos_staging.root().to_owned();
            app.manage(photos_staging);
            tauri::async_runtime::spawn_blocking(move || {
                let _ = std::fs::remove_dir_all(cleanup_root);
            });
            app.manage(capture::Captures::new(&profile));
            app.manage(pin::Pins::new(&profile));
            #[cfg(target_os = "macos")]
            app.manage(tray_helper::TrayHelper::default());
            let cwd = std::env::current_dir().unwrap_or_default();
            if let Some(dir) = app.state::<bench::Bench>().dir() {
                app.state::<grants::PathGrants>()
                    .grant_read_folder(std::path::Path::new(dir));
            }
            if let Some(path) = open::path_from_args(std::env::args_os().skip(1), &cwd) {
                app.state::<open::PendingOpen>().request(app.handle(), path);
            }
            window::create_main(app.handle(), profile.webview.as_deref())?;
            // Pins and captures belong to the session: none outlives the
            // main window, so picos quits with it. OS drag-and-drop paths on
            // the main window are granted here before the webview opens them.
            if let Some(main) = app.get_webview_window(window::MAIN) {
                let handle = app.handle().clone();
                main.on_window_event(move |event| match event {
                    tauri::WindowEvent::Destroyed => {
                        pin::close_all(&handle);
                        capture::cancel(&handle);
                    }
                    tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                        let grants = handle.state::<grants::PathGrants>();
                        for path in paths {
                            grants.grant_open_target(path);
                        }
                    }
                    _ => {}
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("picos failed to start");

    app.run(|_app, _event| {
        // macOS delivers "Open With" and double-clicked files as events, not
        // as command-line arguments.
        #[cfg(target_os = "macos")]
        match _event {
            tauri::RunEvent::Opened { urls } => {
                let path = urls.into_iter().find_map(|url| url.to_file_path().ok());
                if let Some(path) = path {
                    _app.state::<open::PendingOpen>().request(_app, path);
                    if let Some(main) = _app.get_webview_window(window::MAIN) {
                        window::bring_forward(&main);
                    }
                }
            }
            tauri::RunEvent::Exit => tray_helper::stop_for(_app),
            _ => {}
        }
    });
}
