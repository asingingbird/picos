//! macOS tray helper process: hosts the menu bar `NSStatusItem` and `NSMenu`
//! in a tiny windowless `.accessory` AppKit process (`picos --tray-helper`).
//!
//! On macOS 27.2+, AppKit no longer renders `NSMenu` popups owned by a regular
//! (Dock) application over another app's native full-screen Space: clicks reach
//! the status item, but the menu stays hidden. A windowless `.accessory` helper
//! process owns a real native status item whose menus and hover submenus render
//! normally in every Space, including full-screen Chrome.
//!
//! The main process sends newline-delimited JSON [`Labels`] snapshots over
//! `stdin`, and the helper writes clicked menu item IDs over `stdout`. When the
//! main process exits (or crashes), `stdin` hits EOF and the helper exits at
//! once.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tauri::{AppHandle, Manager, Runtime};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::tray::{self, Labels};

/// Command-line flag that puts this binary into windowless tray-helper mode.
pub const FLAG: &str = "--tray-helper";

const ICON_PNG: &[u8] = include_bytes!("../icons/tray-template.png");

enum HelperMsg {
    Update(Box<Labels>),
    Quit,
}

/// Runs the windowless `.accessory` tray helper until `stdin` closes.
pub fn run() {
    let mut event_loop = EventLoopBuilder::<HelperMsg>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let proxy = event_loop.create_proxy();

    MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{}", event.id.0);
        let _ = out.flush();
    })));

    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                break;
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(labels) = serde_json::from_str::<Labels>(trimmed)
                && proxy
                    .send_event(HelperMsg::Update(Box::new(labels)))
                    .is_err()
            {
                break;
            }
        }
        let _ = proxy.send_event(HelperMsg::Quit);
    });

    let mut tray_icon: Option<TrayIcon> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::UserEvent(msg) = event {
            match msg {
                HelperMsg::Update(labels) => {
                    if let Ok(menu) = build_menu(&labels) {
                        if let Some(existing) = &tray_icon {
                            existing.set_menu(Some(Box::new(menu)));
                        } else if let Ok(icon) = decode_icon()
                            && let Ok(built) = TrayIconBuilder::new()
                                .with_tooltip("picos")
                                .with_menu(Box::new(menu))
                                .with_menu_on_left_click(true)
                                .with_icon_templated(icon)
                                .build()
                        {
                            tray_icon = Some(built);
                        }
                    }
                }
                HelperMsg::Quit => {
                    tray_icon.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
        }
    });
}

fn decode_icon() -> Result<Icon, Box<dyn std::error::Error>> {
    let rgba = image::load_from_memory(ICON_PNG)?.into_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(Icon::from_rgba(rgba.into_raw(), w, h)?)
}

fn build_menu(labels: &Labels) -> muda::Result<Menu> {
    let item = |id: &str, label: &str| MenuItem::with_id(id, label, true, None);
    let screenshot_sub = Submenu::with_items(
        &labels.screenshot,
        true,
        &[
            &item(tray::SCREENSHOT_WINDOW, &labels.screenshot_window),
            &item(tray::SCREENSHOT_AREA, &labels.screenshot_area),
            &item(tray::SCREENSHOT_FULLSCREEN, &labels.screenshot_fullscreen),
        ],
    )?;
    let scan_image = MenuItem::with_id(
        tray::SCAN_QR_IMAGE,
        &labels.scan_qr_image,
        labels.has_image,
        None,
    );
    let scan_qr_sub = Submenu::with_items(
        &labels.scan_qr,
        true,
        &[
            &scan_image,
            &item(tray::SCAN_QR_SCREEN, &labels.scan_qr_screen),
            &item(tray::SCAN_QR_CLIPBOARD, &labels.scan_qr_clipboard),
        ],
    )?;
    let menu = Menu::new();
    menu.append_items(&[
        &screenshot_sub,
        &scan_qr_sub,
        &item(tray::PICK_COLOR, &labels.pick_screen_color),
        &PredefinedMenuItem::separator(),
        &item(tray::SHOW, &labels.show),
        &item(tray::OPEN, &labels.open),
        &item(tray::SETTINGS, &labels.settings),
        &PredefinedMenuItem::separator(),
        &item(tray::QUIT, &labels.quit),
    ])?;
    Ok(menu)
}

/// Managed by the main macOS picos process to own the live helper child.
#[derive(Default)]
pub struct TrayHelper {
    child: Mutex<Option<Running>>,
}

struct Running {
    child: Child,
    stdin: ChildStdin,
}

impl TrayHelper {
    /// Updates the helper's menu, spawning it first if needed; removes the
    /// tray icon and stops the helper for `None`.
    pub fn set<R: Runtime>(&self, app: &AppHandle<R>, labels: Option<&Labels>) -> io::Result<()> {
        let mut guard = self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(labels) = labels else {
            stop_running(&mut guard);
            return Ok(());
        };
        let payload = serde_json::to_string(labels).map_err(io::Error::other)?;
        if let Some(running) = guard.as_mut() {
            if writeln!(running.stdin, "{payload}").is_ok() && running.stdin.flush().is_ok() {
                return Ok(());
            }
            stop_running(&mut guard);
        }
        let mut running = spawn(app)?;
        writeln!(running.stdin, "{payload}")?;
        running.stdin.flush()?;
        *guard = Some(running);
        Ok(())
    }

    /// Stops the helper cleanly when picos exits.
    pub fn stop(&self) {
        let mut guard = self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        stop_running(&mut guard);
    }
}

fn spawn<R: Runtime>(app: &AppHandle<R>) -> io::Result<Running> {
    let exe = std::env::current_exe()?;
    let mut child = Command::new(exe)
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing helper stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing helper stdout"))?;
    let handle = app.clone();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else {
                break;
            };
            let id = line.trim();
            if !id.is_empty() {
                tray::handle_id(&handle, id);
            }
        }
    });
    Ok(Running { child, stdin })
}

fn stop_running(slot: &mut Option<Running>) {
    if let Some(mut running) = slot.take() {
        // Closing stdin makes the helper exit cleanly on EOF; bound the wait
        // so a hung child can never freeze the main thread on exit.
        drop(running.stdin);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        loop {
            match running.child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) if std::time::Instant::now() >= deadline => {
                    let _ = running.child.kill();
                    let _ = running.child.wait();
                    return;
                }
                Ok(None) => thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    }
}

impl Drop for TrayHelper {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Convenience helper for `RunEvent::Exit`.
pub fn stop_for<R: Runtime>(app: &AppHandle<R>) {
    app.state::<TrayHelper>().stop();
}

#[cfg(test)]
mod tests {
    use super::{Running, stop_running};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    const CHILD: &str = "PICOS_TRAY_HELPER_STOP_TEST_CHILD";

    #[test]
    fn child_process_for_stop_test() {
        if std::env::var_os(CHILD).is_some() {
            println!("ready");
            std::io::stdout().flush().unwrap();
            thread::sleep(Duration::from_secs(30));
        }
    }

    #[test]
    fn stop_running_kills_a_helper_that_does_not_exit_on_stdin_close() {
        let exe = std::env::current_exe().unwrap();
        let mut child = Command::new(exe)
            .arg("--exact")
            .arg("tray_helper::tests::child_process_for_stop_test")
            .arg("--nocapture")
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut output = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "child exited before ready"
            );
            if line.trim() == "ready" {
                break;
            }
        }
        drop(output);
        let stdin = child.stdin.take().unwrap();
        let running = Running { child, stdin };
        let mut slot = Some(running);

        let start = Instant::now();
        stop_running(&mut slot);

        assert!(slot.is_none());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
