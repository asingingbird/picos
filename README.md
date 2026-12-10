# picos

A light, elegant image viewer for macOS, Windows, and Linux, with a small set
of focused tools around it: crop, resize, annotate, screenshot, QR, stitch,
and a few extras such as AI upscaling and OCR.

> **Status:** preparing the 1.0 release (phase P6 of the
> [roadmap](docs/ROADMAP.md)). No release is published yet.

## Documents

- [Design](docs/DESIGN.md) — goals, architecture, UI design system, decisions.
- [Roadmap](docs/ROADMAP.md) — phases and exit criteria.
- [P0 measurements](docs/perf/p0.md) — startup, decode, and rendering numbers.

## Installing

Installers for each system are attached to the
[releases](https://github.com/asingingbird/picos/releases). picos is not
code-signed, so each system asks once before it first opens it:

- **macOS 11 or later:** open the `.dmg` for your Mac (`aarch64` for Apple
  silicon, `x64` for Intel) and drag picos to Applications. Open it; when
  macOS says it could not verify picos, click Done. Then open System
  Settings → Privacy & Security, click Open Anyway (offered for about an
  hour), and confirm with your password
  ([Apple's steps](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)).
- **Windows 10 or 11:** run the `.exe` installer (or the `.msi`). If
  SmartScreen says "Windows protected your PC", click More info, then Run
  anyway. Windows 11's Smart App Control, when it is on, blocks unsigned
  apps without that choice
  ([Microsoft's explanation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)).
- **Linux:** install the `.deb` (`sudo apt install ./picos_*.deb`) or the
  `.rpm` (`sudo dnf install ./picos-*.rpm`), or make the `.AppImage`
  executable (`chmod +x`) and run it.

## Building from source

Requirements:

- [Rust](https://rustup.rs/) — the version is pinned in `rust-toolchain.toml`
  and installed automatically by rustup.
- [Bun](https://bun.sh/) 1.4 or newer.
- The platform prerequisites for Tauri 2:
  <https://v2.tauri.app/start/prerequisites/>. On Linux this includes
  `libwebkit2gtk-4.1-dev`.
- [NASM](https://www.nasm.us/) on `PATH` for x86_64 builds (AVIF decoding
  assembles with it); Apple Silicon builds do not need it.

With GNU Make:

```sh
make run                  # run the app; code changes reload it
make run FILE=photo.jpg   # ...with an image open
make build                # release build and installers for the current OS
make help                 # every target
```

Or with Bun directly:

```sh
bun install
bun run dev      # run the app with hot reload
bun run check    # formatting, lints, and type checks
bun run test     # Rust and frontend tests
bun run build    # release build and installers for the current OS
```

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers setting up on each OS, the checks
and tests, and the conventions. Everyone taking part follows the
[code of conduct](CODE_OF_CONDUCT.md). Please report security problems
privately, as [SECURITY.md](SECURITY.md) describes.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or
  <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
