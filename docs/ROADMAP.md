# picos — Roadmap

Companion to [DESIGN.md](DESIGN.md). Phases run in order; each one ends with
exit criteria that must hold on macOS, Windows, and Linux before the next
phase starts. Section references (§) point into DESIGN.md.

```mermaid
flowchart LR
  P0[P0 Foundation + stack spike] --> P1[P1 Viewer]
  P1 --> P2[P2 Basic edit]
  P2 --> P3[P3 Annotate]
  P3 --> P4[P4 Screenshot, QR, Stitch]
  P4 --> P5[P5 Extras]
  P5 --> P6[P6 Release 1.0]
```

## Rules that apply in every phase

- Image bytes travel only through the `picos://` protocol, never `invoke` (§5.4).
- Every feature lands with tests (§10.2) and with its strings in the message
  catalogs (§7.7).
- Every change passes `ci.yml` on all three operating systems.
- Any measurement that changes a budget in §8.1 is recorded in `docs/perf/`.

## P0 — Foundation and stack spike

**Goal:** a repository that builds and releases on all three OSes from GitHub
Actions, plus measurements that confirm the stack before features are built
on it.

- [x] Add `LICENSE-MITNC` and `LICENSE-APACHE` (MITNC-1.1 OR Apache-2.0) and a real
      `README.md`.
- [x] Cargo workspace with `picos-core` and the app crate;
      `rust-toolchain.toml`. `picos-capture` and `picos-ai` are created in
      P4 and P5, when they have code.
- [x] `app/`: Tauri 2.13 + Svelte 5 + Vite + TypeScript, managed with Bun;
      scripts `dev`, `check`, `test`, `build` (§10.1).
- [x] Settle tooling questions (R8, §3): hand-written IPC types instead of
      `tauri-specta`; TypeScript pinned to 6.0; macOS 11 is above Tauri's
      10.13 floor.
- [x] Design-system base: `tokens.css`, Inter, Lucide, Button, IconButton,
      Tooltip; light and dark themes follow the OS (§7.3–7.4).
- [ ] Window chrome: macOS overlay title bar (run on macOS 27.2: dragging,
      double-click to zoom, and the traffic lights work; the lights are
      centered on the bar, and full screen drops their inset); the native
      title bar and caption buttons on Windows, whose maximize button shows
      Snap Layouts (§7.2); custom caption buttons on Linux. Opening a file
      by dragging it from Explorer works on Windows ([p0.md](perf/p0.md)).
- [x] Viewer spike: `picos://` async protocol with opaque IDs; open by dialog
      and drag and drop; display rendition, then full resolution; zoom and pan
      with CSS transforms; next and previous in the folder (§6.1).
- [ ] Measure and record in `docs/perf/p0.md` — done on Windows and macOS,
      with a Linux data point from a container on the Mac (software
      rendering); the native Linux machine remains. macOS first missed cold
      start (3.2 s) and both one-image memory targets; both causes are fixed
      (324 ms; picos 28 MB, 269–272 MB in total). The measurements:
  - intermediate transport for Rust-decoded formats (raw RGBA versus fast PNG);
  - the image size above which tiles are needed, per webview (moved to P1:
    24 MP needs none);
  - zoom and pan frame rate, cold start, memory, installer size (§8.1);
  - whether each webview applies embedded ICC profiles and decodes AVIF (§6.1).
- [x] `ci.yml` (check, test, debug build on `ubuntu-22.04`, `windows-latest`,
      `macos-latest`) and `release.yml` (`tauri-action@v1`, draft release):
      `ci.yml` passed on all three OSes on its first run (2026-12-07, commit
      `c43af83`) and again on `24918d4`; on `0c9a002` between them its macOS
      job never got a runner. Tag
      `v0.1.0` ran `release.yml` (2026-12-07): all four builds passed and
      the draft release has installers for every platform.

**Exit criteria**

- `ci.yml` is green on all three OSes, and a test tag produces a draft
  GitHub Release with unsigned installers for macOS (Apple Silicon and Intel),
  Windows, and Linux.
- `docs/perf/p0.md` contains the measurements, and §8.1 is confirmed or
  revised with numbers.
- **Gate (R1):** zoom and pan are smooth on the Linux NVIDIA machine without
  WebGL. If not, stop and revisit the UI framework before P1.

**Closed on 2026-12-07, with exceptions.** Every exit criterion holds on
Windows and macOS. Three checks need hardware that was not at hand, and P1
started without them by decision: the R1 gate, picos on macOS 11, and the
custom caption buttons on a real Linux desktop. They are carried into P1
below. If the gate fails, the Svelte UI built in P1 may have to be redone in
another framework (R1); the Rust core carries over unchanged.

## P1 — Viewer (§4, §6.1)

Carried over from P0:

