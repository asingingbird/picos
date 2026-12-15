# xcap, modified for picos

This is xcap 0.9.11 by nashaofu and contributors
(<https://github.com/nashaofu/xcap>, Apache-2.0, see `LICENSE`), copied from
the crate published on crates.io and modified for picos. The workspace's
`[patch.crates-io]` puts it in place of the crates.io copy.

## Why

xcap links PipeWire on Linux only for its Wayland video recorder, which
picos does not use. Its `pipewire` 0.10 dependency needs PipeWire 1.0
headers, and picos builds its Linux binaries on Ubuntu 22.04 (PipeWire
0.3.48) so they run on that glibc and newer (DESIGN.md §9). Without the
recorder, picos neither builds against nor loads libpipewire.

## Changes

- `Cargo.toml`: no `pipewire` dependency and no `pipewire` feature of
  `ashpd`; no examples or dev-dependencies, which are not copied.
- `src/linux/wayland_video_recorder.rs`: removed.
- `src/linux/mod.rs`: no longer declares it.
- `src/linux/impl_video_recorder.rs`: recording on Wayland returns
  `XCapError::NotSupported`; X11 recording is unchanged.
- `src/error.rs`: no `PipewireError` variant.
- `src/macos/capture.rs` and `src/macos/impl_window.rs`: `#[allow(deprecated)]`
  on `CGWindowListCreateImage` and `NSWorkspace::activeApplication`, which
  macOS 14 deprecates. picos supports macOS 11, where ScreenCaptureKit's
  screenshot API (macOS 14) does not exist, so the calls are kept and the
  build has no warnings.
- `src/window.rs` and `src/macos/impl_window.rs`: `Window::layer` on macOS,
  the window's `kCGWindowLayer`. macOS lists the menu bar, the Dock, and
  other system windows with the apps' windows, and the Dock's covers the
  whole screen; picos offers only apps' windows (layer 0) in the capture
  overlay, as Chromium's window picker does.
- `src/windows/impl_window.rs`: `Window::all` lists the current process's
  windows too, as it does on macOS and X11. picos is on screen when it
  captures and offers its own main window and pins in the capture overlay
  (picos-capture leaves its other windows out). xcap skipped them because
  reading their titles sends a message to the thread that owns them;
  picos lists windows on a worker thread while its main thread runs the
  message loop. Also fixes `get_app_name` UB: marks `LangCodePage`
  `#[repr(C)]`, divides the byte length returned by `VerQueryValueW` by
  `size_of::<LangCodePage>()`, and validates/reads version strings with
  `read_unaligned`.
- `src/macos/impl_monitor.rs`: `get_display_friendly_name` checks
  `MainThreadMarker::new()` instead of `new_unchecked()` so worker-thread
  calls fall back cleanly to `self.name()` via `.or_else(|_| self.name())`;
  `scale_factor` guards against `width == 0`, and `capture_region` uses
  checked bounds addition.
- `src/macos/impl_window.rs`: type-checks CoreFoundation dictionary values via
  `CFType::downcast_ref` before dereferencing, replaces `.unwrap()` in
  `get_window_cf_dictionary` with an error return, and caches per-window
  metadata snapshots during `ImplWindow::all()` so listing windows does not
  re-invoke `CGWindowListCopyWindowInfo` O(N²) times.
- `src/macos/capture.rs`: checks `CGWindowListCreateImage`, empty dimensions,
  row stride (`bytes_per_row >= width * 4`), and fallible buffer reservation.
- `src/windows/utils.rs`: `get_build_number` zero-initializes its `Vec<u16>`
  buffer and truncates by `buf_len / 2` instead of exposing uninitialized
  memory via `set_len(buf_len)`; `get_os_major_version` caches the result
  in a `OnceLock<u8>`.
- `src/windows/gdi.rs`: checks GDI handle creations (`GetWindowDC`,
  `CreateCompatibleDC`, `CreateCompatibleBitmap`, `SelectObject`), restores
  the prior `HGDIOBJ` via a `scopeguard` before `GetDIBits` and
  `DeleteObject`, and uses checked arithmetic + fallible allocation for
  the DIB buffer.
- `src/linux/capture.rs` and `src/linux/wayland_capture.rs`: `capture_region`
  adds the monitor origin `(x, y)` on Wayland multi-monitor setups;
  `org_gnome_shell_screenshot` writes to a `0o700` per-process directory
  under `XDG_RUNTIME_DIR` (or `temp_dir()`) instead of world-readable
  `/tmp/screenshot`.

Everything else is as published. To update xcap, copy the new release's
`src`, `Cargo.toml`, `LICENSE`, `README.md`, and `build.rs` here and make
these changes again, or drop this copy once xcap makes recording optional.
