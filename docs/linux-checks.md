# Checks waiting for Linux

Work that only Linux can confirm. CI runs `bun run check`, the unit tests,
and the end-to-end suite on Ubuntu 22.04 under Xvfb, so those are not
listed here; everything below needs a person, a real desktop session, or
real graphics hardware. When an item is done, delete it here; delete this
file when it is empty.

The checks were run on 2026-12-11 on Ubuntu 24.04.5 with GNOME 46 on X11,
an RTX 4090 with NVIDIA's driver 580.196.07, one 4K monitor at 200 %, a
mouse, and no touchpad, with the release bundles of `56024f4` built on
Ubuntu 22.04, and the fixes for what failed then were re-checked there
the same evening. The results are in DESIGN.md, ROADMAP.md,
[p1.md](perf/p1.md#linux-2026-12-11), and
[p5.md](perf/p5.md#linux-2026-12-11). What is left below is what those
runs could not do (Wayland, a touchpad, a Fedora desktop) and the rows
that still fail or were not checked again, each saying what happened.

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
| **R1 gate** on Wayland: the measurement run (commands in [p1.md](perf/p1.md#how-to-reproduce-1)), then zoom and pan a 24 MP JPEG by hand | 60 fps without dropped frames, as §8.1 asks. If not, stop: the UI framework is revisited before P1 closes (on X11, 2026-12-11, with the variables picos now sets at launch, `WEBKIT_DISABLE_DMABUF_RENDERER=1` among them with NVIDIA's driver, pan ran at 62.2–62.7 fps with no frame dropped and zoom at 62.3–62.6 fps with one frame dropped in three runs, [p1.md](perf/p1.md#with-picoss-launch-settings-2026-12-11-evening); zooming and panning by hand there had no frame count, as a screen recording could not count the frames) | ROADMAP.md, P1, "Gate (R1)"; DESIGN.md §8.1 and §12 (R1) |
| The rest of the measurement run, the idle mode, and the browse mode (three runs, 50 JPEGs with the filmstrip) | Within the §8.1 budgets. Memory as DESIGN.md §8.1 counts it on Linux: `Private_Dirty + SwapPss` from `/proc/<pid>/smaps_rollup`, summed over picos and its descendants (on X11, 2026-12-11, with picos's launch settings, n = 3 each: cold start 382–393 ms; idle 157 MiB in all, and 47.4–47.8 MiB (49.7–50.1 MB) for picos, at its 50 MB, within it in MiB and one run 0.1 MB over in decimal MB; browse 316–344 MiB 15 s after the last image, [p1.md](perf/p1.md#with-picoss-launch-settings-2026-12-11-evening). Wayland was not run) | [p1.md](perf/p1.md#linux-2026-12-11); DESIGN.md §8.1; ROADMAP.md, P1, "Keep memory" item |
| The caption buttons on Wayland: minimize, maximize and restore, close; drag the title bar; double-click it; resize from an edge | Each works as in other GNOME apps (on X11 each did, 2026-12-11) | ROADMAP.md, P1, "custom caption buttons"; DESIGN.md §7.2 |
| Pinch on a physical touchpad over an image | Zooms smoothly around the fingers (DESIGN.md §6.1, item 5: WebKitGTK is "[to verify]") | ROADMAP.md, P1, "Zoom modes" item |
| A JPEG tagged with orientation 3 (turned 180°), by eye at fit and fill sizes | No line across the image (on 2026-12-11, at `56024f4`, a 1 px light vertical line crossed two such photos, not at 100 % and not with `WEBKIT_DISABLE_DMABUF_RENDERER=1`, which picos now sets with NVIDIA's driver. A scripted re-check found no line with that renderer off, but none with it forced on, `WEBKIT_DISABLE_DMABUF_RENDERER=0`, either, so it showed nothing) | DESIGN.md §6.1, item 9; ROADMAP.md, P2 |

## Any Linux desktop

| Check | Expected | Record in |
|---|---|---|
| Install the `.rpm` on a Fedora desktop; open a JPEG from Files with "Open With"; uninstall | picos is in the app menu and in Files' "Open With" for each of the eight formats, without becoming the default (`xdg-mime query default image/jpeg` is unchanged); the file opens at its place in the folder; uninstalling removes the menu entry and the associations (the `.deb` passed on Ubuntu 24.04 on 2026-12-11; there `xdg-mime query default image/avif`, for which no default was set, picked picos until it was uninstalled) | ROADMAP.md, P1, "File associations" item; DESIGN.md §10.4 |
| The update, with update checks on in a throwaway profile (`P=$(mktemp -d); mkdir -p $P/config; printf '{"version":1,"updateChecks":true}' > $P/config/settings.json`, then start picos with `PICOS_PROFILE_DIR=$P`), from the first published release that installs its `.deb` and `.rpm` itself (one after [v0.1.2](https://github.com/asingingbird/picos/releases/tag/v0.1.2)) to a newer one. Install the older `.rpm` (Fedora); wait for the toast, Update, Install Update; then, in the newer one, Ctrl+K → "Check for Updates". With the older `.deb` (Ubuntu), cancel the password once | The `.rpm` and the `.deb` ask for the password once, through `pkexec` (GNOME's dialog), and install the newer package (cancelling the password instead shows "picos isn't allowed to replace itself. Download the update from the release page instead."); picos restarts as the newer version (Ctrl+K → About picos), and its Check for Updates says "picos is up to date." (On 2026-12-11 the `.deb` and the AppImage updated from v0.1.1 to v0.1.2, the AppImage keeping its `0.1.1` file name, but cancelling the `.deb`'s password brought up tauri-plugin-updater's zenity password box and then 0.1.1's "The update couldn't be installed" message. picos now runs `pkexec dpkg -i` or `pkexec rpm -U` once itself: run through picos's install step, a cancelled password came back as refused, `pkexec` exiting with 126, with no second prompt and nothing installed. A whole update through it needs a signed release newer than the first with it, so it was not run) | DESIGN.md §10.4, "Updates" |
| Customize Title Bar with Orca on: drag a tool from the shelf to the bar | Orca reads the addition (on 2026-12-11, with picos sending these messages through ATK's announcement signal on Linux, Orca 46.1 said "Take Screenshot moved to place 3 on the left" after Alt+→ and "Take Screenshot removed" after Delete; the drag was not tried. ATK before 2.46, as on Ubuntu 22.04, has no such signal, so there picos says nothing) | DESIGN.md §7.2, "Customize Title Bar" |
| 8× upscale's 5120 × 3840 result, checked for tile seams; the copy buttons with GNOME's Reduced Animation on | No column or row of the result stands out but the photo's own edges; the check swaps in without growing (the rest of the Mac list's P6 rows passed on X11 on 2026-12-11) | DESIGN.md §6.8; §7.4, "Copy buttons" |
| X11: bind Take Screenshot to a chord another app has grabbed | The system-wide row says another app uses it (on 2026-12-11, at `56024f4`, a chord another X client grabbed could not be recorded in Settings → Shortcuts, the row said so after a restart, and the chord never reached picos, its own window included. `ef0e975` has changed the hotkey code and the row's text since) | DESIGN.md §6.5 |
| Wayland session: Settings → General; then a 5 s delay, Take Screenshot, switch workspace | The system-wide row is off and disabled, pointing to the delay; the capture runs after about 5 s on the workspace in front (the portal may ask); record where the countdown shows and whether it follows to the new workspace | DESIGN.md §6.5 |
| X11: a 5 s delay, Take Screenshot, switch to workspace 2; with two monitors, move the pointer to the other one | The countdown is on workspace 2, in the middle of the monitor the pointer is on, and is not in the screenshot | DESIGN.md §6.5, "Screenshot delay" |
| The tray icon on Ubuntu's GNOME (its AppIndicator extension on) and on KDE or another Fedora desktop: open its menu, choose each item; left-click the icon; Settings → General → "Show picos in the system tray" off and on | The picos icon shows while picos runs; Take Screenshot, Scan QR Code on Screen, and Pick Color from Screen open the overlay without the menu in it; Show picos, Open, and Settings bring picos forward; Quit picos quits; a left click brings picos forward; the switch takes the icon away and back. On GNOME without the extension, record that nothing shows and picos runs on | DESIGN.md §5.3, "Tray icon" |
| Take Screenshot at 200 % on X11 with a pin open | The pin is in the frame and is outlined at its place (on 2026-12-11 picos and the pin were in the frame and no helper window showed, but every outline was twice the size and position of its window; with windows now mapped in physical pixels, picos's own window was outlined at its place, and the pin was not tried) | DESIGN.md §6.5 |
| `Ctrl+C` on a 4032 × 3024 photo on Wayland, paste into GIMP or LibreOffice | The same image (on X11 picos now offers the PNG through GTK, which sends large data in parts, and on 2026-12-11 a GTK paste got the 4032 × 3024 photo in 0.26 s, where at `56024f4` it never arrived; on Wayland picos uses the clipboard plugin as before) | ROADMAP.md, P1, "Copy image" item |
| Two-finger scroll on a touchpad over a zoomed-in image; then Ctrl + scroll | The scroll pans; with Ctrl it zooms around the pointer (DESIGN.md §6.1, item 5; with a mouse wheel both passed on 2026-12-11) | ROADMAP.md, P1, "Zoom modes" item |
| `Ctrl+K` → "Take Screenshot" on Wayland (GNOME), and on X11 with two monitors | On X11 each monitor gets an overlay with the frozen screen, and clicking a window keeps it. On Wayland, record what happens: whether the desktop portal shows its own dialog first, and whether the overlays land on their monitors (DESIGN.md §6.5, "Wayland", "[to verify]"). The PNG lands in `~/Pictures/Screenshots` (or the profile's `screenshots` folder) and opens in the annotate tool (on X11 at 200 % with one monitor, 2026-12-11, with the overlay now full screen on its monitor and windows mapped in physical pixels, the overlay covered the monitor at 0,0, 5120 × 2880, with the keyboard; the frozen frame lined up with the screen; picos's window was outlined at its place, 2240 × 1520, and a click saved it at that size) | ROADMAP.md, P4, first two items; DESIGN.md §6.5 |
| `Ctrl+K` → "Scan QR Code on Screen" over a code in another window, on Wayland | It lists the code; nothing is saved; Open Link opens the default browser (on X11 this and Scan QR Code on Clipboard passed on 2026-12-11) | ROADMAP.md, P4, QR item |
| `Ctrl+K` → "Stitch Images" with a Display P3 photo and two of another profile: Export | The PNG's colors match the color-managed preview (on 2026-12-11, at `56024f4`, the preview kept up and the PNG's layout matched, but the two came out unconverted, 12–16 levels darker in the PNG than in the preview. Inputs whose profiles differ are now each converted to sRGB as drawn, and the PNG carries an sRGB profile; a unit test holds a Display P3 panel within 1 level of a reference, but the sheet was not run again) | ROADMAP.md, P4, stitch item |
| `Ctrl+K` → "Pin to Screen" on Wayland: drag it, scroll over it, `Ctrl` + scroll, right-click → Opacity → 40 %, right-click → Click Through, then click what is behind; `Ctrl+K` → "Make Pins Clickable" | Record whether it stays on top, where it opens (absolute placement is restricted), and whether click-through works (on X11 all of it passed on 2026-12-11, once pins were built at 1 × 1 points before taking their size: a 444 × 444 image pinned at 444 × 444, 400 × 400 three notches down and 524 × 524 six up, square) | ROADMAP.md, P4, pin item; DESIGN.md §6.5, "Pin" |
| Two 24 MP JPEGs: `Ctrl+K` → "Compare"; pinch on a touchpad | Both images zoom together; record whether the pinch arrives at all (DESIGN.md §6.1, item 5; the rest of the row passed with a mouse on 2026-12-11) | DESIGN.md §6.10, "Compare" |
| A 24 MP JPEG: `Ctrl+Alt+C`; drag each slider quickly from end to end with a touchpad; then `Ctrl+Alt+C` on Wayland | Record whether the image follows the sliders smoothly in WebKitGTK and whether `Ctrl+Alt+C` reaches picos on Wayland (with a mouse on X11 the row passed on 2026-12-11) | DESIGN.md §6.10, "Light adjustments" |
| `Ctrl+K` → "Make PDF": drag a row's grip with a touchpad | The grip drag moves the row in WebKitGTK (with a mouse it did, and the rest of the row passed, on 2026-12-11) | DESIGN.md §6.10, "Image→PDF" |
| `Ctrl+K` → "Pick Color from Screen" on GNOME Wayland, with a window of a known flat color (a GTK color chooser showing `#1E90FF`) on screen; click inside it; then once with a 200 % display scale | Record whether the portal's own dialog shows first (§6.5) and whether the overlays cover each monitor; the loupe shows the frozen frame at the pointer, the click picks `#1E90FF` and the main window's card shows it; at 200 % each loupe cell is one physical pixel and the pick lands under the pointer; nothing is saved (on X11 at 200 % all of it passed on 2026-12-11, the overlay covering the monitor once it was made full screen) | DESIGN.md §6.10, "Eyedropper and palette" |
| A 24 MP JPEG: `W`; drag Opacity and Size with a touchpad | The preview keeps up with the sliders (with a mouse it did, and the rest of the row passed with IBus, on 2026-12-11) | DESIGN.md §6.10, "Watermark" |
| On Fedora: open a portrait iPhone `.heic`, a 10-bit HEIC (`heif-enc -b 10`), and an AV1 `.heif` (`heif-enc -A`), first with Fedora's own `libheif`, then with RPM Fusion's `libheif-freeworld` | With Fedora's libheif, which has no HEVC decoder, the HEIC files show the message, and it names `libheif-freeworld` from RPM Fusion; with `libheif-freeworld` all open upright once with colors as in GNOME's Image Viewer (on 2026-12-11, Fedora 45: the message named only the Debian and Ubuntu package, and with `libheif-freeworld` all three opened. The messages now name Fedora's packages too, not yet seen on Fedora. Ubuntu 22.04 passed) | DESIGN.md §6.1, format table (HEIC row) |
| Orca on (GNOME: Super+Alt+S): `Ctrl+K`, type `crop`, ↓ | Orca reads the palette's highlighted action (on 2026-12-11, with the search field labelled and naming no active descendant before the first key, Orca 46.1 got its focus event and said "Search actions and recent files combo box. opens popup", but it still took the typed letters as structural navigation, "c" as "Wrapping to top", so `crop` never reached the field, and took picos's one-letter shortcuts the same way, `S` as "No more separators". Orca 46.1's WebKitGTK script, unlike its web script, never suspends structural navigation in a text field, which picos cannot change; Orca+Z, which toggles structural navigation, was not tried) | DESIGN.md §7.6 |
| Settings → Appearance at 130 %, dark, with the caption buttons drawn by picos: Tab to Minimize, Maximize, Close | Each shows the 2 px ring, and Close's hover red keeps its white × readable (on 2026-12-11, with the ring now drawn inside the buttons, the light theme showed the whole ring in each, top and bottom included, after 130 % was chosen in Appearance, the scale itself not confirmed; dark was not checked again) | DESIGN.md §7.6 |
