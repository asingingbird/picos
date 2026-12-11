# global-hotkey, modified for picos

This is global-hotkey 0.8.0 by the Tauri Programme within The Commons
Conservancy (<https://github.com/tauri-apps/global-hotkey>, Apache-2.0 OR
MIT, see `LICENSE-APACHE` and `LICENSE-MIT`), copied from the crate
published on crates.io and modified for picos. The workspace's
`[patch.crates-io]` puts it in place of the crates.io copy that
`tauri-plugin-global-shortcut` uses.

## Why

picos registers Take Screenshot's chord system-wide and says so in
Settings when another app already has it (DESIGN.md §6.5). On macOS,
`RegisterEventHotKey` with no options, as global-hotkey calls it, never
fails: macOS 27.2 accepted a chord another process held, whether that
process had asked for it exclusively or not. When it had, that process
got every press, inside picos too, and picos showed the chord as working.
macOS refuses a hot key only to an exclusive request
(`kEventHotKeyExclusive`), and only while another process holds the key
exclusively (`eventHotKeyExistsErr`). A process holding it without the
option cannot be told apart; both then get each press.

## Changes

- `src/platform_impl/macos/mod.rs`: `register` first asks for the key
  exclusively. When macOS answers `eventHotKeyExistsErr`, it returns
  `Error::AlreadyRegistered`; otherwise it lets go of that registration
  and registers the key without options, as published, so an app that
  shares the key keeps getting it.
- `src/platform_impl/macos/ffi.rs`: the constants `kEventHotKeyExclusive`
  and `eventHotKeyExistsErr`.
- `Cargo.toml`: no examples or dev-dependencies, which are not copied.

Everything else is as published. To update global-hotkey, copy the new
release's `src`, `Cargo.toml`, `LICENSE-APACHE`, `LICENSE-MIT`, and
`README.md` here and make these changes again, or drop this copy once
global-hotkey can report a key another process holds.
