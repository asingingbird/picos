# Checks waiting for Linux

Work that only Linux can confirm. CI runs `bun run check`, the unit tests,
and the end-to-end suite on Ubuntu 22.04 under Xvfb, so those are not
listed here; everything below needs a person, a real desktop session, or
real graphics hardware. When an item is done, delete it here; delete this
file when it is empty.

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
| **R1 gate:** the measurement run (commands in [p1.md](perf/p1.md#how-to-reproduce-1)), then zoom and pan a 24 MP JPEG by hand | 60 fps without dropped frames, as §8.1 asks. If not, stop: the UI framework is revisited before P1 closes | ROADMAP.md, P1, "Gate (R1)"; DESIGN.md §8.1 and §12 (R1) |
| The rest of the measurement run, the idle mode, and the browse mode (three runs, 50 JPEGs with the filmstrip) | Within the §8.1 budgets. Memory as in the P0 container: `Private_Clean + Private_Dirty` from `/proc/<pid>/smaps_rollup`, summed over picos and its descendants ([p0.md](perf/p0.md#how-to-reproduce)) | A new Linux section of [p1.md](perf/p1.md); DESIGN.md §8.1; ROADMAP.md, P1, "Keep memory" item |
| The caption buttons, on Wayland and on X11: minimize, maximize and restore, close; drag the title bar; double-click it; resize from an edge | Each works as in other GNOME apps | ROADMAP.md, P1, "custom caption buttons"; DESIGN.md §7.2 |
| Pinch on a physical touchpad over an image | Zooms smoothly around the fingers (DESIGN.md §6.1, item 5: WebKitGTK is "[to verify]") | ROADMAP.md, P1, "Zoom modes" item |

## Any Linux desktop

| Check | Expected | Record in |
|---|---|---|
| Install the `.deb` (Ubuntu) and the `.rpm` (Fedora); open a JPEG from Files with "Open With"; uninstall | picos is in the app menu and in Files' "Open With" for each of the eight formats, without becoming the default (`xdg-mime query default image/jpeg` is unchanged); the file opens at its place in the folder; uninstalling removes the menu entry and the associations | ROADMAP.md, P1, "File associations" item; DESIGN.md §10.4 |
| Run the AppImage on a distribution neither package serves, such as Arch | It starts and opens images (it runs the WebKitGTK it bundles) | DESIGN.md §8.1 (AppImage decision) |
| On a fresh Ubuntu 22.04 and 24.04 and a fresh Fedora: install the `.deb` / `.rpm`; `ldd /usr/bin/picos \| grep -E "pipewire\|gbm\|wayland"`; start picos | The package installs its declared dependency (`libgbm1`; `mesa-libgbm`), `ldd` finds every library screen capture links and lists no PipeWire (vendor/xcap/PICOS.md), and picos starts | `tauri.conf.json` `bundle.linux`; DESIGN.md §10.4 |
| A second `picos <file>` while one runs | The running window switches to the file; the second process exits | ROADMAP.md, P1, "File associations" item |
| `Delete` on a throwaway copy, Return in the confirmation | Nothing happens before Return; the file is in the Trash, and Files' Restore puts it back | ROADMAP.md, P1, "Copy image" item |
| `Ctrl+C`, paste into GIMP or LibreOffice; `Ctrl+Shift+C`, paste into a text editor | The same image; the file's path | ROADMAP.md, P1, "Copy image" item |
| Ctrl+K → "Show in Folder" | Files opens with the file selected | ROADMAP.md, P1, "Copy image" item |
| `F`, then `Esc`; `S` in a folder, `Space`, `Esc` | Full screen hides the title bar and the filmstrip and `Esc` leaves; the slideshow advances every 4 s, pauses, and stops | ROADMAP.md, P1, "Rotate and flip" item |
| Two-finger scroll on a touchpad over a zoomed-in image; then Ctrl + scroll | The scroll pans; with Ctrl it zooms around the pointer (DESIGN.md §6.1, item 5) | ROADMAP.md, P1, "Zoom modes" item |
| Switch the system between light and dark (Settings → Appearance) with picos's theme on System | picos follows | ROADMAP.md, P1, "Settings" item |
| A wide-gamut WebP and a wide-gamut JPEG larger than the window (for example a Display P3 photo, converted with `cwebp -metadata icc`), next to GNOME's Image Viewer, on a wide-gamut screen if there is one | The same colors in both, at fit and zoomed past 100 %; picos decodes the still WebP in Rust so that its profile applies (DESIGN.md §6.1, item 7) | ROADMAP.md, P1, "Color profiles" item |
| On copies: `E`, `R`, `Esc`; `C`, drag the handles, pick Square, drag the straighten slider, Return; `Ctrl+Alt+I`, 50 %, Return | Edit mode and the history work as on Windows; the crop frame and the live straighten keep up with the pointer in WebKitGTK (the dimming is one large `box-shadow`); the number fields show no spin buttons | ROADMAP.md, P2, first three items |
| `Ctrl+Shift+S` → Export... in the GTK save dialog; then again, typing a name without an extension | The dialog offers `name-edited.jpg` beside the original and lists the format's filter; the copy appears in the filmstrip. Without an extension, picos writes the name as typed (it adds none, so no other file is replaced unasked) | ROADMAP.md, P2, export item |
| A camera JPEG with EXIF orientation 6: `E`, `R`, `Ctrl+S`, Replace; open it in GNOME's Image Viewer and `exiftool -Orientation` | Shown turned once more; the tag holds the new value; the size barely changes | ROADMAP.md, P2, lossless item |
| Save over a copy on a USB stick (FAT or exFAT) | The file is replaced and no `.tmp` file is left beside it (the temporary file is renamed in the same folder) | ROADMAP.md, P2, atomic writes item |
| A copy with `chmod 664` and `setfattr -n user.xdg.tags -v test`: crop, `Ctrl+S`, Replace; `stat -c %a` and `getfattr -d` | Still `664`, and `user.xdg.tags` is still `test` | DESIGN.md §6.2, "Save semantics" |
| On a copy: `E`, `A`; draw with the pen and the highlighter quickly across the image, then a pixelate redaction over text; `T` and type with an input method (IBus or Fcitx) | The lines keep up with the pointer in WebKitGTK; the redaction appears as soon as the drag ends; text typed through the input method lands in the text box, and after Apply Chinese text is drawn in Noto Sans CJK SC when installed | ROADMAP.md, P3; DESIGN.md §6.4 |
| `Ctrl+K` → "Take Screenshot" on X11, then on Wayland (GNOME), with two monitors if there are | On X11 each monitor gets an overlay with the frozen screen, and clicking a window keeps it. On Wayland, record what happens: whether the desktop portal shows its own dialog first, and whether the overlays land on their monitors (DESIGN.md §6.5, "Wayland", "[to verify]"). The PNG lands in `~/Pictures/Screenshots` (or the profile's `screenshots` folder) and opens in the annotate tool | ROADMAP.md, P4, first two items; DESIGN.md §6.5 |
| `Ctrl+K` → "Scan QR Code on Screen" over a code in another window, on X11 and Wayland; then copy an image of a code in GNOME's Image Viewer and run "Scan QR Code on Clipboard" | Both list the code; nothing is saved by the screen scan; Open Link opens the default browser | ROADMAP.md, P4, QR item |
| `Ctrl+K` → "Stitch Images…" with three photos: change layout, spacing, and Same Height, then Export | The preview keeps up in WebKitGTK; the PNG matches it | ROADMAP.md, P4, stitch item |
| `Ctrl+K` → "Pin to Screen", on X11 and on Wayland: drag it, scroll over it, `Ctrl` + scroll, right-click → Opacity → 40 %, right-click → Click Through, then click what is behind; `Ctrl+K` → "Make Pins Clickable" | On X11 the pin stays above other windows, fades with the desktop showing through (needs a compositor), and lets clicks through. On Wayland, record whether it stays on top, where it opens (absolute placement is restricted), and whether click-through works | ROADMAP.md, P4, pin item; DESIGN.md §6.5, "Pin" |
| `Ctrl+Shift+T` on a screenshot with English and Chinese text and on a photo of a tilted page, from the `.deb` on Ubuntu 22.04 and the AppImage; then drag across two tilted lines, `Ctrl+C`, paste into a text editor; Copy All | The sheet asks before downloading 69.6 MB; afterwards `libonnxruntime.so.1.31.0` (Microsoft's build, glibc 2.28 or newer is assumed, not checked) loads; a light sweeps down the image while OCR reads (record whether WebKitGTK keeps it smooth), then each line is outlined along its slant; the drag selects in WebKitGTK and pastes those lines, one per line | ROADMAP.md, P5, OCR item; DESIGN.md §6.8, "Runtime"; §6.9, "Output" |
| Right-click on the image, on selected OCR text, in OCR's text panel, on the title bar, and in the `Ctrl+K` search field; with the OCR layer on, drag its bar and press Show Text | Nothing opens anywhere (Back, Forward, Stop, and Reload never show), except in the search field, which keeps WebKitGTK's edit menu. The bar drags in WebKitGTK and stops at the canvas edge; the text panel scrolls | DESIGN.md §6.9, "Output"; §7.2 |
| Settings → General → Text recognition → Delete; quit; start picos again; `ls ~/.local/share/io.github.asingingbird.picos/models` (or the profile's `data/models`) | Before quitting, only `runtime/` and `.remove-runtime` are left; after the restart, the folder is empty | DESIGN.md §6.8, "Model manager" |
| A 1 MP photo: `Ctrl+K` → "Upscale with AI…"; Fast, 4×, Start; then Quality, 2×; then Quality 4× on a 4 MP photo and Cancel halfway; then Settings → General's two AI upscale rows | The GTK save dialog offers `<name>-4x.png` beside the photo; the bar moves smoothly in WebKitGTK through the download and the upscale; the result opens with a toast; record each time beside the Windows numbers in [perf/p5.md](perf/p5.md) (CPU only: the Linux runtime has no GPU provider). Cancel stops within a second and leaves no file; each Settings row shows its size and Download or Delete | DESIGN.md §6.8, "Execution", "Model manager" |
| Two 24 MP JPEGs, then two TIFFs: `Ctrl+K` → "Compare…"; zoom past 100 % with `Ctrl` + scroll and a touchpad pinch, pan, and drag the swipe divider quickly; Onion Skin at 50 % | Both images zoom and pan together; record whether WebKitGTK keeps up while both layers move (the swipe clips one with `clip-path`, the onion skin blends it with `opacity`), whether the pinch arrives at all (DESIGN.md §6.1, item 5), and whether the TIFFs' tiles fill in on both sides | DESIGN.md §6.10, "Compare" |
| A JPEG with a location (`exiftool -GPSLatitude=31.2304 -GPSLatitudeRef=N -GPSLongitude=121.4737 -GPSLongitudeRef=E photo.jpg`), then `chmod 664` and `setfattr -n user.xdg.tags -v test`: `Ctrl+K` → "Remove Metadata…"; Save Copy…; then Remove from Original | The GTK save dialog offers `photo-clean.jpg` beside the photo; Files → Properties (the Image tab where it exists) and `exiftool -gps:all` show no location for either file; after Remove from Original `stat -c %a` is still `664`, `getfattr -d` still lists `user.xdg.tags`, and the info panel no longer shows Camera | DESIGN.md §6.10, "Remove Metadata" |
| A 24 MP JPEG: `Ctrl+Alt+C`; drag each slider quickly from end to end, with a mouse and with a touchpad; double-click one; Return; `Ctrl+Alt+C` again, `Esc`; `Ctrl+Shift+S` → JPEG, and open the copy in GNOME's Image Viewer beside picos | Record whether the image follows the sliders smoothly in WebKitGTK (each preview replaces the last, none lag once the slider stops) and whether `Ctrl+Alt+C` reaches picos on Wayland and X11 (a desktop shortcut may take it); double-clicking puts a slider back at 0; Return adds "Adjust …" to the history and `Ctrl+Alt+C` again shows the same settings; the copy looks like picos's preview | DESIGN.md §6.10, "Light adjustments" |
| A folder with three photos, one stored sideways (EXIF orientation 6, as phones shoot portrait), and a PNG with transparent corners: `Ctrl+K` → "Make PDF…"; Add All; drag a row's grip with a mouse and with a touchpad; A4, Automatic, Small; Export…; Show in Folder in the toast; open the PDF in Document Viewer (Evince) and File → Properties | The GTK save dialog offers `<first image's name>.pdf` beside it; the grip drag moves the row in WebKitGTK; Show in Folder opens the file manager with the PDF selected (record what happens without one that supports it). Evince shows one page per image in the sheet's order, the sideways photo upright on a portrait page, the wide ones on landscape pages, the transparent corners white; Properties gives the paper size as A4, 210 × 297 mm | DESIGN.md §6.10, "Image→PDF" |
| A folder with `A.jpg` and `b.png` and a subfolder `out` holding `a.jpg` and `A.jpg`: `Ctrl+K` → "Batch Convert…"; JPEG; name `{name}`; Choose… → `out`; Convert; Keep Both; Show in Folder. Then the same into an `out` on a USB stick (FAT or exFAT) holding only `a.jpg` | The GTK folder dialog opens and Save To shows `out`. On ext4 the first row is marked Exists because of `A.jpg` alone (Linux compares names with case), Keep Both writes `A (1).jpg`, and `b.jpg` is written; Show in Folder opens the file manager with the first result selected (record what happens without one that supports it). On the FAT stick the first row is marked Exists too (the file system itself finds `a.jpg` under `A.jpg`), and Keep Both writes `A (1).jpg`; no `.tmp` file is left in either folder | DESIGN.md §6.10, "Batch" |
| `Ctrl+K` → "Pick Color from Screen" on GNOME Wayland, then on X11, with a window of a known flat color (a GTK color chooser showing `#1E90FF`) on screen; click inside it; then once with a 200 % display scale | Record whether the portal's own dialog shows first on Wayland (§6.5) and whether the overlays cover each monitor; the loupe shows the frozen frame at the pointer, the click picks `#1E90FF` and the main window's card shows it; at 200 % each loupe cell is one physical pixel and the pick lands under the pointer; nothing is saved | DESIGN.md §6.10, "Eyedropper and palette" |