- [ ] **Gate (R1):** zoom and pan are smooth in WebKitGTK on a Linux
      machine with NVIDIA's driver, without WebGL. On an RTX 4090 with
      driver 580.196.07, with the variables picos now sets at launch on
      Linux, `WEBKIT_DISABLE_DMABUF_RENDERER=1` among them when NVIDIA's
      driver is loaded, pan and zoom held 62.2–62.7 fps in the
      measurement run, with one frame dropped in one zoom run, and cold
      start took 382–393 ms against 500 **[verified on Ubuntu 24.04, X11,
      2026-12-11, n = 3]**
      ([p1.md](perf/p1.md#with-picoss-launch-settings-2026-12-11-evening)).
      At `56024f4`, without them, WebKitGTK's DMABUF renderer held pan and
      zoom to 30.7–32.2 fps with 79–84 frames dropped per run, and cold
      start took 1,053–1,489 ms. Zoom and pan by hand were not timed, as a
      screen recording could not count the frames, and Wayland was not
      run.
- [ ] picos runs on macOS 11.
- [ ] The custom caption buttons work on a real Linux desktop (X11 and
      Wayland). On X11 minimize, maximize and restore, close, dragging
      and double-clicking the title bar, and resizing from an edge and a
      corner work as in other GNOME apps **[verified on Ubuntu 24.04,
      X11, 2026-12-11]**; Wayland was not run.

Checks of P1 work that only a Mac can run are listed in
[macos-checks.md](macos-checks.md), and those that need Linux in
[linux-checks.md](linux-checks.md).

Viewer:

- [ ] File associations, "Open with", command-line arguments, single instance.
      Built: a file or folder from the command line or a second launch
      (the second process hands over and exits), macOS "Opened" events,
      and associations for the formats in `tauri.conf.json` (eight since
      AVIF joined in P1). Checked on Windows from the command line, and on
      macOS 27.2: Finder's Open
      With lists picos for all seven formats without making it the default,
      opens the file at its place in the folder whether or not picos runs
      (a running picos switches its one window), and a folder, a file from
      the command line, a second launch that hands over, and an empty
      folder all behave as designed ([p1.md](perf/p1.md)). The Windows NSIS
      installer was run on the development PC (per user, silent): "Open
      with" lists picos for all 12 extensions while the default apps and
      each extension's class stay as they were; a file opened through the
      registered command shows, and a second launch hands over to the
      running picos; uninstalling, also after a reinstall over the first
      install, leaves every extension's registry key byte-identical to
      before. That took installer hooks (DESIGN.md §10.4): the first run
      without them made picos the class of every extension, and
      uninstalling left backup values and empty classes behind. The MSI
      was run there too (per machine, silent): Tauri's template made picos
      the machine-wide class of every extension, and uninstalling deleted
      the extensions' keys under `HKLM\Software\Classes` (restored from an
      export). With picos's own template (DESIGN.md §10.4), "Open with"
      lists picos for all 12 extensions, the classes and defaults stay,
      a file opened with the registered command shows, a second launch
      hands over, and uninstalling leaves all 24 extension keys
      byte-identical to before. On Ubuntu 24.04 the published 0.1.1
      `.deb` registered picos for all twelve types, and the types other
      apps open kept their defaults; Files' Open With opened a `.jxl` in
      picos at its place in the folder, a second `picos <file>` switched
      the running window and exited, and uninstalling removed the
      `.desktop` file and the associations **[verified on Ubuntu 24.04,
      X11, 2026-12-11]**. While installed it did take the types nothing
      else claimed: picos became the handler of CR3, NEF, and ARW, and
      `xdg-mime`'s implicit pick for AVIF, which had no explicit default,
      moved from Firefox to picos; the `.rpm` on a Fedora desktop was not
      run.
- [x] Folder navigation with ±2 prefetch and cancellation of stale decodes;
      first and last in the folder with `Home` / `End`
      ([p1.md](perf/p1.md)).
- [x] Zoom modes (fit, fill, 1:1), pinch, Ctrl + wheel around the cursor,
      inertia. Checked in Chromium with the IPC faked: fill and fit, a
      fling that glides and one that does not under reduced motion, a
      two-finger touch pinch, and a synthesized WebKit gesture. Checked on
      macOS 27.2 with events posted through the system's event tap: the
      same, plus a pinch through WebKit's gesture events
      ([p1.md](perf/p1.md)). A pinch on a physical trackpad, on macOS and
      on Linux, is still to check. Decided afterwards: the wheel and a
      two-finger scroll pan, and Ctrl or ⌘ + wheel zooms; unit tests and an
      end-to-end test with synthesized wheel events cover it. On Linux,
      with a mouse, the wheel pans and Ctrl + wheel zooms around the
      pointer **[verified on Ubuntu 24.04, X11, 2026-12-11]**; a
      touchpad's pinch and two-finger scroll were not run, as there was
      no touchpad.
- [x] Rotate and flip the view; full screen; slideshow (§6.1, items 9–10).
      Unit tests for the orientation geometry (all eight orientations), the
      tiles under a turned view, and the slideshow timer; the end-to-end
      suite turns, mirrors, and moves on to an upright next image on
      Windows. Full screen and the slideshow were checked by hand only in
      Chromium with the IPC faked; on macOS 27.2 (2026-12-10) full screen,
      the green button, and the slideshow (4 s, Space pauses, Esc) work.
      Leaving full screen left keyboard focus off the page until a click,
      and macOS's menu bar covered the title bar's buttons; picos now
      gives the page the keyboard back, and on macOS the bar also comes in
      from below (DESIGN.md §7.2, §7.6). On Linux `F` hides the title bar
      and the filmstrip and Esc leaves, and `S` starts the slideshow,
      Space pauses it, and Esc stops it and leaves full screen **[verified
      on Ubuntu 24.04, X11, 2026-12-11]**. At `56024f4` a click on a
      filmstrip cell kept the keyboard in the filmstrip, where
      `App.svelte`'s `ownsKeys` ignored every shortcut, Ctrl+K included,
      until the image was clicked, on every system; the filmstrip now
      passes on every key it does not handle itself (←, →, Home, End),
      and after a click on a cell Ctrl+K opened the palette **[verified
      on Ubuntu 24.04, X11, 2026-12-11]**.
- [x] Filmstrip backed by the disk thumbnail cache (§5.7, §6.1 item 11).
      Thumbnails: 0.66 s cold and 2–9 ms warm for 20 of the 24 MP JPEGs
      ([p1.md](perf/p1.md)); a folder of 5,000 entries mounts at most 30
      cells (Chromium, IPC faked); the end-to-end suite loads them and
      selects by click on Windows.
- [x] Info panel: dimensions, file size, EXIF, color profile (§6.1,
      item 12). EXIF, ICC names, CMYK, and frame counts were checked against
      ImageMagick on real files; the end-to-end suite reads a generated
      EXIF JPEG's model and exposure on Windows.
- [x] Animated GIF and WebP; TIFF and AVIF through Rust (§6.1, item 2).
      Frame detection matched ImageMagick on real GIF and WebP files; the
      end-to-end suite plays a GIF larger than the window and opens an
      AVIF on Windows. AVIF grids and sequences are not supported.
- [x] Color profiles survive every copy Rust encodes (§6.1, item 7):
      display renditions, the full image, tiles, and thumbnails embed the
      file's RGB profile, and on Linux a still WebP with a profile is
      decoded in Rust, since WebKitGTK ignores WebP profiles. Unit tests
      cover the round trips, the dropped gray profiles, and the routing;
      the end-to-end suite checks both cases with a profile that swaps red
      and blue, on Windows and, in CI on `a735084`, on Linux (where the
      WebP case matters) and macOS. On an sRGB screen, as no wide-gamut
      one was at hand, a Display P3 WebP and JPEG looked the same in
      picos at fill and at 100 % (95th percentile 1 level) and as in
      GNOME's Image Viewer, while the WebP without its profile differed
      (blue's 95th percentile 16–19 levels) **[verified on Ubuntu 24.04,
      X11, 2026-12-11]**.
- [x] Copy image or path, reveal in folder, move to trash, recent files.
      Each command was run against a real file on Windows (clipboard read
      back, Explorer opened with the file selected, the file in the Recycle
      Bin); moving to the trash asks first (Return confirms, Escape keeps
      the file), and the end-to-end suite checks both answers on a
      throwaway file. On macOS picos asks Finder to move the file, so
      Finder's Put Back works (decided over `NSFileManager`, DESIGN.md
      §8.4). On macOS 27.2 it asks once for permission to control Finder:
      allowed, the file goes to the Trash and Put Back restores it;
      refused, picos says it couldn't move the file and the file stays.
      On Linux Delete asks first, the file goes to the Trash and Files'
      Restore puts it back, Show in Folder opens Files with the file
      selected, and a copied path pastes as text **[verified on Ubuntu
      24.04, X11, 2026-12-11]**. At `56024f4` Copy Image pasted through
      GTK for images up to 2304 × 1728 but never for a 4032 × 3024 JPEG,
      as the clipboard plugin does not send large data in parts (X11's
      incremental transfer). On X11 picos now puts the PNG on the
      clipboard through GTK, which does, and a GTK paste got the 4032 ×
      3024 image in 0.26 s **[verified on Ubuntu 24.04, X11,
      2026-12-11]**; on Wayland the plugin is used as before, not run.
