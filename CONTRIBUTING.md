# Contributing to picos

Thanks for helping. Bug reports, feature ideas, translations, and pull
requests are all welcome. Everyone taking part follows the
[code of conduct](CODE_OF_CONDUCT.md). Report security problems privately,
as [SECURITY.md](SECURITY.md) describes, never in a public issue.

picos is designed before it is built: [docs/DESIGN.md](docs/DESIGN.md) is the
specification, and [docs/ROADMAP.md](docs/ROADMAP.md) the plan. For anything
larger than a fix, open an issue first so the approach can be agreed before
you write the code, and read the DESIGN.md section it touches.

## Setting up

Every OS needs:

- [Rust](https://rustup.rs/) through rustup. `rust-toolchain.toml` pins the
  version, and rustup installs it on the first build.
- [Bun](https://bun.sh/) 1.4 or newer, which installs the JavaScript packages
  and runs the scripts.
- [Node.js](https://nodejs.org/) 24 (24.22.1 or later), for the end-to-end
  tests only: WebdriverIO runs on Node.
- Tauri's prerequisites for your OS:
  <https://v2.tauri.app/start/prerequisites/>.

Then, per OS:

| OS | Also install |
|---|---|
| Windows | The Microsoft C++ Build Tools with "Desktop development with C++" (Tauri's prerequisites; WebView2 comes with Windows 10 and 11). [NASM](https://www.nasm.us/) 2.x or 3.x on `PATH`: the official win64 zip works, and `make` also finds it in `%LOCALAPPDATA%\picos-dev\nasm`. |
| macOS | The Xcode Command Line Tools (`xcode-select --install`). NASM only to build for Intel Macs (`brew install nasm`); Apple Silicon builds do not need it. |
| Linux (Ubuntu 22.04 or newer) | `sudo apt-get install build-essential curl libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf xdg-utils nasm libgbm-dev libdrm-dev libwayland-dev`: the packages [ci.yml](.github/workflows/ci.yml) installs, plus a compiler and curl. Add `xvfb` to run the end-to-end tests. |

NASM assembles the x86_64 code of the AVIF decoder (DESIGN.md §10.1).

## Building and running

```sh
bun install --frozen-lockfile
bun run dev        # run picos; code changes reload it
bun run build      # release build and installers, in target/release/bundle/
```

With GNU Make, `make run`, `make build`, and `make help` do the same
([README.md](README.md#building-from-source)).

## Checks and tests

| Command | Runs |
|---|---|
| `bun run check` | `cargo fmt --check`, Clippy with warnings as errors, `svelte-check`, and `tsc` |
| `bun run check:notices` | Verifies [third-party-notices.json](app/src/features/about/third-party-notices.json) matches `Cargo.lock` and `bun.lock` |
| `bun run test` | `cargo test` for the whole workspace, and `vitest` |
| `bun run test:e2e` | Builds a test build of the app into `target/e2e` and drives it through WebdriverIO ([e2e/run.ts](e2e/run.ts)); picos windows open and close while it runs |
| `cargo deny check` | Security advisories, licenses, banned crates, and crate sources ([deny.toml](deny.toml)) |

While you work, narrower runs are faster: `cargo test -p picos-core <filter>`,
`bunx vitest run app/src/lib/shortcuts.test.ts`. Install cargo-deny with
`cargo install --locked cargo-deny@0.22.2`, the version the
`EmbarkStudios/cargo-deny-action` release in ci.yml runs; run it inside the
repository, so rustup uses the pinned Rust (cargo-deny 0.22 needs 1.95 or
newer).

CI runs the checks, the tests, and a debug build on Windows, macOS, and Linux
for every pull request ([ci.yml](.github/workflows/ci.yml)), the end-to-end
tests on all three ([e2e.yml](.github/workflows/e2e.yml)), and cargo-deny.

### Tests

Add tests for the behavior a user would notice breaking: sizes, names, edge
cases, errors. Rust unit tests live in a `#[cfg(test)]` module beside the
code; frontend tests are `*.test.ts` files beside their module; end-to-end
specs are in `e2e/specs`.

## Code conventions

Match the code around you. In particular:

- **Rust.** `rustfmt`'s default style, and no Clippy warnings. The workspace
  forbids `unsafe` except in `picos-oscodec`, where every `unsafe` block
  needs a `SAFETY:` comment that says why it is sound. Public items have
  doc comments; comments say why, not what. Errors use the crate's error
  types, never `unwrap` on anything user input can reach.
- **Boundaries.** `picos-core` knows nothing about Tauri or the UI. Image
  bytes travel through the `picos://` protocol, never through `invoke`
  (DESIGN.md §5.4).
- **UI.** Svelte 5 and TypeScript. Colors, sizes, and spacing come from the
  design tokens in `app/src/lib/design/tokens.css`, and controls from the
  components in `app/src/lib/design`. Everything works from the keyboard,
  and every action is in `app/src/lib/shortcuts.ts`, so it shows in the
  command palette.
- **Two languages.** Every string the UI shows is in both
  `app/src/lib/i18n/en.ts` and `app/src/lib/i18n/zh-CN.ts`; the type check
  fails when Chinese lacks a key. Follow the terms the Chinese catalog
  already uses. If you cannot write Chinese, say so in the pull request.
- **Dependencies.** A new Rust crate goes under `[workspace.dependencies]`
  in the root `Cargo.toml`, needs a license `deny.toml` allows (MIT,
  Apache-2.0, BSD, ISC, Zlib, and similar; never GPL or LGPL), and gets a
  row in DESIGN.md §11. Check that its latest version is the one you add.
  A frontend package changes with `bun add`, `bun remove`, or `bun update`
  against registry.npmjs.org: if your `~/.npmrc` or `bunfig.toml` sets a
  mirror, add `--registry=https://registry.npmjs.org/` to the command.
  Otherwise Bun writes the mirror's download URLs into `bun.lock`, for the
  packages already there too, and CI's `lockfile` job fails.
  `bun install --frozen-lockfile` can stay on your mirror.

## Documentation

- **DESIGN.md** describes picos as it is. A pull request that changes
  behavior updates the section that describes it, in plain present tense;
  mark anything you could not check **[to verify]**.
- **Checks only a Mac or Linux can run** go in
  [docs/macos-checks.md](docs/macos-checks.md) and
  [docs/linux-checks.md](docs/linux-checks.md), one `| Check | Expected |
  Record in |` row each; whoever runs a check records its result where the
  row says and deletes the row.
- **Measurements** that touch a performance budget (DESIGN.md §8.1) go in
  [docs/perf/](docs/perf/).
- **ROADMAP.md** items are ticked by the maintainer.

## Commit messages

```text
[viewer] Prefetch ±2 and skip stale decodes

Flipping through a folder waited on each decode, and a fast flip queued
decodes for images already passed. The viewer now prefetches the next
two and previous two images and drops a decode whose image is gone.

- feat: prefetch two images on each side of the current one
- perf: skip decodes for images no longer near the current one
- test: cover prefetch order at the start and end of a folder
```

- The subject: the area in brackets (`[viewer]`, `[edit]`, `[ci]`, `[docs]`,
  …), then a capitalized, imperative summary without a final period, 50
  characters at most in all.
- A blank line, then a body wrapped at 72 columns that explains the
  background: what was wrong or missing, and why this change.
- Then one entry per change, `- <type>: <what it does>`, starting with a
  lowercase verb, with no final period, and wrapped with a two-space indent.
  The types: `feat`, `fix`, `refactor`, `chore`, `perf`, `ci`, `build`,
  `docs`, `style`, `revert`, `test`.
- A small, self-evident change, such as a typo fix, needs only the subject.
- No trailers that name tools or agents.

## Pull requests

Keep a pull request to one topic, fill in the template, and make sure CI
passes. Unless you explicitly state otherwise, any contribution you
intentionally submit for inclusion in picos, as defined in the Apache-2.0
license, is dual licensed under LicenseRef-MITNC-1.0 OR Apache-2.0, as the
[README](README.md#license) says, without any additional terms or
conditions.
