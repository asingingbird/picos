# Checks waiting for Linux

Work that only Linux can confirm. CI runs `bun run check`, the unit tests,
and the end-to-end suite on Ubuntu 22.04 under Xvfb, so those are not
listed here; everything below needs a person, a real desktop session, or
real graphics hardware. When an item is done, delete it here; delete this
file when it is empty.

The checks were run on 2026-12-11 on Ubuntu 24.04.5 with GNOME 46 on X11,
an RTX 4090 with NVIDIA's driver 580.196.07, one 4K monitor at 200 %, a
mouse, and no touchpad, with the release bundles of `56024f4` built on
Ubuntu 22.04. Their results are in DESIGN.md, ROADMAP.md,
[p1.md](perf/p1.md#linux-2026-12-11), and
[p5.md](perf/p5.md#linux-2026-12-11). What is left below is what that run
could not do (Wayland, a touchpad, a Fedora desktop) and the rows that
failed, each saying what happened.

## Setup

On Ubuntu 22.04 or newer (the release is built on 22.04), from `main`:

```sh
sudo apt-get install -y build-essential curl libwebkit2gtk-4.1-dev \
  libappindicator3-dev librsvg2-dev patchelf xdg-utils nasm \
  libgbm-dev libdrm-dev libwayland-dev
curl -sSf https://sh.rustup.rs | sh        # rust-toolchain.toml pins the version
curl -fsSL https://bun.sh/install | bash
git clone https://github.com/asingingbird/picos && cd picos
bun install --frozen-lockfile
bun run check && bun run test
bun run bench:fixtures bench-fixtures-50 50
bun tauri build                            # .deb, .rpm, and .AppImage in target/release/bundle/
```

Use a throwaway profile for every run so nothing lands in the real one:
`PICOS_PROFILE_DIR="$(mktemp -d)" ./target/release/picos <file>`.

## Needs a native Linux install with NVIDIA's driver

The reference machine of DESIGN.md §8.1: the proprietary NVIDIA driver, a
real GNOME session, ideally both Wayland and X11 (chosen at the login
screen).

| Check | Expected | Record in |
|---|---|---|
| **R1 gate:** the measurement run (commands in [p1.md](perf/p1.md#how-to-reproduce-1)), then zoom and pan a 24 MP JPEG by hand | 60 fps without dropped frames, as §8.1 asks. If not, stop: the UI framework is revisited before P1 closes (on 2026-12-11 it failed on X11: pan and zoom ran at about 31 fps with 79–84 of 93–95 frames dropped, n = 3; with `WEBKIT_DISABLE_DMABUF_RENDERER=1` at 62 fps with 0–1 dropped, n = 3, [p1.md](perf/p1.md#linux-2026-12-11). Wayland was not run) | ROADMAP.md, P1, "Gate (R1)"; DESIGN.md §8.1 and §12 (R1) |
| The rest of the measurement run, the idle mode, and the browse mode (three runs, 50 JPEGs with the filmstrip) | Within the §8.1 budgets. Memory as in the P0 container: `Private_Clean + Private_Dirty` from `/proc/<pid>/smaps_rollup`, summed over picos and its descendants ([p0.md](perf/p0.md#how-to-reproduce)) (on 2026-12-11, X11: cold start 1,053–1,489 ms, n = 3; idle 359–365 MiB in all and 196–198 MiB for picos, n = 3; browse 1,413–1,468 MiB 15 s after the last image, n = 4, and a fifth run froze when WebKitWebProcess exited, [p1.md](perf/p1.md#linux-2026-12-11)) | [p1.md](perf/p1.md#linux-2026-12-11); DESIGN.md §8.1; ROADMAP.md, P1, "Keep memory" item |
| The caption buttons on Wayland: minimize, maximize and restore, close; drag the title bar; double-click it; resize from an edge | Each works as in other GNOME apps (on X11 each did, 2026-12-11) | ROADMAP.md, P1, "custom caption buttons"; DESIGN.md §7.2 |
| Pinch on a physical touchpad over an image | Zooms smoothly around the fingers (DESIGN.md §6.1, item 5: WebKitGTK is "[to verify]") | ROADMAP.md, P1, "Zoom modes" item |

## Any Linux desktop

| Check | Expected | Record in |
|---|---|---|
| Install the `.rpm` on a Fedora desktop; open a JPEG from Files with "Open With"; uninstall | picos is in the app menu and in Files' "Open With" for each of the eight formats, without becoming the default (`xdg-mime query default image/jpeg` is unchanged); the file opens at its place in the folder; uninstalling removes the menu entry and the associations (the `.deb` passed on Ubuntu 24.04 on 2026-12-11; there `xdg-mime query default image/avif`, for which no default was set, picked picos until it was uninstalled) | ROADMAP.md, P1, "File associations" item; DESIGN.md §10.4 |
| The update, from the published [v0.1.1](https://github.com/asingingbird/picos/releases/tag/v0.1.1) to the published [v0.1.2](https://github.com/asingingbird/picos/releases/tag/v0.1.2), with update checks on in a throwaway profile (`P=$(mktemp -d); mkdir -p $P/config; printf '{"version":1,"updateChecks":true}' > $P/config/settings.json`, then start picos with `PICOS_PROFILE_DIR=$P`). Install 0.1.1's `.rpm` (Fedora); wait for the toast, Update, Install Update; then, in 0.1.2, Ctrl+K → "Check for Updates". With 0.1.1's `.deb` (Ubuntu), cancel the password once | The `.rpm` and the `.deb` ask for the password through `pkexec` (GNOME's dialog) and install the newer package (cancelling the password instead shows "picos isn't allowed to replace itself. Download the update from the release page instead."); picos restarts as 0.1.2 (Ctrl+K → About picos), and its Check for Updates says "picos is up to date." (On 2026-12-11 the `.deb` and the AppImage updated to 0.1.2, the AppImage keeping its `0.1.1` file name. Cancelling the `.deb`'s pkexec dialog brought up a zenity password box, tauri-plugin-updater's fallback, and then 0.1.1's own "The update couldn't be installed" message; whether the `.deb`'s picos reopened by itself was not observed) | DESIGN.md §10.4, "Updates" |
| Customize Title Bar with Orca on: Alt+→ on a button, Delete on another, and a tool dragged from the shelf | Orca reads each move (on 2026-12-11 Orca 46.1 read the dialog and the focused button again after Alt+→ and Delete, but never the "moved to place" or "removed" announcement; the rest of the Mac list's row passed on X11) | DESIGN.md §7.2, "Customize Title Bar" |
| 8× upscale's 5120 × 3840 result, checked for tile seams; the copy buttons with GNOME's Reduced Animation on | No column or row of the result stands out but the photo's own edges; the check swaps in without growing (the rest of the Mac list's P6 rows passed on X11 on 2026-12-11) | DESIGN.md §6.8; §7.4, "Copy buttons" |
| X11: Ctrl+Shift+X from another app; bind Take Screenshot to a chord another app has grabbed | The overlays open on the current workspace and take the keyboard (Esc works); the screenshot opens in picos; a grabbed chord makes the row say another app uses it (on 2026-12-11, at `56024f4`: from Chrome the overlay opened but the keyboard stayed with Chrome, so Esc went there; from another workspace it worked. A chord another X client grabbed could not be recorded in Settings → Shortcuts, the row said so after a restart, and the chord never reached picos, its own window included. `ef0e975` has changed the hotkey code and the row's text since) | DESIGN.md §6.5 |
| Wayland session: Settings → General; then a 5 s delay, Take Screenshot, switch workspace | The system-wide row is off and disabled, pointing to the delay; the capture runs after about 5 s on the workspace in front (the portal may ask) | DESIGN.md §6.5 |
| Take Screenshot with picos visible and a pin open | picos's main window and the pin are in the frame and can be outlined; no helper window is (on X11 at 200 %, 2026-12-11, both were in the frame and no helper window showed, but every outline was twice the size and position of its window, as in the Take Screenshot row) | DESIGN.md §6.5 |
| `Ctrl+C` on a 4032 × 3024 photo and on a smaller image, paste into GIMP or LibreOffice; `Ctrl+Shift+C`, paste into a text editor | The same image; the file's path (on X11, 2026-12-11, the path and images up to 2304 × 1728 pasted, through a GTK paste since neither app was installed; a 4032 × 3024 JPEG never did: its PNG transfer stalled until GTK gave up after 30 s) | ROADMAP.md, P1, "Copy image" item |
| Two-finger scroll on a touchpad over a zoomed-in image; then Ctrl + scroll | The scroll pans; with Ctrl it zooms around the pointer (DESIGN.md §6.1, item 5; with a mouse wheel both passed on 2026-12-11) | ROADMAP.md, P1, "Zoom modes" item |
| `Ctrl+K` → "Take Screenshot" on X11, then on Wayland (GNOME), with two monitors if there are | On X11 each monitor gets an overlay with the frozen screen, and clicking a window keeps it. On Wayland, record what happens: whether the desktop portal shows its own dialog first, and whether the overlays land on their monitors (DESIGN.md §6.5, "Wayland", "[to verify]"). The PNG lands in `~/Pictures/Screenshots` (or the profile's `screenshots` folder) and opens in the annotate tool (on X11 at 200 % with one monitor, 2026-12-11: mutter kept the overlay inside the work area, maximized, so the frozen frame was shifted by the top bar and the dock and did not cover the monitor; outlines, and the windows a click kept, were twice the size and position of the real ones, since xcap divides the monitor's geometry by Xft.dpi / 96 but not the windows'. The PNG landed and opened in the annotate tool. Wayland was not run) | ROADMAP.md, P4, first two items; DESIGN.md §6.5 |
| `Ctrl+K` → "Scan QR Code on Screen" over a code in another window, on Wayland | It lists the code; nothing is saved; Open Link opens the default browser (on X11 this and Scan QR Code on Clipboard passed on 2026-12-11) | ROADMAP.md, P4, QR item |
| `Ctrl+K` → "Stitch Images" with three photos: change layout, spacing, and Same Height, then Export | The preview keeps up in WebKitGTK; the PNG matches it (on 2026-12-11 the preview kept up and the PNG's layout matched, but two photos whose profile differed from the third's came out 12–16 levels darker in the PNG than in the color-managed preview, as DESIGN.md §6.7 says for mixed profiles; not retried with one profile) | ROADMAP.md, P4, stitch item |
| `Ctrl+K` → "Pin to Screen", on X11 and on Wayland: drag it, scroll over it, `Ctrl` + scroll, right-click → Opacity → 40 %, right-click → Click Through, then click what is behind; `Ctrl+K` → "Make Pins Clickable" | On X11 the pin stays above other windows, fades with the desktop showing through (needs a compositor), and lets clicks through. On Wayland, record whether it stays on top, where it opens (absolute placement is restricted), and whether click-through works (on X11, 2026-12-11: dragging, opacity, staying on top, and click-through passed, but no pin went below Tauri's default window size, 800 × 600 logical: a 444 × 444 image opened at that size, stretched, and scrolling down stopped there and only moved the pin. Wayland was not run) | ROADMAP.md, P4, pin item; DESIGN.md §6.5, "Pin" |
| OCR (`Ctrl+Shift+T`) under `strace -f -e trace=connect`, without `ORT_DISABLE_TELEMETRY` in the environment; then `ls ~/.cache/Microsoft/DeveloperTools` | No connection to `mobile.events.data.microsoft.com` and no `.onnxruntime` folder (on 2026-12-11 the `.deb` in an Ubuntu 22.04 container did both: ONNX Runtime 1.31.0 uploaded about 1.2 KB over TLS about 10 s after OCR started, although picos turns its telemetry off; with `ORT_DISABLE_TELEMETRY=1` nothing was sent, n = 1 each way. The rest of the OCR row passed, on the `.deb` and the AppImage) | DESIGN.md §8.3; §6.8, "Runtime" |
| Two 24 MP JPEGs: `Ctrl+K` → "Compare"; pinch on a touchpad | Both images zoom together; record whether the pinch arrives at all (DESIGN.md §6.1, item 5; the rest of the row passed with a mouse on 2026-12-11) | DESIGN.md §6.10, "Compare" |
| A 24 MP JPEG: `Ctrl+Alt+C`; drag each slider quickly from end to end with a touchpad; then `Ctrl+Alt+C` on Wayland | Record whether the image follows the sliders smoothly in WebKitGTK and whether `Ctrl+Alt+C` reaches picos on Wayland (with a mouse on X11 the row passed on 2026-12-11) | DESIGN.md §6.10, "Light adjustments" |
| `Ctrl+K` → "Make PDF": drag a row's grip with a touchpad | The grip drag moves the row in WebKitGTK (with a mouse it did, and the rest of the row passed, on 2026-12-11) | DESIGN.md §6.10, "Image→PDF" |
| `Ctrl+K` → "Pick Color from Screen" on GNOME Wayland, then on X11, with a window of a known flat color (a GTK color chooser showing `#1E90FF`) on screen; click inside it; then once with a 200 % display scale | Record whether the portal's own dialog shows first on Wayland (§6.5) and whether the overlays cover each monitor; the loupe shows the frozen frame at the pointer, the click picks `#1E90FF` and the main window's card shows it; at 200 % each loupe cell is one physical pixel and the pick lands under the pointer; nothing is saved (on X11 at 200 %, 2026-12-11, the pick, the loupe, and saving nothing passed, but the overlay had the Take Screenshot row's work-area shift and did not cover the monitor. Wayland was not run) | DESIGN.md §6.10, "Eyedropper and palette" |
| A 24 MP JPEG: `W`; drag Opacity and Size with a touchpad | The preview keeps up with the sliders (with a mouse it did, and the rest of the row passed with IBus, on 2026-12-11) | DESIGN.md §6.10, "Watermark" |
| On Ubuntu 24.04 without libheif: open an iPhone `.heic`; then `sudo apt install libheif1 libheif-plugin-libde265` and look at the filmstrip without restarting picos | It opens upright and its thumbnail shows (on 2026-12-11 the image opened, but the thumbnails of the three HEVC files stayed blank until picos restarted; the rest of the row passed) | DESIGN.md §6.1, format table (HEIC row) |
| On Fedora with `libheif`: open a portrait iPhone `.heic`, a 10-bit HEIC (`heif-enc -b 10`), and an AV1 `.heif` (`heif-enc -A`) | All open upright once with colors as in GNOME's Image Viewer (on 2026-12-11, Fedora 45: with Fedora's own libheif, which has no HEVC decoder, the HEIC files showed the message, and it names only the Debian and Ubuntu package; with RPM Fusion's `libheif-freeworld` all three opened. Ubuntu 22.04 passed) | DESIGN.md §6.1, format table (HEIC row) |
| Orca on (GNOME: Super+Alt+S): `Ctrl+K`, type `crop`, ↓ | Orca reads the palette's highlighted action (on 2026-12-11 Orca 46.1 got no focus event for the search field, stayed in browse mode, and took the letters as its own commands, so the field stayed empty; the rest of the row passed on X11) | DESIGN.md §7.6 |
| Settings → Appearance at 130 %, light and dark, with the caption buttons drawn by picos: Tab to Minimize, Maximize, Close | Each shows the 2 px ring, and Close's hover red keeps its white × readable (on 2026-12-11 the hover passed, but each ring showed only its left and right edges, at 100 % too, and Close also lost its right edge at the window's edge) | DESIGN.md §7.6 |