- [x] Settings: theme, accent, canvas color, UI scale, update-check choice
      (§7.3, §8.3). The store, the appearance mapping, and the semver
      compare are unit-tested; the sheet was checked in Chromium in both
      themes at 90–130 %; the end-to-end suite saves the Dark theme to
      `settings.json` on Windows. On macOS 27.2 the native window follows
      picos's theme both ways, traffic-light area included, and a setting
      changed right before ⌘Q is kept. On Linux, with the theme on System,
      picos turned dark within 2 s of GNOME's switch to dark and light
      again with it **[verified on Ubuntu 24.04, X11, 2026-12-11]**.
- [x] Command palette and the shortcut table (§7.5), with every shortcut
      rebindable in Settings → Shortcuts (`?` opens it). Unit tests for
      chords and labels on both platforms and for bindings and conflicts;
      the end-to-end suite runs an action from the palette, and rebinds
      Rotate Right from `R` to `K` in Settings, after which `K` turns the
      image, `R` no longer does, and `settings.json` keeps the change, on
      Windows.
- [x] End-to-end test harness (WebdriverIO + Tauri service) in `e2e.yml`
      (§10.2): 27 tests over 14 launches pass on Windows, 96 s (the 20
      of the first version passed 3 runs in a row, 78–87 s; of the 7 added,
      the rebinding, color-profile, and wheel tests passed 2 runs and the
      Escape-keeps-the-file test 1).
      CI on `b5bef1e` passed on Linux and Windows, check and end-to-end
      alike; its macOS jobs got no runner at first and passed on a re-run
      (reported 2026-12-08). CI on `a735084`, with the color-profile tests,
      passed every check and end-to-end job on all three OSes.
