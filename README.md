# picos

A light, elegant image viewer for macOS, Windows, and Linux, with a small set
of focused tools around it: crop, resize, annotate, screenshot, QR, stitch,
and a few extras such as AI upscaling and OCR.

> **Status:** early development (phase P0 of the [roadmap](docs/ROADMAP.md)).
> There is no release yet.

## Documents

- [Design](docs/DESIGN.md) — goals, architecture, UI design system, decisions.
- [Roadmap](docs/ROADMAP.md) — phases and exit criteria.
- [P0 measurements](docs/perf/p0.md) — startup, decode, and rendering numbers.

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
