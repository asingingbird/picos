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
| Two-finger scroll on the trackpad over a zoomed-in image; then ⌘ + two-finger scroll | The scroll pans as in Preview (decided: DESIGN.md §6.1, item 5); with ⌘ it zooms around the pointer |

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

Measurements, recorded in a new macOS section of [p1.md](perf/p1.md) and in
DESIGN.md §8.1's macOS column; the commands are under "P1 features on
Windows" in p1.md, launched through `open -n -W --env …` as before:

1. The measurement run on `bench-fixtures-50`, twice (the second with the
   first run's profile, so thumbnails are cached).
2. The idle mode, twice: total and picos at rest, and the peak while
   thumbnails generate.
3. The browse mode, three times: the budget figure 15 s after the last
   image, now with 50 JPEGs and the filmstrip.

## P2 features (built 2026-12-08 on Windows)

Same setup and throwaway profile as above. Work on copies: Save replaces
the file it is given.

| Check | Expected | Record in |
|---|---|---|
| `E`, `R`, `H`; ⌘Z, ⇧⌘Z; `Esc`; `E` again | Edit mode opens beside the image; each turn and flip changes the image and adds a history line; undo and redo step through them; `Esc` leaves, and the history is still there on `E` | ROADMAP.md, P2, first item |
| `C` on a photo: drag a corner, an edge, and the frame with the trackpad; pick 16:9, then Portrait; drag the straighten slider; Return; then `C` again and `Esc` | The frame follows the pointer and keeps 9:16; the image turns live and always covers the frame; Return applies, and the size in the title bar is the one the panel showed; `C` again shows the same straightening and frame on the unstraightened image, and `Esc` leaves the history as it was | ROADMAP.md, P2, crop item |
| ⌥⌘I in the installed app (a debug build may open the Web Inspector instead) | The resize panel opens; 50 % gives half the size; `Esc` in a field cancels | ROADMAP.md, P2, resize item |
| ⇧⌘S → Export... | The macOS save panel offers `name-edited.jpg` in the photo's folder; after saving, the copy is in the filmstrip and opens in Preview as picos showed it | ROADMAP.md, P2, export item |
| An iPhone photo (EXIF orientation 6): `E`, `R`, ⌘S, Replace; open it in Preview | Preview shows it turned once more, and `exiftool -Orientation` reads the new value; the file size barely changes (re-tagged, not re-encoded) | ROADMAP.md, P2, lossless item |
| A copy with Finder tags and a comment: Get Info and note the creation date; crop, ⌘S, Replace; Get Info again | The tags, the comment, and the creation date are the same as before; only the modification date and the size change | DESIGN.md §6.2, "Save semantics" |
| A copy with Locked ticked in Get Info: crop, ⌘S, Replace (a file that is only `chmod a-w` is replaced, since the rename needs only the folder to be writable) | A message that the file couldn't be replaced, not the generic "Couldn't save"; the file is unchanged | DESIGN.md §6.2, "Save semantics" |

## P3 features (built 2026-12-08 on Windows)

Same setup and throwaway profile. The `annotate` end-to-end launch already
compares the preview with the export in CI; these need a person.

| Check | Expected | Record in |
|---|---|---|
| A screenshot: `E`, `A`; with the trackpad, draw an arrow, a rectangle (⇧ for a square), a pen line, and a redaction; `V`, drag the arrow, then a corner of the rectangle; ⌘Z, ⇧⌘Z | Each shape follows the pointer; handles move ends and corners; undo and redo step through the drawing, not the document | ROADMAP.md, P3, first two items |
| `T`, click, type `Hello` then 你好 with the Pinyin input method, pressing Esc once while a candidate list is open, then Esc again; Return in the panel | The first Esc closes the candidates and keeps the text box; the second ends typing. The preview shows 你好 in PingFang SC; after Apply the viewer shows the same face, and Hello stays in Inter | DESIGN.md §6.4, "One drawing, two renderers" |
| Apply, ⇧⌘S → Export... as PNG; open the copy in Preview | Preview shows what the tool showed, and the redacted area holds none of the original | ROADMAP.md, P3, exit criteria |

## P4 features (built 2026-12-08 on Windows)

Same setup and throwaway profile. Screenshots are saved in the profile's
`screenshots` folder when `PICOS_PROFILE_DIR` is set, else in
`~/Pictures/Screenshots`.

| Check | Expected | Record in |
|---|---|---|
| ⌘K → "Take Screenshot" the first time, before picos has Screen Recording | macOS asks for the permission; picos says it needs Screen Recording and captures nothing. After allowing it in System Settings and reopening picos, the overlay appears | ROADMAP.md, P4, first item; DESIGN.md §6.5, "Permissions" |
| With a second display at another scale (the Retina panel and an external 1× screen): take a screenshot and drag an area on each display; then click a window | Each overlay lies exactly over its display and shows the frozen screen without picos; the saved PNG has the display's own pixels (twice the points on Retina) and opens in the annotate tool; clicking a window keeps exactly that window | ROADMAP.md, P4, overlay item; DESIGN.md §6.5, "Coordinates" |
| A QR code shown in Preview: ⌘K → "Scan QR Code on Screen", drag around it | The overlay's hint asks for a code; picos comes back with the results sheet listing it; no new file in the screenshots folder | ROADMAP.md, P4, QR item |
| ⇧⌃⌘4 over a code (a screenshot to the clipboard), then ⌘K → "Scan QR Code on Clipboard"; Copy; Open Link | The code is listed; Copy puts its text on the clipboard; Open Link opens the address in the default browser | ROADMAP.md, P4, QR item |
| ⌘K → "Create QR Code…": Wi-Fi with a password, Export PNG; point the iPhone camera at the file on screen | The iPhone offers to join that network | ROADMAP.md, P4, QR item |
| ⌘K → "Stitch Images…" in a folder of iPhone photos (Display P3): add three, Same Height, Export as PNG and as JPEG; open both in Preview | The copies look like the preview and keep the photos' colors (the same profile is kept when every input has it) | ROADMAP.md, P4, stitch item; DESIGN.md §6.7, "Output" |
| ⌘K → "Pin to Screen" on a photo; drag the pin; scroll over it with the trackpad; ⌘ + scroll; right-click → Opacity → 40 %; right-click → Click Through, then click a window behind the pin; ⌘K → "Make Pins Clickable"; close picos with a pin open | The pin floats above other apps, also over a full-screen app's Space if macOS allows it (record which); it follows the drag; zooms around the fingers; fades, and with 40 % the windows behind show through (WKWebView transparency is the open question); with click-through the click reaches the window behind; Make Pins Clickable makes it draggable again; quitting closes the pin | ROADMAP.md, P4, pin item; DESIGN.md §6.5, "Pin" |

## P5 features (built 2026-12-08 on Windows)

Same setup and throwaway profile; the download goes to the profile's
`data/models` folder. OCR needs macOS 14 on Apple Silicon (DESIGN.md §6.8).

| Check | Expected | Record in |
|---|---|---|
| The Apple Silicon build: ⌘K → "Recognize Text" (or ⇧⌘T) on a screenshot with English and Chinese text, then on a photo of a tilted page | A sheet asks before downloading 69.6 MB from ModelScope; Download shows progress; a soft light sweeps down the image while OCR reads (WKWebView animates it smoothly), then each line gets a thin rounded outline along its slant, top to bottom, off the text. With System Settings → Accessibility → Display → Reduce motion on, nothing sweeps and the outlines appear at once. ONNX Runtime 1.31.0 (`libonnxruntime.1.31.0.dylib`) loads without a Gatekeeper or library-validation prompt; record what macOS says if it refuses | ROADMAP.md, P5, OCR item; DESIGN.md §6.8, "Runtime"; §6.9, "Output" |
| With the layer on: drag across two tilted lines with the trackpad, ⌘C; paste into TextEdit. Then Copy All; hover a block and press its copy button. Zoom with a pinch and turn with `R` | The selection highlights along the slant as it is dragged and pastes as those lines, one per line; Copy All and the block's button paste every line, blocks a blank line apart; the outlines and the text stay on the lines while zooming and turning; Esc hides them | ROADMAP.md, P5, OCR item; DESIGN.md §6.9, "Output" |
| With the layer on: drag the bar by its label to the bottom corner, past the edge; Show Text, select a line in it, ⌘C; recognize another image | The bar follows the pointer and stops at the canvas edge; the text panel lists every block, a blank line apart, and the line pastes into TextEdit; the next image's bar opens where it was left, with the text showing | DESIGN.md §6.9, "Output" |
| Two-finger click (or Control-click) on the image, on selected OCR text, in OCR's text panel, on the title bar, and in the ⌘K search field, from the release build | Nothing opens anywhere ("Reload" and "Inspect Element" never show), except in the search field, which keeps WKWebView's Cut, Copy, Paste | DESIGN.md §7.2 |
| ⌘, → General → Text recognition → Delete; quit picos; open it again; `ls <profile>/data/models` | Before quitting, only `runtime/` and `.remove-runtime` are left; after reopening, the folder is empty | DESIGN.md §6.8, "Model manager" |
| The Intel build (x86_64, it runs under Rosetta here): ⌘K, the ⋯ menu, ⌘, → General and Shortcuts | No "Recognize Text" or "Upscale with AI…" anywhere, and no Text recognition or AI upscale rows | DESIGN.md §6.8, "Runtime" |
| Two 24 MP photos of a folder: ⌘K → "Compare…"; in each mode pinch on the trackpad over the images, two-finger scroll, ⌘ + two-finger scroll, then drag the swipe divider with the trackpad; Done | Both images zoom together around the fingers (WebKit's gesture events) and pan together, smoothly in WKWebView, with the full-resolution originals swapped in past the display size; the divider follows the fingers and never pans the images; Done shows the viewer exactly as before | DESIGN.md §6.10, "Compare" |
| A JPEG with a location and a Finder tag (from an iPhone set to Camera → Formats → Most Compatible, or `exiftool -GPSLatitude=31.2304 -GPSLatitudeRef=N -GPSLongitude=121.4737 -GPSLongitudeRef=E photo.jpg`; tag it red in Finder): ⌘K → "Remove Metadata…"; Save Copy…; then, on another copy, Remove from Original | The sheet lists the location first, highlighted, and the camera; the save panel offers `photo-clean.jpg` beside the photo. For both results Preview's Inspector (⌘I) has no GPS tab and Finder's Get Info → More Info shows no device; the colors match the original (Display P3 kept). After Remove from Original, `xattr -l` lists the same names as before (the red tag is still there) and Get Info's Created date is unchanged; picos's info panel no longer shows Camera. For an iPhone photo with HDR, record that the copy shows as standard dynamic range (its gain map, after the image, is removed) | DESIGN.md §6.10, "Remove Metadata" |
| A 24 MP photo: ⌥⌘C; drag each slider quickly from end to end with the trackpad, double-click one, then Return; ⌥⌘C again, Esc; ⇧⌘S → JPEG, and open the copy in Preview beside picos's window | The image follows each slider without stalls in WKWebView (each preview replaces the last, and none lag behind once the slider stops); double-clicking puts a slider back at 0; Return adds "Adjust …" to the history, and ⌥⌘C again shows the same settings; the copy in Preview looks like picos's preview (the same brightness, warmth, and saturation), with a Display P3 photo's colors kept | DESIGN.md §6.10, "Light adjustments" |
| A folder with three photos, one shot in portrait on an iPhone (stored sideways, EXIF orientation 6), and a PNG screenshot with transparent corners: ⌘K → "Make PDF…"; Add Images from This Folder → Add All; drag a row's grip with the trackpad to another place; US Letter, Automatic, Medium; Export…; then Show in Finder in the toast; open the PDF in Preview | The save panel offers `<first image's name>.pdf` beside it; the grip drag moves the row in WKWebView, a line showing where it lands; Show in Finder selects the PDF. Preview shows one page per image in the sheet's order, each image centered inside a 10 mm margin, the portrait photo upright on a portrait page, the wide ones on landscape pages, the screenshot's transparent corners white, and a Display P3 photo's colors as picos shows them; the Inspector (⌘I) gives each page as 8.50 × 11.00 in (11.00 × 8.50 for landscape) | DESIGN.md §6.10, "Image→PDF" |
| A folder with `IMG_1.jpg` and `img_2.png` (Display P3 photos) and a subfolder `out` holding a file `img_1.JPG`: ⌘K → "Batch Convert…"; JPEG, Long Edge 1600; name `img_{n}`; Choose… → `out`; Convert; Keep Both; then Show in Finder | Choose… opens the macOS folder panel and Save To shows `out`; the first row is marked Exists before Convert (the default APFS volume is case-insensitive, so `img_1.jpg` is `img_1.JPG`), and Convert asks once; Keep Both writes `img_1 (1).jpg` beside the untouched `img_1.JPG`, and `img_2.jpg`; Show in Finder opens `out` with the first result selected; the copies keep their colors in Preview | DESIGN.md §6.10, "Batch" |
| The same on a case-sensitive APFS volume (Disk Utility → Add APFS Volume → APFS (Case-sensitive)) | The first row is still marked Exists (picos compares names without case on every macOS volume): one extra question, nothing overwritten | DESIGN.md §6.10, "Batch" |
| The Apple Silicon build on macOS 14 or later, with a fresh profile: open a 1 MP photo (about 1224 × 816); ⌘K → "Upscale with AI…"; Fast, 4×, Start; save beside the photo; then the same with Quality at 2× | The sheet shows the new size and that the first time downloads 50.0 MB (the fast model and the 45.2 MB runtime; Quality then 67.1 MB); the macOS save panel offers `<name>-4x.png`; the bar moves through the download, then the upscale; the result opens in picos with a toast. Record the time each took and whether Console shows Core ML compiling the model: picos tries Core ML first (MLProgram, all compute units) and runs on the CPU when Core ML refuses it, which picos does not report on screen | DESIGN.md §6.8, "Execution"; [perf/p5.md](perf/p5.md), "AI upscale" |
| The same, with Activity Monitor's CPU and GPU history open (Window → GPU History); then Quality 4× on a 4 MP photo and Cancel halfway | Record whether the GPU or the Neural Engine is busy while it runs (Core ML) or only the CPU cores, the times, and Activity Monitor's peak memory for picos; Cancel stops within a second and no `<name>-4x.png` appears in Finder | DESIGN.md §6.8, "Execution"; [perf/p5.md](perf/p5.md), "AI upscale" |
| ⌘, → General: the two AI upscale rows; Delete the fast model while Text recognition is not downloaded; quit; reopen; `ls <profile>/data/models` | Each row shows its size and Download or Delete; after Delete and a restart `upscale/realesr-general-x4v3` is gone, and the runtime with it once neither OCR nor the other model is on disk | DESIGN.md §6.8, "Model manager" |
| A Retina Mac, a Display P3 photo with saturated reds open: `Shift+I`; move over the photo, then click; press → twice and Return; Esc. Then ⌘K → "Pick Color from Screen" with Digital Color Meter open beside it (Display in sRGB) over a flat-colored window; click inside it | The crosshair and the loupe follow the pointer smoothly in WKWebView, the loupe's pixels sharp and turned as the view is; the card shows the picked values, close to what Digital Color Meter shows in sRGB for the same spot of picos's window (saturated P3 reds clip to sRGB). On screen, the overlays show the frozen frame undimmed with the loupe at the pointer, each loupe cell one physical pixel (two per point); the pick lands on the pixel under the pointer, matching Digital Color Meter's sRGB reading of that pixel within a level or two (record the difference: picos takes the capture as sRGB), the main window comes back with the card, and no screenshot file appears | DESIGN.md §6.10, "Eyedropper and palette" |
| A 24 MP Display P3 photo: `W`; type `© 2026 Ada 水印` in the field (with the Pinyin input method for 水印), Bold, the custom color (pick a red in the macOS color panel), Shadow on; drag Opacity and Size quickly with the trackpad; Tiled, drag Angle; Return; `W` again and change the text; Return; ⇧⌘S → PNG, and open the copy in Preview beside picos at the same zoom | Letters typed in the field never trigger picos's keys (`W`, `E`, `R`, Space) and the input method's candidates land in the field; the color panel opens and its color reaches the preview; the preview follows the sliders without stalls in WKWebView; 水印 is drawn in PingFang SC (or Hiragino Sans GB), bold, next to Inter, in the preview and in the copy alike, since Rust draws both; the copy in Preview matches picos's preview mark for mark, the photo's colors kept; the second `W` shows the first watermark's settings and the history holds one "Watermark …" step | DESIGN.md §6.10, "Watermark" |
| `W` → Image → Choose Image…: pick a PNG logo with a transparent background from another folder; Tiled; Return; then move the logo to the Trash and ⇧⌘S | The macOS open panel lists images only and opens over picos; the logo shows tiled with its transparency kept; the export still holds the logo after it was trashed (picos keeps the pixels it read) | DESIGN.md §6.10, "Watermark" |
| A folder with a `.jxl` (one from `cjxl` with a Display P3 profile, one HDR), a CR3 or NEF from a recent camera shot in portrait, and an iPhone DNG (ProRAW): open the folder; I; the filmstrip; then Finder → Get Info on each → Open With | Each opens with its kind in the info panel ("JPEG XL", "Canon CR3 (preview)"); the portrait RAW shows upright (orientation from the RAW's own EXIF); the P3 JPEG XL keeps its saturated colors as in Preview; the HDR one is tone-mapped, not clipped; ProRAW shows its preview or the "no preview" message (record which); thumbnails show in the filmstrip; Open With lists picos for `.jxl` and the RAW extensions without making it the default | DESIGN.md §6.1, format table |
| A folder of iPhone photos (Camera → Formats → High Efficiency): one shot in landscape, one in portrait, one Portrait-mode photo, one Live Photo's HEIC, and one with a transparent background exported from Photos as HEIC; open the folder; I; the filmstrip; then Finder → Get Info on a `.heic` → Open With | Each opens upright, turned once, not twice (ImageIO's reported orientation applied by picos; the container's `irot` read by picos agrees); the info panel says "HEIF image", 8 bits, and "Display P3" as the profile; saturated reds and greens match Preview side by side; thumbnails show upright in the filmstrip; Open With lists picos for `.heic` and `.heif` without making it the default. Record the size picos shows against Preview's (the `clap` crop) | DESIGN.md §6.1, format table (HEIC row) |
| The same portrait HEIC: ⇧⌘S → JPEG with metadata kept; open the copy in Preview and `mdls -name kMDItemOrientation` it; Remove Metadata on the HEIC | The copy shows upright in Preview with EXIF orientation 1 and the camera's date and lens in Preview's inspector; Remove Metadata says it cannot rewrite HEIF | DESIGN.md §6.1, format table (HEIC row) |

## P6 (built 2026-12-09 on Windows)

These use the published releases [v0.1.1](https://github.com/asingingbird/picos/releases/tag/v0.1.1)
and [v0.1.2](https://github.com/asingingbird/picos/releases/tag/v0.1.2), both published 2026-12-10.
Download the DMGs with Safari, so they carry the quarantine mark a user's
download has.

| Check | Expected | Record in |
|---|---|---|
| `codesign -dv --verbose=2 /Volumes/picos/picos.app` and `codesign --verify --deep --strict /Volumes/picos/picos.app` on each mounted DMG (`aarch64` and `x64`) | `Signature=adhoc`, sealed resources listed, no `runtime` flag; the verify passes ("valid on disk") | DESIGN.md §10.4, "Code signing" |
| Drag picos to Applications from the Safari-downloaded `aarch64` DMG and open it; then System Settings → Privacy & Security | macOS says it could not verify picos (not that it is damaged) and offers Done; Privacy & Security shows Open Anyway; after it and the password, picos opens, and opens again later without asking. Record the dialogs' exact wording | DESIGN.md §10.4, "Code signing" (remove its **[to verify]**); README.md, "Installing" |
| The same on an Intel Mac, or the `x64` DMG under Rosetta | The same dialogs and Open Anyway | DESIGN.md §10.4 |
| In the opened release build on Apple Silicon: ⌘K → "Recognize Text" on a screenshot, downloading ONNX Runtime | ONNX Runtime loads and the text is read: the hardened runtime is off, so library validation does not refuse it | DESIGN.md §10.4, "Code signing" |
| Annotate (`A`): draw an arrow, click the color wheel after the presets, drag in the picker's area and its hue bar, type `0a8` in the hex field and Return; Esc; ⌘Z. Then the wheel in Stitch Images… and Add Watermark, and the two wells in Create QR Code… | The picker opens beside the wheel in both themes, the arrow follows it as it moves, `0a8` becomes `00AA88`; Esc closes only the picker; one ⌘Z puts the arrow's color back; in the sheets the picker sits above the sheet and clicking in it leaves the sheet open; colors picked show under Recent | DESIGN.md §7.4, "Colors" |
| With an image open, the title bar at the default size, then the window dragged down to its narrowest; then Settings → Appearance → Title Bar: turn Full Screen on and Move to Trash off | Scan QR Code and Recognize Text follow the screenshot button (on Apple Silicon with macOS 14 or later; Recognize Text is absent on an Intel Mac), Copy Image and Move to Trash come before the search button; narrowing hides them, the last first, and none overlaps the traffic lights or the title; the switches change the bar at once and survive a relaunch | DESIGN.md §7.2, "Optional buttons" |

## About sheet (P6, built 2026-12-09 on Windows)

Any build from `main` (`make run`), with a throwaway profile. The menu
item's code was only type-checked for `aarch64-apple-darwin` on Windows.

| Check | Expected | Record in |
|---|---|---|
| The menu bar: picos ▸ About picos; Esc; then ⌘K → "About picos" and the ⋯ menu → About picos | All three open picos's About sheet (the icon, "picos", "Version" and the version built, "Licensed under MIT OR Apache-2.0", "© 2026 The picos contributors"), never the standard About panel; the rest of the menu bar (Hide, Quit, Edit, Window) works as before | DESIGN.md §10.5, "About sheet" (remove its **[to verify on a Mac]**) |
| picos ▸ About picos while picos's window is minimized to the Dock | Record whether the window comes back with the sheet or the sheet waits in the minimized window (picos does not unminimize it) | DESIGN.md §10.5, "About sheet" |
| Third-Party Notices: type `inter`; Tab to the list, ↓ ↑ Home End; Tab to the license text, ↓ and Page Down; drag across a few lines and ⌘C; then Settings → Appearance at 90 % and 130 %, light and dark | In WKWebView the focus rings show on the list row and on the text pane, the arrows move through the list, the keyboard scrolls the text pane (WebKit makes scroll areas no tab stops of its own, so the pane has a tabindex), the copied lines paste into TextEdit, and the text stays readable at both scales | DESIGN.md §10.5, "About sheet" |
| The About sheet on Apple Silicon with macOS 14 or later, then on the Intel build | The note about ONNX Runtime and the models shows on Apple Silicon only, where OCR and AI upscale are offered | DESIGN.md §10.5, "About sheet" |
| "Source Code on GitHub" | Safari (or the default browser) opens github.com/asingingbird/picos | DESIGN.md §10.5, "About sheet" |

## Accessibility (P6, built 2026-12-10 on Windows)

Any build from `main` (`make run`), with a throwaway profile and a folder
of a few JPEGs. Windows checked the contrast, focus, names, and scaling in
WebView2 (DESIGN.md §7.6); these need WKWebView, VoiceOver, and macOS's
own settings.

| Check | Expected | Record in |
|---|---|---|
| VoiceOver on (⌘F5). Tab from the title bar through the HUD and the filmstrip (VO+→ inside it); ⌘K, type `crop`, ↓; ⌘, → Shortcuts, Tab to Rotate Right's keys; Esc; Delete on an image, then Esc | VoiceOver reads each title-bar and HUD button by its name ("Open Image", "Zoom In"), the filmstrip as a list with the selected image, the palette's highlighted action, "Rotate Right R, button" with the hint "Click a shortcut, then press the new keys. Esc cancels.", and the trash alert's title, text, and buttons; nothing is read as "button" alone | DESIGN.md §7.6 (remove "Screen readers … were not run" for VoiceOver) |
| VoiceOver: Settings → Appearance, VO+→ through Theme, Accent color, and Interface size; open the Batch sheet and move to a check box and a switch | The segmented controls read as radio buttons with the chosen one marked, the switch and check box read their label and state, and the toast after ⌘⇧C is announced once | DESIGN.md §7.6 |
| System Settings → Accessibility → Display → Reduce motion on, picos running: open a sheet, ⌘K, a toast (S starts a slideshow), full screen and the pointer at the top edge; then Reduce motion off | With it on, sheets, the palette, the title bar, and toasts fade without sliding, and the change applies without restarting picos; with it off they slide again | DESIGN.md §7.6, §7.3 "Motion" |
| System Settings → Accessibility → Display → Increase contrast on; then the Purple and Yellow accents (Settings → Appearance) in light and dark | Record how WKWebView draws the focus ring and the hairlines (picos does not follow Increase contrast); with Yellow the buttons' text is black and readable, and links and the focus ring are a darker gold | DESIGN.md §7.6 |
| Keyboard navigation (System Settings → Keyboard → Keyboard navigation) on, then off: Tab through a sheet | With it on, Tab reaches every button and field with the ring showing; with it off, record what Tab skips (WebKit may tab only to fields then **[to verify]**) | DESIGN.md §7.6 |

## Updater (P6, built 2026-12-10 on Windows)

The test pair: v0.1.1 and v0.1.2, both published from `release.yml` and
signed with the updater key. Every signature in both releases' `latest.json`
was checked on Windows against the downloaded bundles with the app's public
key (and a one-bit change fails each one), and on Windows the installed
0.1.1 updated itself to 0.1.2 through GitHub (DESIGN.md §10.4). Install
**0.1.1** from its DMG and open it once (Open Anyway); 0.1.2 is the newest
release, so 0.1.1 offers it at launch.

Use a throwaway profile with update checks on, so nothing lands in the
real one:

```sh
P="$(mktemp -d)"; mkdir -p "$P/config"
printf '{"version":1,"updateChecks":true}' > "$P/config/settings.json"
open -n --env PICOS_PROFILE_DIR="$P" /Applications/picos.app
```

| Check | Expected | Record in |
|---|---|---|
| Launch 0.1.1, wait for the toast (about 4 s), click Update, then Install Update | The sheet shows the download's progress (about 11 MB), then "Installing…"; picos closes and opens again as 0.1.2 (⌘K → About picos says 0.1.2). Record whether macOS asks for Open Anyway again for the replaced, ad hoc signed app, and whether any "might be able to collect detailed information" screen-capture prompt appears afterwards on the first screenshot | DESIGN.md §10.4, "Updates" (remove the Mac from its **[to verify on a Mac and on Linux]**) |
| The same with the `x64` DMG on an Intel Mac, or under Rosetta | The same, ending as 0.1.2 | DESIGN.md §10.4, "Updates" |
| In the updated 0.1.2: ⌘K → "Check for Updates…"; then the same with Wi-Fi off | "picos is up to date."; with Wi-Fi off, "Couldn't reach GitHub to check for updates." | DESIGN.md §8.3 |
| 0.1.1 in `/Applications` owned by root, dragged there by an administrator, run as a standard user: update as above | macOS asks for an administrator's password (`osascript … with administrator privileges`); after it the update installs; Cancel shows "picos isn't allowed to replace itself. Download the update from the release page instead." | DESIGN.md §10.4, "Updates" |
| A build from `make run` while 0.1.2 is published: ⌘K → "Check for Updates…" | The toast offers View, which opens the release page; picos does not offer to install | DESIGN.md §10.4, "Updates" |

## Not for this Mac

- picos on **macOS 11**: needs a Mac running macOS 11 (this one runs 27.2,
  and Apple Silicon cannot run macOS 11 in a virtual machine). The same
  holds for checking that OCR is hidden on macOS 11 to 13 on Apple Silicon.
- Everything that needs Linux, the **R1 gate** first: see
  [linux-checks.md](linux-checks.md).
