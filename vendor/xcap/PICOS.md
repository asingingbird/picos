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
  message loop.

Everything else is as published. To update xcap, copy the new release's
`src`, `Cargo.toml`, `LICENSE`, `README.md`, and `build.rs` here and make
these changes again, or drop this copy once xcap makes recording optional.
