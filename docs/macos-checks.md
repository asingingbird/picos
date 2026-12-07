# Checks waiting for a Mac

Work done on the Windows development PC that only a Mac can confirm. Run
them on the Apple Silicon Mac used for the P0 macOS runs, from `main` at
`110021f` or later, and record each result where the item says. When an item
is done, delete it here; delete this file when it is empty.

Setup, from the repository root:

```sh
git pull
bun install --frozen-lockfile
bun run check && bun run test
bun run bench:fixtures bench-fixtures   # if bench-fixtures/ is missing
bun tauri build                         # .app and .dmg
```

Launch the bundle through LaunchServices so `Info.plist`'s `LSEnvironment`
(`MallocLargeCache=0`) applies, and sample memory the way
[p0.md](perf/p0.md#how-to-reproduce) describes for macOS (physical
footprint of picos and every process it is responsible for).

## 1. Opening files from outside picos (P1)

Built and checked on Windows only ([ROADMAP.md](ROADMAP.md), P1). Copy
`target/release/bundle/macos/picos.app` to `/Applications` first, so
LaunchServices registers its file associations.

| Check | How | Expected |
|---|---|---|
| "Open With" lists picos | In Finder, right-click a `.jpg`, `.png`, `.gif`, `.webp`, `.bmp`, `.ico`, and `.tif` → Open With | picos is listed for each, but is not the default app (it is declared `Alternate`) |
| Open With, picos not running | Pick picos in Open With | picos starts showing that file, at its place in the folder ("n of N") |
| Open With, picos running | With picos open on one image, Open With another | The running window switches to the new file; no second window or Dock icon |
| A folder | `open -a picos ~/path/to/bench-fixtures` | The first image of the folder |
| Command line | `/Applications/picos.app/Contents/MacOS/picos ~/path/photo.jpg` | Opens that file; a second such command while picos runs hands over to the running window and exits |
| A folder with no images | `open -a picos` on an empty folder | "This folder has no images picos can open." |

Record in ROADMAP.md, P1, the "File associations" item.

## 2. Zoom modes and gestures (P1)

Checked in Chromium only; WKWebView sends trackpad pinches as gesture
events, which picos handles but nobody has seen work
([DESIGN.md](DESIGN.md) §6.1, item 5).

| Check | Expected |
|---|---|
| Pinch on the trackpad over an image | Zooms smoothly around the fingers, at the speed of the fingers; no jump, and no doubled zoom (which would mean WKWebView also sends Ctrl + wheel) |
| Two-finger scroll on the trackpad | Today this **zooms**, as the mouse wheel does. Note whether that feels wrong on a Mac, where Preview pans; it is a decision for P1 |
| `0`, then `0` again | Fit, then fill (covers the window); the HUD's fit button shows the next action in its tooltip |
| Next image after fill | The next image is also filled |
| Press `1`, then drag fast and let go | The image glides on and slows down, and stops at the edges |
| The same with System Settings → Accessibility → Display → Reduce motion | It stops where you let go |
| Drag a file over the empty window | Only the "Drop to open" prompt shows; the empty state fades out |

Record in DESIGN.md §6.1 item 5 (replace "[to verify on a Mac]") and in
ROADMAP.md, P1, the "Zoom modes" item.

## 3. Measurements (P1)

Record in [p1.md](perf/p1.md), in a macOS section, and the browse figure in
DESIGN.md §8.1 (the "Memory after browsing a folder" row, macOS column).

1. **The measurement run**, which now also has `twoAheadMs` and
   `heldKeyLastMs` (folder navigation, ±2 prefetch):
   ```sh
   open -n -W --env PICOS_BENCH_DIR="$PWD/bench-fixtures" --env PICOS_BENCH_HOLD_MS=6000 \
     --env PICOS_BENCH_OUT="$PWD/bench-results/p0-macos.json" target/release/bundle/macos/picos.app
   ```
   Twice. Compare with the Windows table under "Folder navigation" in p1.md
   and with the macOS P0 numbers in p0.md (cold start, pan and zoom).
2. **Browse memory**, the budget figure (≤ 1,000 MB, read 15 s after the
   last image):
   ```sh
   open -n -W --env PICOS_BENCH_DIR="$PWD/bench-fixtures" --env PICOS_BENCH_MODE=browse \
     --env PICOS_BENCH_HOLD_MS=20000 --env PICOS_BENCH_OUT="$PWD/bench-results/browse-macos.json" \
     target/release/bundle/macos/picos.app
   ```
   Three runs, sampling every 0.5 s. Report the total and the split between
   picos, WebContent, and the GPU process at the 12th image and 15 s after
   the last one (the TIFF at 100 %, drawn with tiles). Also note whether
   WebKit's memory shrinks within 60 s of idle, which WebView2's does not.
3. **Tiles on WKWebView:** open `bench-fixtures/scan.tiff`, press `1`, pan,
   and zoom to 150 % and 400 %: the image is sharp and has no seams between
   512-pixel tiles. Then go to the next image and check that picos's
   footprint drops by about the TIFF's 72 MB decoded copy.

## Not for this Mac

- picos on **macOS 11**: needs a Mac running macOS 11 (this one runs 27.2).
- The **R1 gate** and the custom caption buttons on Linux: need a native
  Linux install with NVIDIA's driver.
