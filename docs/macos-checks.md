# Checks waiting for a Mac

Work done on the Windows development PC that only a Mac can confirm. When an
item is done, delete it here; delete this file when it is empty. The checks
from `110021f` were run on 2026-12-07; their results are in
[p1.md](perf/p1.md#macos-2026-12-07). Those from `d754ea1` and `f74c1c0`
were run on 2026-12-10 on Apple Silicon with macOS 27.2.1; their results
are in ROADMAP.md, DESIGN.md, [p1.md](perf/p1.md#p1-features-on-macos-2026-12-10),
and [p5.md](perf/p5.md). That run drove picos through the accessibility
tree and posted input, so what is left below is mostly what needs a
person's pointer, trackpad, or ears, or other hardware. Those from
`56024f4` were run the same way on 2026-12-11; their results are in
DESIGN.md and [p5.md](perf/p5.md), and the rows below that failed then
say what happened.

Setup for every section: `main` or later; arm builds need no NASM (only
x86_64 builds do, DESIGN.md §10.1).

```sh
git pull && bun install --frozen-lockfile
bun tauri build --bundles app
```

Use a throwaway profile for every run so nothing lands in the real one:
`open -n --env PICOS_PROFILE_DIR="$(mktemp -d)" target/release/bundle/macos/picos.app --args <file>`.
Work on copies: Save replaces the file it is given.

## Needs a person at the Mac

The pinch and the two-finger scroll were checked with events posted through
the system's event tap, which take the same AppKit and WebKit path as a
trackpad's, but not with a physical trackpad.

| Check | Expected | Record in |
|---|---|---|
| Pinch on the trackpad over an image | Zooms smoothly around the fingers, at the speed of the fingers | ROADMAP.md, P1, "Zoom modes" |
| Two-finger scroll on the trackpad over a zoomed-in image; then ⌘ + two-finger scroll | The scroll pans as in Preview (decided: DESIGN.md §6.1, item 5); with ⌘ it zooms around the pointer | ROADMAP.md, P1, "Zoom modes" |

## P4 features

Screenshots are saved in the profile's `screenshots` folder when
`PICOS_PROFILE_DIR` is set, else in `~/Pictures/Screenshots`.

| Check | Expected | Record in |
|---|---|---|
| With a second display at another scale (the Retina panel and an external 1× screen): take a screenshot and drag an area on each display | Each overlay lies exactly over its display and shows the frozen screen without picos; the saved PNG has that display's own pixels | ROADMAP.md, P4, overlay item; DESIGN.md §6.5, "Coordinates" |
| ⌘K → "Create QR Code": Wi-Fi with a password, Export PNG; point the iPhone camera at the file on screen | The iPhone offers to join that network | ROADMAP.md, P4, QR item |

## P5 features

The download goes to the profile's `data/models` folder. OCR needs macOS
14 on Apple Silicon (DESIGN.md §6.8).

| Check | Expected | Record in |
|---|---|---|
| With the OCR layer on: pinch to zoom on the trackpad | The outlines and the text stay on the lines while zooming | ROADMAP.md, P5, OCR item; DESIGN.md §6.9, "Output" |
| The Intel build (x86_64; under Rosetta on Apple Silicon): ⌘K, the ⋯ menu, ⌘, → General and Shortcuts | No "Recognize Text" or "Upscale with AI" anywhere, and no Text recognition or AI upscale rows | DESIGN.md §6.8, "Runtime" |
| Two 24 MP photos: ⌘K → "Compare"; in each mode pinch on the trackpad over the images, two-finger scroll, ⌘ + two-finger scroll | Both images zoom together around the fingers and pan together, smoothly, with the full-resolution originals swapped in past the display size (the swipe divider passed) | DESIGN.md §6.10, "Compare" |
| iPhone HEICs (Camera → Formats → High Efficiency): a Portrait-mode photo, a Live Photo's HEIC, one with a transparent background exported from Photos | Each opens upright, Display P3, 8 bits, colors as in Preview; record the size picos shows against Preview's (the `clap` crop) | DESIGN.md §6.1, format table (HEIC row) |

## P6: downloaded DMGs

The Apple Silicon DMG, its codesign output for both DMGs, and OCR in the
opened app were checked on 2026-12-10 (DESIGN.md §10.4). Left: the Intel
app, from the Safari-downloaded `x64` DMG of
[v0.1.1](https://github.com/asingingbird/picos/releases/tag/v0.1.1).

| Check | Expected | Record in |
|---|---|---|
| Copy picos to Applications from the `x64` DMG on an Intel Mac, or under Rosetta, and open it | The same dialogs as on Apple Silicon and Open Anyway | DESIGN.md §10.4, "Code signing" |
| The first release signed with picos's certificate (DESIGN.md §10.4): copy it to Applications from its Safari-downloaded `aarch64` DMG and open it; `codesign -dv --verbose=2` on it | The same dialogs as for 0.1.1 and Open Anyway; `Authority=picos`, no `runtime` flag | DESIGN.md §10.4, "Code signing" |

## P6: title bar, capture, and upscale

| Check | Expected | Record in |
|---|---|---|
| With VoiceOver on, ⋯ → Customize Title Bar: ⌥→ on a button, ⌫ on another, and a tool dragged from the shelf | VoiceOver reads each move | DESIGN.md §7.2, "Customize Title Bar" |
| AI upscale (Apple Silicon): a 640 × 480 photo, Fast, 8×; Cancel once the bar reads 100 % (while the PNG is encoded) | Cancel stops within a second and writes nothing (on 2026-12-11 it took 2.0 s: the cancel flag is read only after encoding) | DESIGN.md §6.8 |
| ⇧⌘X over a full-screen app (TextEdit, ⌃⌘F); then Settings → General → Screenshot delay 5 s, Take Screenshot in picos, and switch to that app | The overlays cover the full-screen app; after Save, picos comes forward with the screenshot in the annotate tool (on 2026-12-11 the overlay opened on picos's Space instead, unseen, so the NSPanel step in DESIGN.md §6.5 is due) | DESIGN.md §6.5, "Desktops and Spaces" |
| Bind Take Screenshot to a chord another app holds | The system-wide row says another app uses it; the chord still works inside picos (on 2026-12-11 neither held: macOS registered the chord for both apps, DESIGN.md §6.5) | DESIGN.md §6.5, "System-wide shortcut" |

## About sheet

| Check | Expected | Record in |
|---|---|---|
| The About sheet in the Intel build | No note about ONNX Runtime and the models (it shows on Apple Silicon) | DESIGN.md §10.5, "About sheet" |

## Updater

The Apple Silicon update from v0.1.1 to v0.1.2, the root-owned copy as an
administrator, Check for Updates, and View in an unbundled build were
checked on 2026-12-10 (DESIGN.md §10.4). Use a throwaway profile with
update checks on:

```sh
P="$(mktemp -d)"; mkdir -p "$P/config"
printf '{"version":1,"updateChecks":true}' > "$P/config/settings.json"
open -n --env PICOS_PROFILE_DIR="$P" /Applications/picos.app
```

| Check | Expected | Record in |
|---|---|---|
| The update with the `x64` DMG on an Intel Mac, or under Rosetta | The same, ending as 0.1.2 | DESIGN.md §10.4, "Updates" |
| 0.1.1 in `/Applications` owned by root, run as a standard user: update | macOS asks for an administrator's name and password; after it the update installs (the administrator case passed) | DESIGN.md §10.4, "Updates" |
| In the first certificate-signed release, allow Screen Recording and take a screenshot; then update it to the next release and take a screenshot again | No Screen Recording prompt and no picos alert after the update; the overlay shows | DESIGN.md §10.4, "Code signing" (one test certificate passed locally) |
| Check for Updates with Wi-Fi really off | "Couldn't reach GitHub to check for updates." (checked with an unreachable proxy instead, since Wi-Fi off would have cut the remote session) | DESIGN.md §8.3 |

## Not for this Mac

- picos on **macOS 11**: needs a Mac running macOS 11 (this one runs 27.2,
  and Apple Silicon cannot run macOS 11 in a virtual machine). The same
  holds for checking that OCR is hidden on macOS 11 to 13 on Apple Silicon.
- Everything that needs Linux, the **R1 gate** first: see
  [linux-checks.md](linux-checks.md).