- [ ] Keep memory under the revised §8.1 budget while browsing, read 15 s
      after the last image. Tiles are built and used for formats decoded in
      Rust; formats the webview decodes swap in the original. Windows meets
      the raised 1,000 MB target at 931–942 MB for the exit criterion's 50
      JPEGs with the filmstrip (865–868 MB for 24 before it), almost all in
      the WebView2 GPU process, whose cache does not shrink on its own
      ([p1.md](perf/p1.md)). macOS meets it at 460–573 MB for the 50 JPEGs
      with the filmstrip (2026-12-10), 410–500 MB for 24 before it. Linux
      meets it on the NVIDIA machine with the variables picos now sets at
      launch, among them `MALLOC_ARENA_MAX=2` and
      `MALLOC_MMAP_THRESHOLD_=131072` for glibc's malloc. Counted as dirty
      private memory (`Private_Dirty + SwapPss`, DESIGN.md §8.1), which
      leaves out clean pages mapped from files as Windows' private bytes
      do, browsing the 50 JPEGs with the filmstrip took 316–344 MiB and
      one image open 157 MiB in all, against 1,000 and 350 MB, and picos's
      own process with one image open 47.4–47.8 MiB (49.7–50.1 MB), at its
      50 MB **[verified on Ubuntu 24.04, X11, 2026-12-11, n = 3 each]**
      ([p1.md](perf/p1.md#with-picoss-launch-settings-2026-12-11-evening)).
      In the old count, `Private_Clean + Private_Dirty`, `56024f4` took
      1,413–1,468 MiB and 359–365 MiB, and picos 66 MiB now, 18.3 MiB of
      it clean pages of the picos binary's own code. One browse run at
      `56024f4` froze when WebKitWebProcess exited; picos now reloads its
      page when that process dies, and after a `kill -9` of it the window
      showed picos's start page again **[verified on Ubuntu 24.04, X11,
      2026-12-11]**.
- [x] Evaluate faster display renditions, such as reduced-scale JPEG
      decoding: `jpeg-decoder`'s scaled decode was 0.66–1.00× the speed of
      the current path, so display renditions do not use it
      ([p1.md](perf/p1.md)). Thumbnails do: it took picos's peak while the
      filmstrip fills from 242 MB to 17–19 MB, and 20 cold thumbnails from
      656–666 ms to 611–619 ms.

**Exit criteria:** the §8.1 budgets hold on the three reference machines with
a folder of 50 JPEGs at 24 MP; end-to-end smoke tests pass in CI.

## P2 — Basic edit (§6.2, §6.3)

- [x] `Document` with `Op` list, undo and redo, and the inspector.
      The model is `picos-core`'s `edit` module; `edits.rs` keeps one
      document per file and shows each state through a registry ID of its
      own. Edit mode (`E`) swaps the info panel for the edit inspector:
      undo and redo, the tools, the history, Revert, Done.
- [x] Crop with presets and straighten; rotate and flip as operations.
      The crop tool (`C`): handles, free / original / square / 16:9 /
      4:3 / 3:2 / 5:4 in either orientation, and a ±45° straighten slider
      previewed live; `Op::Straighten` keeps the largest rectangle with
      the image's proportions. Reopening it edits its last steps instead
      of stacking new ones.
- [x] Resize by pixels, percent, or long edge with filter choice
      (`Mod+Alt+I`).
- [x] Export dialog (format, quality, metadata) and "Save" with confirmation.
      Export (`Mod+Shift+S`) writes JPEG, PNG, lossless WebP, or TIFF,
      keeping EXIF and XMP (tagged upright, EXIF thumbnail dropped) unless
      stripped, and the ICC profile always; TIFF keeps only the profile.
      Save (`Mod+S`) asks before replacing the file, until the user ticks
      "Don't ask again until picos quits".
- [x] Atomic writes; lossless rotation for JPEGs through the EXIF tag.
      Both commands write through `write_image_file`, which keeps a
      replaced file's permissions, creation date, and extended attributes
      (Finder tags and comments). A JPEG only turned
      and flipped, kept as a JPEG with its metadata, is re-tagged with its
      scan untouched; EXIF without an orientation entry is encoded again
      instead of rebuilt.
- [x] Golden-image tests for every operation (`crates/picos-core/tests/golden.rs`):
      exact for turns, flips, and crops, within 2/255 for resampling.

The exit criteria have tests: `exported_copies_show_as_the_preview_did`
(app `export.rs`) reopens PNG, WebP, and JPEG copies of an edited,
EXIF-rotated JPEG and compares them with the preview, and the `edit`
end-to-end launch checks the file's hash through editing, leaving edit
mode, a cancelled Save, and a confirmed one.

On macOS 27.2 (2026-12-10, release bundle) edit mode, crop by its
presets and straighten slider, resize, export, the lossless re-tag of an
iPhone JPEG, and Save's keeping of Finder tags, comments, and the creation
date passed, and a locked file gets its own message. Dragging the crop
frame's corner, edge, and middle and the straighten slider kept 9:16, with
posted pointer events.

On Linux edit mode and its history, crop with Square and the
straighten slider, resize by percent, Export through the GTK save
dialog, the lossless re-tag of an iPhone JPEG, and Save passed
**[verified on Ubuntu 24.04, X11, 2026-12-11]**: the crop frame and the
straighten preview kept up with the pointer in WebKitGTK, and the number
fields show no spin buttons; Export offered `photo-edited.jpg` beside
the original and wrote a name typed without an extension as typed; the
re-tag kept the file's size and scan byte for byte; and Save left no
`.tmp` file on FAT and exFAT volumes mounted from disk images (not a
real stick) and kept mode 664 and `user.xdg.tags` on ext4. At `56024f4`
a JPEG tagged with orientation 3 showed a 1 px light vertical line
across the image at fit and fill sizes, in two photos, and not with
`WEBKIT_DISABLE_DMABUF_RENDERER=1` **[verified failure on Ubuntu 24.04,
X11, 2026-12-11]**: probably a seam of WebKitGTK's DMABUF renderer
under a 180° turn (not traced). picos now sets that variable at launch
with NVIDIA's driver; whether the line is gone is not known, as a
scripted re-check found no line with the renderer off but none with it
forced on either.

**Exit criteria:** export matches the preview within the golden-image
tolerance; a test proves the original file is never modified without
confirmation.

## P3 — Annotate (§6.4)

- [x] Vector layer model and all tools; style in the edit inspector.
      The annotate tool (`A`): select, arrow, line, rectangle, ellipse,
      pen, highlighter, text, numbered badge, redact, and magnifier, each
      on its own key inside the tool; color, line width, text size, fill,
      and redaction mode in the inspector, which the tool takes over as
      crop and resize do, instead of a popover. One use of the tool is one
      `Op::Annotate`; opening it again right after edits that step.
- [x] Live SVG editing in the webview: drawing, selecting, moving, the
      handles of lines, boxes, and magnifiers, typing text, and undo and
      redo of the drawing.
- [x] Export renderer in Rust: `resvg` renders the SVG the UI makes, with
      the bundled Inter SemiBold (DESIGN.md §6.4), instead of drawing the
      shapes again with `tiny-skia` and `cosmic-text`; redactions and
      magnifier discs are drawn into the pixels by `picos_core::annotate`.
- [x] Redaction that replaces pixels; solid box as the default, and a note
      that pixelated or blurred text can sometimes be read again.

The exit criteria have tests. The `annotate` end-to-end launch exports
one shape of every kind and compares the tool's preview with it, cell by
cell: on Windows the mean difference is 0.9–2.4 per channel and at most
0.4 % of pixels differ by more than 64, against limits of 6 and 2 %. In
`picos_core::annotate`, pixelate and blur give the same pixels when the
pixels inside a cell change but its mean does not, a solid redaction is
black throughout, and a magnifier over a redaction shows the redaction.

On macOS 27.2 (2026-12-10, posted pointer and key events, WeType Pinyin):
arrow, rectangle, pen, and redaction follow the pointer; the select tool
moves the arrow and a rectangle corner; ⌘Z and ⇧⌘Z step through the
drawing, not the document. In a text box the first Esc closes the Pinyin
candidates and keeps the box, the second ends typing, and 你好 shows in a
CJK face beside Hello in Inter. The PNG export matches the preview (mean
difference 2 per channel, 0.5 % of pixels over 64) and the redacted area
is solid black. The ⇧ square was not tried.

On Linux fast pen and highlighter strokes reached the pointer before
the button was released, a pixelate redaction showed 90 ms after the
drag ended, and Chinese typed through IBus (Cangjie) landed in the text
box and was drawn after Apply **[verified on Ubuntu 24.04, X11,
2026-12-11]**, probably in Noto Sans CJK SC, the only face on
annotate's list with Chinese installed there (not traced).

**Exit criteria:** pixel-diff between preview and export stays under the
threshold for every tool; a test proves redacted areas contain no original
pixels.

## P4 — Screenshot, QR, Stitch (§6.5–§6.7)

- [ ] `picos-capture` on `xcap`; macOS permission onboarding; Wayland portal path.
- [ ] Per-monitor overlay windows with frozen frame, window snapping, HiDPI mapping.
- [x] Take Screenshot from inside picos: `Mod+Shift+X`, the title bar's
      camera button, or the palette. picos quits with its last window.
      While it runs, the same chord works system-wide (2026-12-11, P6
      below), and a tray icon offers it with the other screen captures
      (2026-12-12, in place of no tray icon, decided 2026-12-08; DESIGN.md
      §5.3). On macOS a capture follows the user to another Space, a
      full-screen app's too (2026-12-12, §6.5); the screenshot delay and
      its countdown were removed the same day. Checked on macOS; Windows
      and Linux are on their lists.
- [x] Pin windows (zoom, opacity, click-through). Pin to Screen floats the
      image as shown in a transparent, always-on-top window; scroll zooms
      around the pointer, Ctrl or ⌘ + scroll and the right-click menu fade
      it, and Make Pins Clickable undoes click-through. Pins close with the
      main window. Checked on Windows; on macOS 27.2 (2026-12-10) the pin
      floats, zooms with scroll, fades to 40 % with what is behind showing
      through, and closes with picos; dragging it, ⌘ + scroll, a click
      passing through to the window behind, and Make Pins Clickable work
      too. A pin does not follow to a full-screen app's Space (§6.5);
      on X11 dragging, Ctrl + scroll, 40 % opacity with the desktop
      showing through, staying on top, click-through, and Make Pins
      Clickable work, and a pin takes its image's size and scrolling
      resizes it: a 444 × 444 PNG pinned at 444 × 444, three notches down
      400 × 400, six up 524 × 524, square **[verified on Ubuntu 24.04,
      X11, 2026-12-11]**. At `56024f4` no pin went below Tauri's default
      window size of 800 × 600 logical pixels, as GTK never shrinks a
      window that cannot be resized below the size it was built at; pins
      are now built at 1 × 1 points first. Wayland was not run.
- [x] QR decode from image, screen region, and clipboard; QR generator.
      Scanning reads the image as shown, an area chosen with the
      screenshot overlay (started for scanning, so nothing is saved), or an
      image on the clipboard, and lists each code with its type's action;
      the generator previews the code live and exports PNG or SVG, with
      the open image as an optional logo. Checked on Windows end to end
      (generate → export → scan the file, the screen, and the clipboard);
      macOS in [macos-checks.md](macos-checks.md). On X11 a drag around a
      code in another app's window and an image copied in GNOME's Image
      Viewer each gave the code, the screen scan saved nothing, and Open
      Link opened the default browser **[verified on Ubuntu 24.04, X11,
      2026-12-11]**; Wayland was not run.
- [x] Stitch layouts and options. The sheet starts from the image showing,
      adds and orders images of its folder, and previews the plan from the
      sizes alone; on Windows a three-image Same Height export came out
      2680 × 800 with the 20 px gap the preview showed. On X11 the
      preview kept up with Same Height and the PNG's layout matched it
      **[verified on Ubuntu 24.04, X11, 2026-12-11]**; with a Display P3
      photo beside two of another profile, the PNG at `56024f4` held
      those two unconverted, 12–16 levels darker than the color-managed
      preview. Inputs whose profiles differ are now each converted to
      sRGB as they are drawn, and the PNG carries an sRGB profile, which a
      unit test checks (a Display P3 panel within 1 level of a
      reference); the sheet was not run again.

On macOS 27.2 (2026-12-10): the Screen Recording onboarding (macOS's
prompt, picos's message, the overlay after allowing and reopening; macOS
27 then asks a second time to bypass its own picker), a full-screen
capture at the display's pixels opening in annotate, QR from the screen
and the clipboard (also by dragging around a code), a region drag saving
exactly the area at the display's pixels, and Stitch keeping Display P3
all passed. Picking a window did not work: the Dock's window, offered
with the apps', covered every point. picos now offers only apps' windows,
and a click keeps exactly that window, also as the first click in an
overlay (§6.5). A second display is on the Mac list.

On Linux the capture overlay covers its monitor on X11 and takes the
keyboard **[verified on Ubuntu 24.04, X11, 2026-12-11]**: at 200 % it
opened at 0,0, 5120 × 2880, full screen and focused, the frozen frame
lined up with the screen, picos's window was outlined at its place,
2240 × 1520, and a click saved it at that size; Ctrl+Shift+X with
Chrome in front gave the overlay the keyboard in 5 of 5 runs, and Esc
closed it; Pick Color's and Scan QR Code on Screen's overlays covered
the monitor too. At `56024f4` mutter kept the overlay, a normal window,
to the work area, so the frozen frame was shifted by the top bar and
the dock, and left the keyboard with the app in front; and at 200 %
xcap gives the monitor in logical pixels but windows in physical ones,
so outlines came out at twice the windows' size and offset. picos now asks
GTK for full screen on the overlay's monitor, presents it with the X
server's current time, and maps windows in physical pixels. The
screenshot is saved and opens in the annotate tool, from another
workspace too; Wayland was not run.

**Exit criteria:** screenshot → annotate → copy works on Windows, macOS, X11,
and Wayland; QR encode-then-decode round trips pass for every content type;
stitch golden-image tests pass.

## P5 — Extras (§6.8–§6.10)

Built in this order, cheapest and model-free first, except that OCR comes
first (decided 2026-12-08):

1. [x] Metadata scrub, compare, eyedropper and palette, light adjustments,
       watermark, image→PDF, batch convert/resize/rename (built 2026-12-09,
       each checked on Windows through WebDriver and its own tests). On
       Windows, also with the real dialogs and clipboard (2026-12-09): the
       folder, open, and save dialogs of Batch, Compare, Watermark, Export
       Strip, Make PDF, and Remove Metadata, each writing or reading the
       file chosen; Pick Color from Screen on the frozen frame; the
       palette's and the color card's copy buttons. The other OSes are
       in [macos-checks.md](macos-checks.md) and
       [linux-checks.md](linux-checks.md).
2. [x] OCR: PP-OCRv6 small on every OS, written with buddy's pipeline as the
       reference and scored against it on buddy's evaluation set; the model
       manager downloading from the ModelScope mirror (§6.8). picos reads
       all 57 evaluation images exactly as buddy does, 1.7× faster
       ([p5.md](perf/p5.md)). ONNX Runtime 1.31.0 is on the mirror; Recognize
       Text asks before the 69.6 MB download, sweeps a light down the image
       while it reads, then outlines each line along its slant and lays
       selectable text over it, with a floating bar (Show Text, Copy All,
       Done) that drags off the text it covers, per-block copy, and Settings
       deleting the download. Hidden on Intel Macs and before macOS 14.
       Checked on Windows through WebDriver (download, recognition, zoom,
       Copy All, block copy, delete, removal of ONNX Runtime at the next
       launch) and with the real mouse and keyboard (dragging across level
       and tilted lines, `Ctrl+C`, dragging the bar, the text panel). macOS
       in [macos-checks.md](macos-checks.md). On Linux, from the `.deb` on
       Ubuntu 22.04 and the AppImage on 24.04, the sheet asks before an
       81.7 MB download, `libonnxruntime.so.1.31.0` loads, and English,
       Chinese, and tilted lines are outlined, drag-selected, and copied
       line by line **[verified on Ubuntu 24.04, X11, 2026-12-11]**
       ([p5.md](perf/p5.md#linux-2026-12-11)). At `56024f4` ONNX Runtime
       sent telemetry to Microsoft (`mobile.events.data.microsoft.com`)
       despite picos's `with_telemetry(false)` **[verified failure on
       Ubuntu 22.04, X11, 2026-12-11, n = 2]**, which
       `ORT_DISABLE_TELEMETRY=1` in the environment stopped (n = 1), so
       picos now starts on Linux with it set (DESIGN.md §8.3). With it,
       OCR under `strace` made no connection at all and left no
       `.onnxruntime` folder **[verified on Ubuntu 24.04, X11,
       2026-12-11, n = 1]**.
3. [x] AI upscale: Real-ESRGAN converted to ONNX by `tool/upscale/convert.py`
       and added to the mirror; the model manager; tiled inference with
       progress and cancel; execution providers measured
       ([p5.md](perf/p5.md), R6): Windows runs on the CPU (Microsoft's
       library has no DirectML), Core ML on Apple Silicon runs both models
       on the GPU, about 15× faster (measured 2026-12-10).
       On Windows, a first use in a fresh profile (22.5 MB download) and
       its save dialog were checked (2026-12-09).
4. [x] Formats (built 2026-12-09): JPEG XL; RAW through the full-size
       preview the camera embeds; HEIC and HEIF through the OS's own decoder
       (decided 2026-12-09, §13) in `picos-oscodec`, with AV1-coded HEIF
       through picos's AV1 decoder. Checked on Windows: AV1 HEIF, the
       missing-HEVC message, and, with the HEVC Video Extensions installed
       (2026-12-09), HEVC HEIC, three iPhone photos among them. WIC turns
       most 8-bit BT.601 files into RGB with the BT.709 matrix, as Windows
       Photos shows them; picos asks WIC which files it does that to and
       undoes it (§6.1). ImageIO and libheif are in the Mac and Linux
       check lists.

On macOS 27.2 on Apple Silicon (2026-12-10): OCR (download, recognition,
Copy All, the text panel, Delete), compare's modes, Remove Metadata, light
adjustments, Make PDF, Batch, AI upscale (Core ML on the GPU, about 15×
the Windows CPU, [p5.md](perf/p5.md)), the eyedropper, the text and image
watermarks, and every format (JPEG XL, CR3, NEF, DNG, HEIC through
ImageIO) passed; an iPhone 12 Pro DNG shows its embedded preview, and CR3
and NEF copies tagged as portrait show upright, as Quick Look turns them.
Batch on a case-sensitive volume still marks `img_1.jpg` as existing
beside `img_1.JPG` and asks once. With posted pointer and key events:
drag-selecting tilted OCR lines pastes them line by line, a block's copy
button and the bar's drag work (pushed against the canvas's right edge the
bar narrows and its labels wrap, "显示文/字"), compare's divider never pans
the images, light-adjustment and watermark sliders keep the preview within
a frame or two of the thumb, the watermark takes Pinyin and (before
`27c07a3` brought picos's own picker) the macOS color picker without
firing picos's keys, and Make PDF's grip shows where the row lands. Pick
Color from Screen returned the display's native values, not sRGB, and a
P3 JPEG XL from `cjxl` showed duller than in Preview; both are fixed, and
now match Digital Color Meter's sRGB and Preview within 1 (§6.10, §6.1).
Pinch and scroll on a trackpad and the Intel build are on the Mac list.

On Linux with a mouse, compare with two JPEGs and two TIFFs, Remove
Metadata, light adjustments, Make PDF, Batch on ext4 and FAT, the
eyedropper's loupe and pick at 200 %, the text and image watermarks
with IBus, AI upscale on the CPU ([p5.md](perf/p5.md#linux-2026-12-11)),
JPEG XL, CR3, NEF, and ARW from the `.deb`, and HEIC through libheif on
Ubuntu 22.04 and 24.04 and on Fedora with RPM Fusion's libheif passed
**[verified on Ubuntu 24.04, X11, 2026-12-11]**. The eyedropper's
overlay, shifted by the work area at `56024f4`, now covers the monitor
as the screenshot overlay does (P4), and a HEIC's thumbnail, blank at
`56024f4` after libheif was installed until picos restarted, now
shows: a thumbnail that failed for a missing codec gets a new ID at the
next folder listing, and after `apt install libheif1
libheif-plugin-libde265` opening the same HEIC again showed all four
thumbnails without a restart **[verified on Ubuntu 24.04, X11,
2026-12-11]**. Arrow keys or a click in the filmstrip alone do not list
the folder again, and a decoder plugin added to a libheif picos has
already loaded is seen only after a restart (from libheif's source, not
run). With Fedora's own libheif the missing-HEVC message named only the
Debian and Ubuntu package; the messages now name Fedora's packages too,
not yet seen on Fedora. The touchpad parts were not run.

**Exit criteria:** every feature has tests; downloaded models are verified
by hash and work offline afterwards; execution-provider results are recorded
in `docs/perf/`.

## P6 — Release 1.0 (§10.4, §10.5)

- [x] Code signing and notarization, as decided in §13: none from Apple
      or Microsoft (decided 2026-12-09). `release.yml` signs the macOS
      bundle with picos's own self-signed certificate, the same for every
      release, with the hardened runtime off, so Gatekeeper offers Open
      Anyway and Screen Recording survives updates (decided 2026-12-10; ad
      hoc before); the README and each release's notes give every system's
      first-open steps (§10.4). On macOS 27.2 (2026-12-10) the
      Safari-downloaded Apple Silicon DMG gave the README's steps exactly:
      could not verify, Done, Open Anyway with the password, then no more
      questions; the Intel DMG under Rosetta is on the Mac list.
- [x] The macOS signing certificate (made 2026-12-10) stored as the
      `release` environment's `MACOS_CERTIFICATE` and
      `MACOS_CERTIFICATE_PASSWORD` secrets and backed up offline by the
      owner. Stored 2026-12-11 from the Mac's `~/picos-signing`, after
      the `.p12` imported into a throwaway keychain as `release.yml` does
      and `codesign` signed a probe with it (`Authority=picos`); backed up
      offline the same day, then deleted from the Mac and this PC. A
      release run proves the signing step itself.
- [x] Updater: signing key generated, stored as a secret, backed up offline;
      `latest.json` published by `release.yml`. Built 2026-12-10 (§10.4):
      the key is in the `release` environment and backed up offline by the
      owner; `release.yml` signs every updater bundle and its `manifest`
      job writes `latest.json`; picos offers the update in a toast and
      installs it from a sheet. On Windows the published v0.1.1 updated
      itself to the published v0.1.2 through GitHub, and a wrongly signed
      download was refused. On macOS 27.2 (2026-12-10) the published
      v0.1.1 from its DMG updated itself to v0.1.2 the same way, also from
      a root-owned copy after the administrator password (§10.4); the
      Intel update is on the Mac list. Screen Recording had to be granted
      again after that update; one certificate keeps it from
      the first certificate-signed release on, and an update check that
      cannot run (from a path through a symlink) no longer claims GitHub
      is unreachable (§10.4). On Linux the published v0.1.1 AppImage in
      `~/Applications` replaced its own file, name unchanged, with v0.1.2
      and opened again, and the `.deb` installed v0.1.2 after the
      password in GNOME's dialog **[verified on Ubuntu 24.04, X11,
      2026-12-11]**; whether the `.deb`'s picos opened again by itself
      was not observed in this run, because picos ran as a transient
      systemd user service, which ends with its main process. Cancelling
      the password there brought up a second prompt, tauri-plugin-updater
      2.14.1's zenity box for `sudo`, and then 0.1.1's own "The update
      couldn't be installed." picos now installs a `.deb` or `.rpm`
      itself with one `pkexec dpkg -i` or `pkexec rpm -U` and no
      fallback: run through that step, a cancelled password came back as
      refused (`pkexec` exit 126), which picos words as "picos isn't
      allowed to replace itself…", with no second prompt and nothing
      installed **[verified on Ubuntu 24.04, X11, 2026-12-11]**. A whole
      update through it needs a signed release newer than the first with
      it, so it was not run, nor was the `.rpm`.
- [x] About window with third-party notices (built 2026-12-09, §10.5): the
      ⋯ menu, the palette, and on macOS the app menu open it; `bun run
      notices` regenerates the notices of the components the app ships
      (Rust crates, UI packages, Inter, the WebView2 loader) and CI fails
      when they are stale. Checked on Windows, and on macOS 27.2: the app
      menu's About item opens picos's sheet (2026-12-10). On Linux the
      notices' filter, focus rings, arrow keys, scrolling, and copying
      work in WebKitGTK, the text stays readable at 90 % and 130 %, and
      Source Code on GitHub opens the default browser **[verified on
      Ubuntu 24.04, X11, 2026-12-11]**. The AppImage carries 170
      libraries from 112 Ubuntu 22.04 packages, with their copyright
      files: GTK, WebKitGTK, GLib, and GStreamer under the LGPL, libjbig0
      under the GPL 2 or later, and more; the notices do not list them
      yet.
- [x] `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, issue and pull
      request templates, Dependabot, `cargo-deny` (built 2026-12-09): the
      check passes on all four release targets. Left to the owner:
      enabling private vulnerability reporting and Dependabot alerts, and
      a private contact for the code of conduct.
- [x] Accessibility pass (§7.6) and launch translations (§13), on Windows
      (2026-12-09): axe-core finds no failing rule on any surface in either
      theme but two recorded exceptions; contrast, focus, names, reduced
      motion, and the 130 % scale were fixed where they fell short; both
      catalogs reviewed. On macOS 27.2 VoiceOver was run (2026-12-10,
      DESIGN.md §7.6): names, states, the palette row, the trash alert, and
      toasts are read. Reduce motion now applies on macOS without a
      restart, and toasts now move on every system:
      the minified CSS gave their duration as `.2s`, read as 0.2 ms. On
      Linux Orca 46.1 reads the title bar, caption, and HUD buttons, the
      filmstrip, Settings → Shortcuts, and the trash alert by name, and
      GNOME's Reduced Animation reaches WebKitGTK as
      `prefers-reduced-motion` while picos runs, so the palette appears
      without sliding (n = 1) **[verified on Ubuntu 24.04, X11,
      2026-12-11]**. With Orca on, the palette's search field, now
      labelled and naming no active descendant before the first key, gets
      Orca's focus event ("Search actions and recent files combo box"),
      toasts are spoken through ATK's announcement signal, which picos
      now sends on Linux (ATK 2.46 or later; Ubuntu 22.04's 2.36 has
      none), and the caption buttons' focus ring, now drawn inside them,
      shows whole in the light theme **[verified on Ubuntu 24.04, X11,
      2026-12-11]**; the dark theme was not checked again. Orca 46.1
      still takes letters typed in the palette's field as structural
      navigation, so `crop` cannot be typed, and it takes picos's
      one-letter shortcuts the same way **[verified failure on Ubuntu
      24.04, X11, 2026-12-11]**: its WebKitGTK script, unlike its web
      script, never suspends structural navigation in a text field, which
      picos cannot change; Orca+Z, which toggles it, was not tried.
- [x] Any color wherever one is chosen (built 2026-12-10, §7.4): annotate,
      watermark, and stitch keep their presets and add a color wheel; the
      QR sheet's two colors are wells. Each opens picos's own picker (area,
      hue, hex, recent colors). Checked on Windows in every surface,
      including a pick undone as one step and Escape closing only the
      picker; WebKit on macOS and Linux is on the check lists. On macOS
      27.2 every surface passed the same steps (DESIGN.md §7.4), and so
      did every surface on Linux, the picker drawing above the Stitch and
      QR sheets **[verified on Ubuntu 24.04, X11, 2026-12-11]**.
      Watermark's presets are white, black, gray, red, and blue
      (2026-12-10).
- [x] Customize Title Bar (built 2026-12-10, §7.2): every title bar button
      but the ⋯ menu can be added from a shelf of 41 tools, reordered,
      moved across the title, or removed, by dragging or from the
      keyboard; Settings → Appearance, the ⋯ menu, and the palette open
      it. Buttons a narrow window has no room for hide, nearest the title
      first; the ⋯ menu lists every tool the bar lacks or hides, each with
      its icon, under its group's heading, and scrolls when taller than
      the window. Checked on Windows, and on macOS 27.2 but for VoiceOver
      (DESIGN.md §7.2). On Linux, with the caption buttons picos draws,
      the default bar, the narrowest window, the ⋯ menu, dragging and the
      keyboard in the sheet, Reset, and the right-click menu work, and no
      button goes under the caption buttons **[verified on Ubuntu 24.04,
      X11, 2026-12-11]**. Orca, which at `56024f4` re-read the focused
      button after a move or a removal but never spoke the announcement,
      now says "Take Screenshot moved to place 3 on the left" and "Take
      Screenshot removed", sent through ATK's announcement signal
      **[verified on Ubuntu 24.04, X11, 2026-12-11]**; with ATK before
      2.46, as on Ubuntu 22.04, picos says nothing there.
- [x] Language in Settings → General (built 2026-12-10, §3): System,
      English, or 简体中文; the main window switches at once, and pins
      and capture overlays use it as they open. Checked on Windows,
      English over a Chinese system, a pin included. On Linux 简体中文
      switched the whole window at once and survived a relaunch, the
      palette still found 贴到屏幕 by typing "Pin", and a pin's menu
      followed the language **[verified on Ubuntu 24.04, X11,
      2026-12-11]**.
- [x] Annotate's style sliders (built 2026-12-10 and 2026-12-11, §6.4):
      line width in the image's pixels from 1 pixel, text size for text
      and badges, and a magnifier's zoom from 1.5× to 8×; each follows
      the selected shape, and a drag is one undo step. Checked on Windows
      on a 1280 × 2781 photo: width 19 px at first, typed down to 1 px;
      text 93 px; a magnifier set to 4×. On Linux, on an iPhone photo, an
      arrow thickened during a Line Width drag and one Ctrl+Z put it back,
      a typed 1 gave a 1 px pen with the highlighter at 5 px, and a typed
      4 set a magnifier to 4× **[verified on Ubuntu 24.04, X11,
      2026-12-11]**.
- [x] A right-click on a slider's number types a value (built 2026-12-11,
      §7.4), on every slider that shows one. Checked on Windows in
      annotate and Settings: Escape closes only the field, and a typed
      7 s slideshow interval falls between the stops and is saved. On
      Linux the field opened on the watermark's Size and Opacity,
      Exposure (`-0,5` and `-0.5` both read −0.50), Export quality, and
      the slideshow interval; Return took the value without applying or
      exporting, and Escape closed only the field **[verified on Ubuntu
      24.04, X11, 2026-12-11]**.
- [x] The title bar's right-click menu (built 2026-12-11, §7.2): Remove
      "tool" on a button, and Customize Title Bar; the sheet's Restore
      Defaults is now Reset. Checked on Windows.
- [x] AI upscale 8× (built 2026-12-11, §6.8): a 2× pass, then a 4× pass
      on its result. Checked on Windows with Fast: a 512 × 512 PNG became
      4096 × 4096 in about 17 s with the 22.5 MB download (n = 1); its time
      against 4× is not measured.
- [x] Watermark dragged anywhere (built 2026-12-11, §6.10): a single mark
      moves freely (Custom in the picker), tiles shift as a whole. Checked
      on Windows, also from the bottom corner where the HUD floats. The
      watermark and adjust tools' previews keep the user's zoom and
      position; checked on Windows for adjust at 75 %.
- [x] Screenshots (built 2026-12-11, §6.5): picos stays visible and its
      windows can be picked; Take Screenshot's chord works system-wide
      while picos runs (Settings → General, on by default; off on
      Wayland); a delay of 3, 5, or 10 s with a countdown (removed
      2026-12-12, §6.5). Checked on
      Windows: picos in the frozen frame and outlined, the chord from
      another app, the countdown and its Escape, one capture when picos is
      in front. Another virtual desktop and macOS Spaces and full-screen
      apps are on the check lists. On X11 picos and a pin are in the
      frozen frame and no helper window is, from another workspace the
      overlay shows there, at 200 % picos's window is outlined at its
      place (P4), and Ctrl+Shift+X with Chrome in front gives the overlay
      the keyboard, Esc closing it, in 5 of 5 runs **[verified on Ubuntu
      24.04, X11, 2026-12-11]**. With a chord another X client grabbed,
      the row said another app uses it while that client got the press
      inside picos too, so the row's "works only in picos" at `56024f4`
      was wrong there **[verified failure on Ubuntu 24.04, X11,
      2026-12-11]**; `ef0e975` has changed the row's text since. Wayland
      was not run.
- [x] Copy buttons as in buddy (built 2026-12-10, §7.4): a green check
      and "Copied" for 1.5 s in place of the success toast. Checked on
      Windows on the color card, the palette's Copy All, and the title
      bar's Copy Image; OCR's and the QR sheet's were not run. On Linux
      the color card's HEX row, the palette's Copy All, a QR result's
      Copy, OCR's Copy All, and an OCR block's button each copied its
      text and showed the check, with "Copied" on the labelled ones,
      still there at 1.0 s and gone by 1.4 s, with no toast **[verified
      on Ubuntu 24.04, X11, 2026-12-11]**; reduced motion was not tried.

**Exit criteria:** a `v1.0.0` tag produces a release that installs on all
three OSes, and a machine running the previous release updates to it through
the updater.

## Decisions needed, and when

| Decision (§13) | Needed before | Status |
|---|---|---|
| License | The first code commit in P0 | Decided: MIT OR Apache-2.0 |
| Minimum macOS version | End of P0 | Decided: macOS 11 |
| Languages at launch | P1 | Decided: English and Simplified Chinese |
| HEIC and RAW support | P5, step 4 | Decided: the OS's HEIC decoder; RAW's embedded preview |
| Code signing | P6 | Decided: none from Apple or Microsoft; the macOS bundle signed with picos's own self-signed certificate |
| arm64 builds | After 1.0 | Open |
