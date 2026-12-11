# Checks waiting for a Mac

Work done on the Windows development PC that only a Mac can confirm. When an
item is done, delete it here; delete this file when it is empty. The checks
from `110021f` were run on 2026-12-07; their results are in
[p1.md](perf/p1.md#macos-2026-12-07). Those from `d754ea1` and `f74c1c0`
were run on 2026-12-10 on Apple Silicon with macOS 27.2.1; their results
are in ROADMAP.md, DESIGN.md, [p1.md](perf/p1.md#p1-features-on-macos-2026-12-10),
and [p5.md](perf/p5.md). That run drove picos through the accessibility
tree and posted input, so what is left below is mostly what needs a
person's pointer, trackpad, or ears, or other hardware.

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

## P6: title bar buttons (built 2026-12-10 on Windows)

| Check | Expected | Record in |
|---|---|---|
| With an image open, the title bar at the default size, then the window dragged down to its narrowest, then ⋯; then a short window and ⋯ again. Then ⋯ → Customize Title Bar: drag Pin to Screen from the shelf to the right of the title, drag Open across the title, drag Info off the bar, ⌥→ on a button, ⌫ on another, Reset. Then two-finger click a title bar button → Remove, and two-finger click the bar between buttons | By default Open, Take Screenshot, Scan QR Code, and Recognize Text sit left of the title (Recognize Text on Apple Silicon with macOS 14 or later only) and Copy Image, Move to Trash, Search, Edit, and Info right of it; narrowing hides the buttons nearest the title first, and none overlaps the traffic lights or the title. The ⋯ menu lists the hidden buttons too, each with its icon under its group's heading (File, Browse, View, Edit, Tools, Window); in a short window it ends at the window's bottom and scrolls with two fingers and the arrow keys. In the sheet an accent line shows where a dragged tool lands; every change shows in the window's bar at once and survives a relaunch; VoiceOver reads each move. The two-finger click on a button offers Remove "tool" and Customize Title Bar, between buttons only the latter; neither starts a window drag | DESIGN.md §7.2, "Customize Title Bar" |
| Settings (⌘,) → General → Language: English, then 简体中文, then System; with English set, ⌘K → "Pin to Screen" and Control-click the pin | Each choice changes the whole window at once and survives a relaunch; the pin's menu is in the language chosen. The macOS menu bar stays as Tauri builds it | DESIGN.md §3, "Languages at launch" |
| Annotate (`A`) on an iPhone photo: an arrow; drag the Line Width slider with the trackpad; ⌘Z; two-finger click the width's number, type 1, Return; then the highlighter; then `T` and `M` (click once on the image) | The arrow thickens as the slider moves and the value reads the image's pixels; one ⌘Z puts it back; the typed 1 makes a 1 px line; the highlighter's value is five times the pen's; Text Size and Zoom are sliders, and typing 4 in the zoom's number enlarges the selected magnifier four times | DESIGN.md §6.4, "Preview" |
| Two-finger click the numbers beside sliders: watermark Size, adjust Exposure (type `-0,5`), Export quality, Settings → Slideshow interval; Escape in one; Return in another inside a sheet | Each turns into a field holding the value, selected; Return takes it (Exposure reads −0.50), Escape closes only the field and leaves the sheet or tool open; Return inside the watermark panel does not apply the watermark | DESIGN.md §7.4, "Slider values" |
| Watermark (`W`): drag the text mark from its corner to the middle with the trackpad; zoom to 200 % and drag beside the mark; Tiled, drag on the image; then a spot in the picker | The mark follows with an outline, the picker reads Custom and Margin hides; beside the mark the image pans; with Tiled the whole pattern shifts and two-finger scroll pans; a spot snaps it back; Apply adds one step | DESIGN.md §6.10, "Watermark" |
| AI upscale (Apple Silicon): a 640 × 480 photo, Fast, 8×, then the same at 4×; Cancel an 8× run in its second half | 2×, 4×, 8× are offered and the file is `<name>-8x.png`, 5120 × 3840, without tile seams; the bar never goes back; record both times in perf/p5.md (8× is expected near 5× the 4× time); Cancel stops within a second and writes nothing; a photo over 2048 × 2048 shows Too Large at 8× | DESIGN.md §6.8 |
| Take Screenshot from the title bar with picos in front; click picos's window in the overlay; with a pin open, the same | picos is in the frozen frame and its window outlines and is kept; the pin can be picked; no overlay is ever outlined; the screenshot opens in the annotate tool | DESIGN.md §6.5 |
| ⇧⌘X with Safari in front and picos on another Space; then over a full-screen app (TextEdit, ⌃⌘F) | The overlays appear on the current Space without switching; over the full-screen app they cover it (if they do not, the NSPanel or Accessory-policy decision in DESIGN.md §6.5 is due); after Save, picos comes forward with the screenshot in the annotate tool | DESIGN.md §6.5 |
| Settings → General → Screenshot delay 5 s; Take Screenshot in picos, then swipe to another Space or full-screen app; again, with Esc during the countdown; then ⇧⌘X with picos in front | The countdown shows in picos; after about 5 s the overlays appear on the Space now in front; Esc or Cancel stops it; with picos in front ⇧⌘X starts one capture after the delay, and Settings → Shortcuts can still record ⇧⌘X | DESIGN.md §6.5 |
| Bind Take Screenshot to a chord another app holds | The system-wide row says another app uses it; the chord still works inside picos | DESIGN.md §6.5 |
| The copy buttons: the color card's HEX row, OCR's Copy All and a block's button, the palette's Copy All, a QR result's Copy | Each icon turns into a green check (and its label into "Copied") for about 1.5 s, without a toast, then turns back; with Reduce motion on, the check swaps in without growing | DESIGN.md §7.4, "Copy buttons" |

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
