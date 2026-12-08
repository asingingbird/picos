# Checks waiting for a Mac

Work done on the Windows development PC that only a Mac can confirm. When an
item is done, delete it here; delete this file when it is empty. The checks
from `110021f` were run on 2026-12-07; their results are in
[p1.md](perf/p1.md#macos-2026-12-07).

## Needs a person at the Mac

The pinch and the two-finger scroll were checked with events posted through
the system's event tap, which take the same AppKit and WebKit path as a
trackpad's, but not with a physical trackpad.

| Check | Expected |
|---|---|
| Pinch on the trackpad over an image | Zooms smoothly around the fingers, at the speed of the fingers |
| Two-finger scroll on the trackpad | Today this **zooms**, as the mouse wheel does. Decide whether it should pan instead, as in Preview (DESIGN.md §6.1, item 5, "[to decide]") |

Record in ROADMAP.md, P1, the "Zoom modes" item.

## P1 features (built 2026-12-08 on Windows)

From `main` at the commit that adds them, or later. Arm builds need no NASM
(only x86_64 builds do, DESIGN.md §10.1). Setup:

```sh
git pull && bun install --frozen-lockfile
bun run check && bun run test
bun run bench:fixtures bench-fixtures-50 50
bun tauri build
cp -R target/release/bundle/macos/picos.app /Applications/
```

Use a throwaway profile for every run so nothing lands in the real one:
`open -n --env PICOS_PROFILE_DIR="$(mktemp -d)" /Applications/picos.app --args <file>`.

| Check | Expected | Record in |
|---|---|---|
| `F`, then move the pointer to the top edge, then `Esc` | Full screen; picos's title bar and filmstrip hide; at the top edge the bar slides in and macOS shows its traffic lights over it without overlap that hides picos's buttons; `Esc` leaves | DESIGN.md §7.2 (macOS, "[to verify on a Mac]") |
| The green button, in and out | picos follows: bar hidden in full screen, back afterwards | DESIGN.md §7.2 |
| `S` in a folder; `Space`; `Esc` | Full screen, the next image every 4 s, a pause, then back to the window | ROADMAP.md, P1, "Rotate and flip" item |
| ⌘, → Appearance → Dark while macOS is light (and the reverse) | The whole window, including the traffic-light area, turns dark | ROADMAP.md, P1, "Settings" item |
| Change a setting, then quit at once with ⌘Q; reopen | The setting is kept (the save runs on window close; ⌘Q may skip it) | ROADMAP.md, P1, "Settings" item |
| UI scale 130 % | Controls grow; the traffic lights stay centered on the 44 pt bar | DESIGN.md §7.3 |
| ⌘⌫ on a throwaway copy, Return in the confirmation, the first time | Nothing happens before Return; then macOS asks once whether picos may control Finder (picos asks Finder, decided for Put Back). Allowed: the file is in the Trash, with Finder's sound, and Put Back restores it. Refused (reset with `tccutil reset AppleEvents io.github.asingingbird.picos`, then refuse): the "couldn't move" message and the file stays | ROADMAP.md, P1, "Copy image" item |
| ⌘, → Shortcuts: change Rotate Right to another key | The new key turns the image and `R` no longer does; ⌘ chords show as ⌘ | ROADMAP.md, P1, "Command palette" item |
| ⌘C, then Preview → File → New from Clipboard; ⇧⌘C, then paste in TextEdit | The same image; the file's path | ROADMAP.md, P1, "Copy image" item |
| ⌘K → "Show in Finder" | Finder opens with the file selected | ROADMAP.md, P1, "Copy image" item |
| A real camera photo, `I` | Camera, exposure, date, color profile, location as Preview's inspector shows them | ROADMAP.md, P1, "Info panel" item |
| `crates/picos-core/fixtures/quadrants.avif`; a large animated GIF in a small window | The AVIF shows; the GIF plays | ROADMAP.md, P1, "Animated GIF" item |
| A Display P3 photo larger than the window (an iPhone photo exported as JPEG keeps its profile), next to Preview, on the Mac's display | The same saturated colors at fit, zoomed past 100 %, and in the filmstrip thumbnail: every copy picos encodes now carries the photo's profile | ROADMAP.md, P1, "Color profiles" item |
| `bun run test:e2e` | 26/26. CI's macOS job passed on `b5bef1e`, with 23; the three color-profile tests are new | ROADMAP.md, P1, "End-to-end" item |

Measurements, recorded in a new macOS section of [p1.md](perf/p1.md) and in
DESIGN.md §8.1's macOS column; the commands are under "P1 features on
Windows" in p1.md, launched through `open -n -W --env …` as before:

1. The measurement run on `bench-fixtures-50`, twice (the second with the
   first run's profile, so thumbnails are cached).
2. The idle mode, twice: total and picos at rest, and the peak while
   thumbnails generate.
3. The browse mode, three times: the budget figure 15 s after the last
   image, now with 50 JPEGs and the filmstrip.

## Not for this Mac

- picos on **macOS 11**: needs a Mac running macOS 11 (this one runs 27.2,
  and Apple Silicon cannot run macOS 11 in a virtual machine).
- Everything that needs Linux, the **R1 gate** first: see
  [linux-checks.md](linux-checks.md).
