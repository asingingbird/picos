# picos — Design Document

| | |
|---|---|
| Status | Draft v0.1 |
| Date | 2026-12-07 |
| Platforms | macOS, Windows, Linux (desktop only) |
| Stack | Tauri 2 (Rust) + Svelte 5 + TypeScript |
| License | MIT OR Apache-2.0, at the user's option (`LICENSE-MIT`, `LICENSE-APACHE`) |
| Repository | [github.com/asingingbird/picos](https://github.com/asingingbird/picos); built, tested, and released with GitHub Actions |

Facts marked **[verified]** were checked on 2026-12-07 against the cited or
named source (official documentation, source code, or package registry where
available; a published third-party test where noted).
Facts marked **[to verify]** are assumptions that a named phase must confirm
before code depends on them. Numbers marked **target** are budgets, not
measurements.

---

## 1. Summary

picos is an open-source image viewer with a small set of focused tools around
it: crop, resize, annotate, screenshot, QR scan and generate, image stitching,
and a handful of extras such as AI upscaling and OCR. It runs on macOS,
Windows and Linux with one consistent, flat, clean design inspired by Apple's
visual style. It is deliberately not a Photoshop-class editor: every feature
must serve looking at, tidying up, or sharing images.

## 2. Goals and non-goals

### Goals

| ID | Goal |
|---|---|
| G1 | **Viewer first.** Opening an image and flipping through a folder feels instant. |
| G2 | **Light.** Small installer, modest memory, no background work: a tray icon and one global hotkey, the screenshot shortcut, only while picos runs (§5.3, §6.5), and picos quits when its last window closes. |
| G3 | **One design everywhere.** The same flat, clean, Apple-inspired look on all three operating systems. |
| G4 | **Safe with user files.** Originals are never overwritten without an explicit confirmation, and every write is atomic. |
| G5 | **Private.** All processing is local. The network is used only for user-initiated model downloads and update checks. |
| G6 | **Keyboard-first, mouse-friendly.** Every action is reachable from the keyboard and from a command palette. |

### Non-goals

- Layers, masks, brushes, or painting tools.
- A RAW development pipeline (picos may *display* RAW files, see §6.10).
- A photo library or catalog database.
- A plugin API in v1.
- Cloud sync or accounts.
- A web version (dropped on 2026-12-07).
- Background removal (dropped on 2026-12-07).
- A native per-platform look; picos has its own design (§7).

## 3. Decisions already made

| Topic | Decision | Reason |
|---|---|---|
| UI framework | Tauri 2 + Svelte 5 + TypeScript | Fastest route to a polished custom UI on a stable base; official plugins for dialogs, clipboard, single instance, and updates. Tauri 2.13.0 released 2026-11-28 **[verified]**. |
| Image processing | Rust, in UI-independent crates | Speed, safety, and a clean exit if the UI layer ever has to change. |
| Rendering of the image canvas | `<img>` / `<canvas>` with CSS transforms, no WebGL dependency | Tauri's Linux documentation warns that WebGL on WebKitGTK can silently fall back to a slow path and recommends a non-WebGL fallback **[verified]**. |
| Design language | One custom flat design on every OS | The user wants Apple's flat, clean style, not a native look per platform. |
| UI font | Inter, bundled | SIL Open Font License 1.1 **[verified]**. SF Pro is licensed for Apple-platform use only, so it cannot be used on Windows or Linux. |
| Icons | Lucide (`@lucide/svelte`, ISC license) **[verified]** | Flat line icons close to SF Symbols in spirit; SF Symbols themselves are licensed for Apple platforms only. |
| Headless UI primitives | Bits UI (MIT) **[verified]** | Accessible popovers, menus, dialogs, and sliders that we style ourselves. |
| Package manager | Bun (1.4.3 installed) | Already on the development machine; pnpm is not installed. |
| License | MIT OR Apache-2.0 | Decided 2026-12-07; the same terms as Tauri and most of the Rust ecosystem. |
| Minimum macOS | macOS 11 | Decided 2026-12-07. Above Tauri's default floor of 10.13 (config schema **[verified]**). |
| Languages at launch | English and Simplified Chinese | Decided 2026-12-07. The UI follows the system language, any `zh` locale getting Simplified Chinese, unless Settings → General → Language picks one (2026-12-10). The main window switches at once; a pin or a capture overlay reads the choice as it opens. **[verified on macOS 27.2, 2026-12-11]**: English, 简体中文, and System each switched the whole window at once and survived a relaunch; a pin opened after the switch had its menu in the language chosen, while one opened before kept its old language. AppKit's own text stays English with macOS in Chinese, the menu bar and the Save panel ("Where:", "Save As:") alike: the bundle names English as its development region and declares no other localization. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: 简体中文 switched the whole window at once (the title "第 2 张，共 2 张", the tabs, the buttons) and survived a relaunch; the palette still found 贴到屏幕 for "Pin"; a pin's right-click menu read 复制图像, 不透明度, 穿透点击, 关闭, and after a switch to English Copy Image, Opacity, Click Through, Close; System gave English with `LANG=C.UTF-8`. |
| Typed IPC | Hand-written TypeScript types in `app/src/lib/ipc/api.ts` | `tauri-specta`'s stable release (1.0.2) depends on Tauri 1 and its Tauri 2 line is still a release candidate (2.0.0-rc.29) **[verified, crates.io]**. Revisit when 2.0 is stable. |
| TypeScript | 6.0.x | `svelte-check` 4.7.9 accepts TypeScript `^5 \|\| ^6` only **[verified, npm]**. |
| Web support | None | Dropped by the user. |
| Background removal | None | Dropped by the user. |
| Distribution | Open source, binaries on GitHub Releases | The user decided picos is open source. |

## 4. Feature scope

| Module | v1 features | Phase |
|---|---|---|
| **Viewer** | Open from file dialog, drag and drop, file association, command line, and "Open with"; next/previous in folder with prefetch; zoom (fit, fill, 1:1, wheel, trackpad pinch) and pan with inertia; rotate and flip; fullscreen and slideshow; thumbnail strip; info panel (dimensions, file size, EXIF, color profile); animated GIF and WebP; copy image or path; reveal in folder; move to trash; recent files | P1 |
| **Basic edit** | Crop (free, presets 1:1, 4:3, 3:2, 16:9, custom, straighten); rotate and flip; resize up or down (pixels, percent, long edge; Lanczos3 and other filters); convert and export (format, quality, metadata options); undo and redo; "Save as copy" by default | P2 |
| **Annotate** | Arrow, line, rectangle, ellipse, pen, highlighter, text, numbered badges, redaction (solid, pixelate, blur), magnifier callout; style popover (color, stroke, font size) | P3 |
| **Screenshot** | From inside picos (a shortcut, a title bar button, or the palette, after an optional delay) or, while picos runs, with a system-wide shortcut or from the tray icon (G2); region, window, or full screen; multi-monitor and HiDPI; result opens in annotate; copy, save, pin to screen, scan QR, OCR | P4 |
| **QR** | Scan from the open image, a screen region, or the clipboard, including several codes in one image; generate text, URL, Wi-Fi, vCard, email, and phone codes with error-correction level, colors, and an optional center logo; export PNG or SVG | P4 |
| **Stitch** | Horizontal, vertical, or grid; spacing, background, alignment; match widths or heights; later: stitch scrolling screenshots by detecting the overlap | P4 |
| **Extras** | AI upscale (2×, 4×, 8×); OCR (copy text from an image); eyedropper and palette extraction; compare (side by side, swipe, onion skin); batch convert, resize, and rename; watermark; image→PDF; metadata scrub; light adjustments (exposure, contrast, saturation, temperature, tint); HEIC, RAW (display), and JPEG XL formats | P5 |

Only two features need a machine-learning model, **AI upscale** and **OCR**.
Both download their models and ONNX Runtime from the model mirror on first
use, where they are offered (§6.8); neither ships in the installer.

## 5. Architecture

### 5.1 Overview

```mermaid
flowchart LR
  subgraph Webview["Webview (Svelte 5 UI)"]
    UI[Views: viewer, editor, tools]
    Canvas[Image canvas: img / canvas + CSS transforms]
  end
  subgraph Rust["Rust process (Tauri)"]
    CMD[Commands: small typed JSON]
    PROTO[picos:// async protocol: pixel bytes]
    CORE[picos-core]
    OSC[picos-oscodec]
    CAP[picos-capture]
    AI[picos-ai]
  end
  UI -- invoke --> CMD
  Canvas -- fetch / img src --> PROTO
  CMD -- progress channels --> UI
  CMD --> CORE
  CMD --> CAP
  CMD --> AI
  CORE --> OSC
  PROTO --> CACHE[(Memory LRU + disk thumbnail cache)]
  CACHE --> CORE
```

### 5.2 Repository layout

```
picos/
├─ Cargo.toml                 # Cargo workspace
├─ package.json               # Bun scripts (dev, build, check, test, notices)
├─ crates/
│  ├─ picos-core/             # Pure Rust: decode/encode, ops, edit document,
│  │                          # annotate renderer, stitch, QR, adjustments,
│  │                          # metadata. No Tauri, no OS-specific code.
│  ├─ picos-oscodec/          # HEIC through the OS's decoders (WIC, ImageIO,
│  │                          # libheif); the only crate allowed `unsafe`
│  ├─ picos-capture/          # Screen and window capture (xcap), permissions
│  └─ picos-ai/               # ONNX Runtime (ort): model store and mirror
│                             # downloads, OCR (PP-OCRv6), AI upscale
├─ app/
│  ├─ src-tauri/              # Tauri shell: commands, picos:// protocol,
│  │                          # windows, settings, updates, installer hooks
│  └─ src/                    # Svelte 5 + TypeScript UI, one page
│     ├─ index.html, main.ts  # main.ts mounts the App, a capture overlay, or
│     │                       # a pin, by the window's label
│     ├─ lib/design/          # tokens.css, components (Button, Slider, ...)
│     ├─ lib/ipc/             # typed wrappers around commands and events
│     ├─ lib/                 # settings, shortcuts, i18n, toasts, platform
│     └─ features/            # one folder per feature: viewer, edit, capture,
│                             # pin, qr, stitch, ocr, upscale, color, ...
├─ e2e/                       # WebdriverIO end-to-end tests
├─ tool/                      # notices generator, latest.json writer,
│                             # Real-ESRGAN conversion
├─ vendor/                    # xcap with picos's patches
└─ docs/                      # DESIGN.md, ROADMAP.md, check lists, measurements
```

### 5.3 Windows and processes

| Window | Purpose | Key properties |
|---|---|---|
| Main | Viewer and editor; one per running picos (single instance) | Custom title bar (§7.2); opens at 1120 × 760, at least 640 × 480; size and position are not remembered; on Linux its page reloads when WebKit's web process dies (§8.1) |
| Capture overlay | One per monitor during a screenshot | `decorations: false`, `alwaysOnTop`, `skipTaskbar`, not resizable, no shadow, transparent over the live screen; visible on all workspaces and full screen on X11; on macOS on the Space it opens on, a full-screen app's too, and opened anew on the Space the user goes to (§6.5) |
| Pin | A screenshot or image floating above other windows | Always on top, borderless, optional click-through via `set_ignore_cursor_events` **[verified]**, adjustable opacity |

Launching picos while it is already running forwards the file arguments to
the running instance (`tauri-plugin-single-instance`). picos quits when its
last window closes, and nothing of it outlives that: its one global
hotkey, the screenshot shortcut (§6.5), is registered only while it runs,
and so is its tray icon.

**Tray icon** (owner, 2026-12-12, in place of none, decided 2026-12-08).
While picos runs and Settings → General's switch is on (on by default),
its icon sits in the macOS menu bar, the Windows notification area, or a
Linux tray (`tray.rs`). Its menu offers Take Screenshot, Scan QR Code on
Screen, Pick Color from Screen, Show picos, Open, Settings, and Quit
picos. A capture from it starts once the menu has left the screen
(250 ms); Open and Settings bring the main window forward
first, and Quit closes the main window as its close button does. On macOS
the icon is a template image, drawn in the menu bar's own color: the app
icon's photos without the background as one shape, the gaps between them,
the sun, and the mountain cut out (`app/tray-icon.svg`, rendered at 44 ×
44 px); a click opens the menu. Windows and Linux show the app's 32 px
icon; a left click brings the main window forward, and the menu is on the
right button. On Linux Tauri's tray speaks StatusNotifierItem over D-Bus
(its `linux-ksni` feature) rather than loading libappindicator, which
Tauri loads at run time and panics without; GNOME shows such icons only
with an AppIndicator extension, which Ubuntu ships. The UI sets the icon,
with the menu's labels in the language it shows, whenever the switch or
the language changes, through a command that runs on the main thread:
Tauri's tray icon is a reference count that is not thread-safe, and
AppKit takes the icon out of the menu bar where the last reference drops,
which it allows only there; from an async command, turning the switch off
crashed picos (`EXC_BREAKPOINT` in `-[NSStatusBar _removeStatusItem:]`).
**[verified on macOS 27.2, 2026-12-12, a development build, n = 1
each]**: the icon showed in the menu bar and its menu listed the seven
items in Chinese; Take Screenshot opened the overlay without the menu in
the frozen frame, and Esc left the app in front there; Settings brought
picos forward on Settings → General; the switch took the icon away and
back, picos running on. Windows and Linux were not run **[to verify]**.

### 5.4 The Rust↔UI boundary

Three channels, each with one job:

1. **Commands (`invoke`)** carry small, typed JSON: open a file, apply an
   operation, start a long task. The TypeScript types mirror the Rust ones
   by hand (§3, Typed IPC), so every command change updates the Rust
   command and `app/src/lib/ipc/api.ts` together.
2. **Channels and events** carry progress and results of long tasks
   (`tauri::ipc::Channel` per call) and app-wide news such as a file opened
   from outside.
3. **The `picos://` asynchronous custom protocol** carries every image byte.
   The webview loads images with `<img src="picos://…">` or `fetch`, so
   decoding happens off the JavaScript main thread.

**Invariant: image bytes never travel through `invoke`.** In a published
Tauri 2 benchmark, base64 images decoded in JavaScript held the main thread
for 891 ms during a 30 fps slideshow, while a custom protocol held it for
about 0 ms; a `Vec<u8>` returned from `invoke` arrived as a JSON number array
(22.5 MB for a 6.3 MB image) **[verified,
[source](https://www.mechanicalrock.io/blog/it-s-physics-not-a-bug-the-ipc-bandwidth-wall-in-webview-apps)]**.

`picos://` URLs contain opaque resource IDs, never file paths. The protocol
handler serves only resources that the Rust side registered for files the
user opened (§8.2).

### 5.5 Core crate shape

`picos-core` is a pure library that works on buffers, not on windows or
events. Its central types:

```rust
/// One editing step (`picos_core::edit`). Documents store a list of these;
/// nothing is baked in until a preview or an export renders them.
pub enum Op {
    Rotate90 { turns: u8 },
    Flip { horizontal: bool },
    Crop { x: u32, y: u32, width: u32, height: u32 },
    Straighten { tenths: i16 },
    Resize { width: u32, height: u32, filter: Filter },
    Annotate { shapes: Vec<Shape>, svg: String },
    Adjust(Adjustments),
    Watermark(Watermark),
}

/// The source's size, its operations, the size after each one, and how
/// many are in effect; the rest can be redone.
pub struct Document { source: (u32, u32), ops: Vec<Op>, sizes: Vec<(u32, u32)>, applied: usize }
```

The app holds one `Document` per image being edited (`app/src-tauri/src/edits.rs`)
and renders it from the decoded source.

### 5.6 Concurrency

- I/O and orchestration run on Tauri's async runtime.
- CPU-heavy work (decode, resize, stitch, upscale, OCR) runs on Tauri's
  blocking thread pool (`spawn_blocking`), so it never blocks I/O or the UI;
  pixel loops inside `picos-core` spread over cores with `rayon`.
- Long tasks (batch, model downloads, OCR, AI upscale, updates) report
  progress over a channel and stop through a cancel command of their own,
  which sets the task's cancellation flag. Starting a newer OCR or upscale
  run cancels the one still running.

### 5.7 Persistence

| Data | Location | Format |
|---|---|---|
| Settings | OS config directory, `settings.json` | JSON with `"version": 1`. Loading is lenient per field: a missing or invalid field (unknown value, wrong type) falls back to its default and numbers are clamped, without losing the other fields; a file that is not a JSON object is kept as `settings.json.bad` and defaults are used. Written atomically. |
| Recent files | OS data directory, `recent.json` | `{ "version": 1, "paths": [...] }`, newest first, deduplicated, capped at 20. Paths that no longer exist stay (a removable drive may come back) but are not offered. Written atomically. |
| Thumbnail cache | OS cache directory, `thumbnails/` | One file per thumbnail (longest side 256 px; JPEG at quality 80, or PNG for images with alpha — the `image` crate encodes WebP only losslessly), named by a BLAKE3 hash of the path, size, modification time, side, and a cache-format version. 128 MB budget; over it, the least recently used files go until 90 % is left, with each file's modification time recording its last use so the order survives restarts. |
| Models | OS data directory, `models/<id>/<version>/` | ONNX Runtime, dictionaries, and ONNX models, each checked against the size and SHA-256 compiled into the app (`picos_ai::models::Catalog`); a `.verified` marker records a checked artifact |

Every write goes to a temporary file that is flushed, then renamed over
the old one. Setting `PICOS_PROFILE_DIR` moves all of the above, the
webview's own data on Windows and Linux, and saved screenshots into
`$PICOS_PROFILE_DIR/{config,data,cache,webview,screenshots}`; tests,
benchmarks, and the end-to-end suite use it so they never touch the
user's profile. WKWebView on macOS ignores the webview part.

## 6. Subsystems

### 6.1 Viewer pipeline

```mermaid
sequenceDiagram
  participant UI as Svelte viewer
  participant R as Rust (commands)
  participant P as picos:// protocol
  UI->>R: open_image(path)
  R->>R: probe: format, size, orientation, profile
  R-->>UI: OpenedImage { id, path, name, info, webviewNative }
  UI->>P: GET picos://img/{id}/display (fits the window)
  P-->>UI: bytes (decoded off the JS main thread)
  UI->>P: GET picos://img/{id}/full (or tiles for Rust-decoded formats) when zoom exceeds the display size
  UI->>P: GET the neighbors' (±2) display renditions, which Rust keeps in its memory cache
```

1. **Probe.** Rust reads the header only: format, dimensions, EXIF
   orientation, and whether a GIF or WebP is animated (a GIF's block
   structure is walked for a second image without decoding it; a WebP's
   VP8X header carries an animation flag). The info panel's details (EXIF,
   color profile, channels, frame count) come from a separate
   `image_metadata` command, read only when the panel is open.
2. **Transport.** Formats every supported webview decodes natively (JPEG,
   PNG, GIF, WebP, BMP, ICO) are served as their original bytes. Everything
   else (TIFF, AVIF, JPEG XL, RAW, and HEIC) is decoded in Rust and served
   as JPEG at quality 90, or as a fast-compression PNG when the image has an
   alpha channel. AVIF is decoded in Rust on every OS
   (`avif-decode` over `rav1d`): WKWebView (macOS 27.2) and WebView2 (158)
   decode it, but Ubuntu 22.04's WebKitGTK is built without it **[verified,
   [p0.md](perf/p0.md)]**, and thumbnails and metadata need a Rust decoder
   anyway. AVIF grids, image sequences, and files whose main brand is not
   `avif` are not supported (`avif-parse` refuses them); the `clap` crop is
   ignored. picos reads AVIF's `irot`, `imir`, and `colr` boxes itself,
   because neither crate does. On Linux a still WebP with an embedded
   color profile is decoded in Rust too (item 7). An animated GIF or WebP
   is always served as its original file, even when it is larger than the
   window, so the webview plays it. In P0, raw RGBA
   drawn through `createImageBitmap` was only 6 % faster for a 24 MP TIFF on
   WebView2 while moving 65 % more bytes, so PNG keeps a single `<img>` path
   for every format at display size ([measurements](perf/p0.md)). On
   WKWebView raw was 9.5× faster for the whole TIFF (33.5 ms against
   286 ms), halved its display rendition (23 ms against 47.5 ms as JPEG),
   and saved about 4 ms per tile, which reopens that choice for macOS.
3. **Display rendition first.** The first bytes shown fit the window at the
   device pixel ratio, so a 50 MP photo appears as quickly as a small one.
   Full resolution loads only when zooming past that size. In P0 the
   rendition reached the screen in 154 ms against 132 ms for the original
   24 MP JPEG, but the original costs the webview a 96 MB bitmap instead of
   about 10 MB, so the rendition stays. Decoding JPEGs at reduced scale
   (`jpeg-decoder`'s 1/2 to 1/8 IDCT scaling) was measured in P1 and was no
   faster than zune-jpeg's full decode plus Lanczos3, so display renditions
   do not use it; thumbnails do, for its memory (item 11,
   [p1.md](perf/p1.md)).
4. **Full resolution.** Zooming past the display rendition swaps in the
   original for formats the webview decodes. Formats decoded in Rust get
   512-pixel tiles of the visible region instead, cut from the decoded image
   that Rust keeps until the user moves on: a 24 MP TIFF reached full
   resolution in 112–116 ms instead of 605–613 ms. For JPEG, tiles were
   about 40 ms slower and did not lower total memory, even at 100 MP
   ([measurements](perf/p1.md)). On WKWebView the swapped-in original is
   decoded again, synchronously on the page's main thread, the first time
   it is painted, although the viewer awaited `img.decode()`: a 24 MP JPEG
   blocks about 110 ms ([p0.md](perf/p0.md)).
5. **Zoom and pan** use CSS transforms on `<img>` or `<canvas>`, not WebGL
   (see §3). Modes: *fit* (never enlarges past 100 %), *fill* (covers the
   window, cropping the longer side), and 1:1; `0` and the HUD's fit button
   fit, and fill when the image already fits. Fill stays on from one image
   to the next, and both modes hold while the window resizes. A wheel,
   mouse or two-finger trackpad scroll alike, pans the image as a scroll
   moves a page, as in Preview (decided in P1; a webview cannot tell a
   trackpad from a mouse wheel, so they act the same). Ctrl or ⌘ + wheel
   zooms around the cursor, a mouse notch by about 20 %; a trackpad pinch
   arrives as Ctrl + wheel in WebView2, and as WebKit's gesture events in
   WKWebView, with no Ctrl + wheel alongside **[verified on macOS 27.2
   with magnify events posted through the system's event tap,
   [p1.md](perf/p1.md)]**; in WebKitGTK the pinch is **[to verify]**: on
   Ubuntu 24.04 (X11, 2026-12-11) only a mouse was tried, whose wheel
   panned at 100 % and whose Ctrl + wheel zoomed around the pointer, two
   notches from 100 % to 67 % **[verified]**. Two
   fingers on a touchscreen pinch and pan. Double-click toggles fit and
   1:1. A released pan glides on and slows down (speed falls to 1/e every
   325 ms), stopping at the image's edges; with the OS's reduce-motion
   setting it stops at once.
6. **Caching.** A memory LRU of decoded renditions with a 256 MB budget
   (`CACHE_BUDGET_BYTES`), plus the disk thumbnail cache (§5.7). The viewer
   decodes one display rendition at a time and always ends on the newest
   image: images skipped past while one decodes are never decoded, and a
   decode already running finishes and is dropped. After an image shows,
   its neighbors ±2 are decoded ahead ([measurements](perf/p1.md)).
7. **Color.** The webview applies embedded ICC profiles; picos does not
   convert colors itself. WKWebView on macOS 27.2 and WebView2 158 on
   Windows do so for JPEG, PNG, WebP, and AVIF, matching LittleCMS within
   3 levels; Ubuntu 22.04's WebKitGTK does so for JPEG and PNG but ignores
   profiles in WebP **[verified, [p0.md](perf/p0.md)]**, and WebKit's WebP
   decoder on `main` still reads no profile (checked 2026-12-08). So:
   - Every JPEG and PNG that Rust encodes (display renditions, the full
     image, tiles, and thumbnails) embeds the source file's profile when it
     describes RGB pixels (`render::Decoded`). Gray and CMYK profiles do
     not fit the 8-bit RGB copy and are dropped. A TIFF's profile is read
     by picos itself (`icc::tiff_profile`): the `image` crate (0.25.10)
     reads it back wrong, so tagged TIFFs showed as sRGB until 2026-12-08.
   - On Linux a still WebP with such a profile is decoded in Rust, like
     TIFF (`ImageInfo::webview_native`), and its renditions carry the
     profile to WebKitGTK as JPEG or PNG.

   The webview then maps the profile to the screen, so a wide-gamut photo
   keeps its colors on a wide-gamut display, which converting to sRGB in
   Rust would have clipped (and it would have needed LittleCMS). The
   end-to-end suite checks both cases with a profile that swaps red and
   blue **[verified on Windows, and in CI on Ubuntu 22.04's WebKitGTK and
   on macOS, at `a735084`]**. Limits: an
   animated WebP with a profile still plays in WebKitGTK, its colors read
   as sRGB; copied images (the clipboard takes bare pixels) and the bench's
   raw RGBA renditions carry no profile; and AVIF colors given only as
   `nclx` code points, without an ICC profile, are not converted. On
   Ubuntu 24.04 (X11, 2026-12-11), with no wide-gamut screen at hand (the
   display had no colord profile), a Display P3 WebP and the same photo as
   a P3 JPEG showed within 0.4 levels of each other on average (95th
   percentile 1), at fill and at 100 %, and the WebP within 0.1 of GNOME's
   Image Viewer (signed mean; 95th percentile 4, from resampling), while
   the same WebP without its profile differed (blue's 95th percentile
   16–19 levels) **[verified on an sRGB screen]**.

   Copying a large image works on X11 through GTK (`files.rs`): on an X11
   display picos encodes the PNG itself and offers it as `image/png`
   (`gtk_clipboard_set_with_data`), and GTK sends data too large for one
   X request in parts (`INCR`); elsewhere the clipboard plugin takes the
   pixels as before. At `56024f4` the plugin's `arboard` sent no parts,
   and `Mod+C` on a 4032 × 3024 iPhone JPEG offered `image/png`, but no
   paste ever completed (GTK gave up after 30 s, and `xclip` hung too),
   while smaller images, up to 2304 × 1728 (an 8.7 MB PNG), pasted; the
   X server's largest request is 16,777,212 bytes. **[verified on Ubuntu
   24.04, X11, 2026-12-11]**: a GTK paste (`Gtk.Clipboard.wait_for_image`)
   of the same photo now got 4032 × 3024 in 0.26 s, the clipboard
   offering `TIMESTAMP`, `TARGETS`, `MULTIPLE`, and `image/png`. The
   pastes were made through GTK, not in GIMP or LibreOffice.
8. **SVG** files are not opened; picos makes SVG only for annotations and QR
   codes, and the webview shows those through `<img>`, where scripts do not
   run.
9. **Rotate and flip** change the view only, never the file; every image
   opens upright. The orientation is quarter turns plus a mirror, applied as
   a CSS `matrix()` after the view's translate and scale, so zoom, pan, fit,
   fill, and tiles all work on the turned image
   (`features/viewer/orientation.ts`). A turn keeps the fit or fill mode, or
   else the zoom and the point at the window's center. Saving a rotation
   uses the edit document's `Rotate90` and `Flip` operations (§6.2). On
   Ubuntu 24.04 with NVIDIA's driver (X11, 2026-12-11, at `56024f4`), a
   JPEG with EXIF orientation 3 showed a light vertical line 1 px wide
   across the image at fit and fill sizes, not at 100 %, on two photos;
   with WebKitGTK's DMABUF renderer off (`WEBKIT_DISABLE_DMABUF_RENDERER=1`)
   it was gone **[verified]**. Probably a seam of that renderer when a
   layer is turned 180° (not traced). picos now turns that renderer off
   at launch where NVIDIA's driver is loaded (§9), but whether the line
   is gone as shipped was not re-checked: a script looking for it found
   no line with the renderer off and none with it forced on either, so
   it could not see the line at all **[to verify]**.
10. **Full screen** hides the title bar and the filmstrip, and the pointer
    with the HUD when it rests; the title bar slides in while the pointer
    is at the top edge, and on macOS also once it comes within the bar's
    height from below (§7.2). Leaving full screen gives the page the
    keyboard again. `Esc` leaves. The slideshow enters full screen
    (and leaves it when it entered it), advances every
    `slideshowSeconds` (Settings, 2–60 s, default 4) counted from when each
    image reaches the screen, wraps at the end of the folder, pauses on
    `Space`, and stops on `Esc` or when full screen ends.
11. **Filmstrip and thumbnails.** The filmstrip (72 px, along the bottom)
    lists the folder from `list_folder`, whose entries carry a thumbnail ID
    per file version, served by `picos://…/thumb/{id}` from the disk cache
    (§5.7); a cell never asks again for an ID that failed, and a file whose
    thumbnail failed for want of a codec gets a new ID at the next listing
    (HEIC in the table below). It is virtualized, mounting only the
    visible cells plus four on each side, and a cell asks for its thumbnail
    only once scrolling has settled for 120 ms or it has been on screen for
    150 ms. Rust generates at most max(1, min(3, cores / 2)) thumbnails at
    once and merges concurrent requests for the same one. An 8-bit gray or
    color JPEG is decoded at the smallest DCT scale that still covers its
    256 px fit (1/8 for a 24 MP photo), into about 2 MB instead of 80 MB,
    which took picos's peak while the filmstrip fills from 242 MB to
    17–19 MB; other JPEGs (CMYK, 12-bit, lossless) and other formats are
    decoded in full ([p1.md](perf/p1.md)).
12. **Info panel** (280 px, at the right): file (name, kind, dimensions,
    size, modified, folder), camera, exposure, date taken, color (profile,
    channels, bit depth, alpha), animation frames, GPS location, artist,
    copyright, software; empty sections are hidden. It keeps the previous
    image's details until the new ones arrive, and after 200 ms shows the
    new file's basics alone. EXIF comes from `kamadak-exif`; the ICC
    profile's description is parsed by picos (`desc` in version 2, `mluc`
    in version 4).

| Format | Decoder | Phase |
|---|---|---|
| JPEG, PNG, GIF (animated), WebP (animated), BMP, ICO | Webview (Rust for thumbnails and edits) | P1 |
| TIFF | Rust (`image` crate) | P1 |
| AVIF | Rust (`avif-decode` over `rav1d`, BSD) | P1 |
| JPEG XL | `jxl-oxide` (pure Rust, MIT OR Apache-2.0), with `moxcms` for color: the codestream's orientation applied, the first frame of an animation, 16 bits per channel for deeper or floating-point samples, HDR (PQ, HLG) tone-mapped into Display P3, EXIF and XMP from the container's boxes. Lossy (XYB) pixels in a color space other than sRGB, named or as an embedded ICC profile, are rendered by `jxl-oxide` into linear sRGB as floating point, colors outside sRGB kept as values below 0 or above 1, and converted by `moxcms` (its `extended_range` feature) into the file's profile: rendering into that profile directly, `jxl-oxide` 0.12.6 first fits the colors into sRGB's gamut, which left a lossy `cjxl -d 1` file with P3 primaries up to 103 levels duller than macOS's ImageIO. Since, its 8 saturated patches decode within 1 level of ImageIO and show within 1 level of Preview on macOS 27.2 (n = 1, 2026-12-10); a lossy file whose profile has sampled curves is still clipped to sRGB, and an HDR lossy file still goes through `jxl-oxide`'s fit. From the `.deb` on Ubuntu 22.04 (2026-12-11) a `.jxl` showed its thumbnail in the filmstrip and opened upright as "JPEG XL image", 4032 × 3024 **[verified]** | P5 |
| HEIC / HEIF | The OS's own decoder through `picos-oscodec`, the one picos crate that allows `unsafe` (its FFI); none ships in picos (decided 2026-12-09). Files are told apart by their `ftyp` brands: an HEVC major brand (`heic`, `heix`, `heim`, `heis`, `hevc`, `hevx`, `hevm`, `hevs`), or `mif1`/`msf1` with an HEVC brand or `avif` among the compatible ones; a major brand of `avif` stays AVIF, and other ISO base media files are refused. picos reads the container itself (`heif.rs`, sharing AVIF's item properties): the primary picture's size after its `clap` crop, `irot`/`imir` as the orientation (the EXIF orientation is ignored, as HEIF requires), the `colr` ICC profile, `pixi` depth, alpha from `auxC`, and the codec from the item types (a grid's from its tiles); EXIF from the `Exif` item through `kamadak-exif`, also into exported copies; no XMP. Only `ftyp` and `meta` are read to probe, never the pictures. **Windows:** WIC's HEIF decoder (Microsoft's HEIF Image Extensions), which decodes HEVC with the HEVC Video Extensions, applies `clap`, `irot`, and `imir` itself, and leaves pixels in the color space of the file's ICC profile without reporting it (picos applies the container's); a wide-gamut `nclx` (P3, BT.2020) it converts into sRGB itself. It reports every HEIC as 32bpp BGR, 10-bit ones included, so pictures come as RGB/RGBA8 (deeper integer formats would come as 16 bits). At 8 bits it turns HEVC YCbCr into RGB with the BT.709 matrix whatever the file signals, for most color descriptions: a BT.601 file whose `nclx` primaries are BT.709 or unspecified, whose ICC profile is sRGB, moxcms's Display P3, or the red–blue swap test profile, or that has no `colr` box, shows pure red as (255, 25, 0), as Windows Photos does ([libheif#1554](https://github.com/strukturag/libheif/issues/1554)); libheif writes such files by default (`nclx` 1/13/6). Apple's Display P3 profile, which iPhones embed (three photos checked, 45–49 dB from libheif's decode), and a P3 or BT.2020 `nclx` get the signaled matrix, as do 10-bit pictures: the choice follows the profile itself, not only its gamut, and the bitstream's VUI does not count. WIC offers no YCbCr planes and clips even its float output to 0–1, so picos undoes the conversion afterwards (decided 2026-12-09): for an 8-bit HEVC picture whose `nclx`, else whose VUI (`hevc.rs`), names the BT.601 matrix, it asks WIC which matrix it uses for the file's `colr` properties, by decoding the embedded sample below (coded with BT.601, in known colors) with those properties in place of its own, once per distinct set; if the answer is BT.709, it turns the pixels back into YCbCr with BT.709 and out with BT.601, one 3 × 3 matrix on RGB in steps of 2⁻¹⁴. Colors WIC did not clip come back within 1; clipped ones only partly (pure red comes back (235, 3, 3)). A 12-megapixel libheif file then comes out 52.8 dB from libheif's decode instead of 28.0, in a few milliseconds more; iPhone photos are left as WIC gives them (all checked 2026-12-09). Whether the HEVC decoder is installed is learned by decoding a 64 × 48 HEIC embedded in picos, as WIC opens and sizes an HEIC without it and fails only for its pixels (`0xC00D5212`). **macOS:** ImageIO, drawn into a bitmap context in the picture's own color space, whose ICC profile goes with the pixels; the orientation ImageIO reports is applied by picos **[to verify on a Mac]**. **Linux:** `libheif.so.1` loaded with `libloading` when installed (`heif_init` when present, decode to interleaved RGB/RGBA, 8 or 16 bits, transformations applied by libheif, the raw ICC profile). Without a decoder, opening the file shows what to install (`codecMissing`: the HEIF Image or HEVC Video Extensions from the Microsoft Store; libheif, `libheif1` on Debian and Ubuntu and `libheif` on Fedora, or, when libheif lacks HEVC, `libheif-plugin-libde265` on Debian and Ubuntu and `libheif-freeworld` from RPM Fusion on Fedora) instead of a decode error. On Windows the message has a Get from Microsoft Store button that opens that extension's page in the Store app (decided 2026-12-09: the HEVC Video Extensions cost $0.99 there, free when the PC's maker licensed them); a failed check is not kept, so opening the image again once it is installed decodes it (with the extensions installed, picos decodes HEVC; on Windows reopening without a restart is checked only in the code). Nor is a thumbnail that failed for want of a codec: the next listing of its folder, as when an image is opened, gives that file a new thumbnail ID (`thumbnails.rs`), under which the filmstrip asks for it again, while a broken file keeps its ID and is not decoded again; `picos://` error responses carry `Cache-Control: no-store`, so the webview keeps none. Arrow keys or a click in the filmstrip alone do not list the folder again. libheif loads its plugins only at its first `heif_init`, so a decoder plugin installed after picos has loaded libheif is seen only after a restart (read in libheif's source, not run). **On Linux (2026-12-11):** on Ubuntu 24.04 `apt install libheif1 libheif-plugin-libde265`, with its recommends, installed `libaom3`, `libde265-0`, `libheif1`, `libheif-plugin-aomdec`, `libheif-plugin-aomenc`, and `libheif-plugin-libde265`, after which, without a restart, both iPhone HEICs opened upright (3024 × 4032 and 2566 × 3313) as "HEIF image" with Display P3 in the info panel **[verified]**. At `56024f4` their thumbnails then stayed blank until picos restarted: the filmstrip's cell marked a failed thumbnail failed for good and kept that across listings, the file keeping its thumbnail ID, hence the new ID above. **[verified on Ubuntu 24.04, X11, 2026-12-11, the new `.deb` in a container]**: without libheif the viewer said to install it ("libheif1 on Debian and Ubuntu, libheif on Fedora"), and the filmstrip showed a broken-image mark for the three HEVC files (the AV1 one, which picos decodes, its thumbnail); after the same `apt install`, without a restart, Open on the HEIC showed it (2566 × 3313, "4 of 4") and all four thumbnails. With `libheif-plugin-libde265` removed and picos restarted, the viewer said libheif had no HEVC decoder, naming `libheif-plugin-libde265`. On Ubuntu 22.04 (libheif 1.12, HEVC built in) an iPhone HEIC opened upright, within 0.2 levels per channel on average of GNOME's Image Viewer, and a 10-bit gradient from `heif-enc -b 10` showed no banding, its ends within 1 level of Image Viewer's **[verified]**. Fedora 45's own libheif (1.23.7, which came with the `.rpm`) has no HEVC decoder (`openh264dec` only), so an HEIC there showed the message for a missing HEVC decoder; with RPM Fusion's `libheif-freeworld` all three files opened upright and the gradient was smooth **[verified]**. At `56024f4` that message named only the Debian and Ubuntu package; it now also names `libheif-freeworld` from RPM Fusion for Fedora, in English and Chinese, a change of text not run on Fedora. An AV1 `.heif` from `heif-enc -A`, whose major brand is `avif` and which picos therefore reads as AVIF, opened on Ubuntu 22.04 and Fedora, and had its thumbnail on Ubuntu 24.04 without libheif. Files' Open With was not tried for `.heic`. **AV1 pictures** in HEIF are decoded by `avif-decode`, as AVIF files are, on every OS: WIC's HEIF decoder turns AV1 YCbCr into RGB with the BT.709 matrix whatever the file signals (pure red coded with BT.601, as libavif writes by default, comes out (255, 26, 0); blue (0, 15, 255); lime (0, 215, 0)) and offers no YCbCr planes (`IWICPlanarBitmapSourceTransform`) to convert correctly. HEIF exports but is never saved over, Remove Metadata refuses it, and Batch and PDF read it through the same decoder | P5 |
| RAW (display only): DNG, CR2, CR3, NEF, ARW, ORF, RW2, PEF, SRW, RAF | The largest JPEG preview the camera embeds, by the pixel count of its own frame header, read in Rust (`raw.rs`); no sensor decoding (decided 2026-12-09). TIFF-based files are walked from IFD0 through the IFD chain, `SubIFDs`, and the EXIF IFD for `JPEGInterchangeFormat`, single JPEG strips (compression 6 or 7; lossless JPEG, which holds sensor data, is skipped), and Panasonic's `JpgFromRaw`; maker notes are not read, except Olympus's camera settings, where an ORF keeps its only large preview. A RAF's header points at its JPEG; a CR3's JPEGs are its `THMB` and `PRVW` boxes and its first track's sample (the camera's full-size JPEG). The orientation is the RAW's own (IFD0, a CR3's `CMT1`), else the preview's. Size and kind in the info panel are the preview's ("Canon CR3 (preview)"). NEF, ARW, PEF, SRW, and DNG start like any TIFF, so their extension tells them apart (a DNG also by `DNGVersion`). A file without such a preview says so instead of a decode error. EXIF is the RAW's (TIFF IFDs; a RAF's JPEG; a CR3's `CMT1`, `CMT2`, `CMT4`), copied into exports without the maker note. Exported, never saved over. **[verified on Ubuntu 22.04, from the `.deb`, 2026-12-11]**: a CR3, a NEF, and an ARW showed their thumbnails in the filmstrip and opened upright as "Canon CR3 (preview)" (5472 × 3648), "Nikon NEF (preview)" (8256 × 5504), and "Sony ARW (preview)" (1616 × 1080, the size of the preview that ARW embeds), with camera, lens, and exposure; Ubuntu 24.04's shared-mime-info knows all three types and `image/jxl` | P5 |

### 6.2 Editing model

- An open image is a `Document`: its source plus an ordered list of `Op`s
  (§5.5). Undo and redo move a cursor through that list.
- **Preview and export share one path.** Each state of the document is
  decoded at full resolution from the file (cached per file in
  `edits.rs`) with the operations applied; the viewer shows renditions
  and tiles of that, and export encodes it. So the preview is what export
  writes, which `exported_copies_show_as_the_preview_did` checks by
  reopening copies. While the adjust or watermark tool is open, it
  previews on a copy fitted to the screen instead, with the same code
  (§6.10, "Light adjustments").
- **Save semantics.** Export (`Mod+Shift+S`) writes a new file and is the
  default: a sheet picks the format (JPEG, PNG, lossless WebP, TIFF), the
  JPEG quality (92 to start), and whether to keep metadata, then the
  native save dialog picks the place, offering `name-edited.ext` beside the
  original. Save (`Mod+S`) writes the edits over the original, in its own
  format (only JPEG, PNG, WebP, and TIFF; GIF, BMP, ICO, AVIF, JPEG XL,
  HEIF, and RAW files can only be exported), and
  only after a confirmation, which a "Don't ask again until picos quits"
  box turns off for the session. Every write goes to a temporary file in
  the same directory and is then renamed over the target, so a crash never
  leaves a half-written file. A new file gets ordinary permissions; a
  replaced one keeps its permissions, its creation date (Windows, macOS),
  and its extended attributes (macOS, Linux), which hold Finder tags and
  comments (`write_image_file`). When the OS refuses the write (on
  Windows a file open in another app or marked read-only, on macOS a
  locked file, anywhere a folder that can't be written), picos says so
  instead of showing a generic failure. After Save, picos opens the file
  again, out of edit mode. **[verified on Ubuntu 24.04, X11,
  2026-12-11]**: on ext4 a copy with mode 664 and `user.xdg.tags=test`,
  cropped and saved with Replace, was still 664 with `user.xdg.tags`
  still `test`, as a new inode (the rename); on FAT and on exFAT, from
  loop-mounted images with GNOME's automount options rather than a USB
  stick, Save replaced the file (its new orientation, a new modification
  time) and left no `.tmp` file beside it.
- **Metadata.** Copies keep EXIF and XMP by default (EXIF through the
  encoders of the `image` crate, XMP added with `img-parts`), tagged
  upright because the pixels are, and without the EXIF thumbnail, which
  shows the unedited image. Stripping removes both; the ICC profile is
  always kept, since it says what the pixel values mean. TIFF copies keep
  only the profile. An XMP packet too large for one JPEG segment is left
  out (picos writes no extended XMP).
- **Turned-only JPEGs.** When every operation is a quarter turn or a flip
  and the copy stays a JPEG with its metadata, picos composes them with
  the current EXIF orientation and writes the new tag (and XMP's
  `tiff:Orientation`), leaving the scan byte for byte as it was, so no
  quality is lost. A JPEG without EXIF gets a minimal one; EXIF without an
  orientation entry is encoded again instead, as picos does not rebuild
  EXIF structures. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: an
  iPhone JPEG tagged 6, turned right once more and saved with Replace,
  read "Rotate 180" in `exiftool`, its size the same to the byte
  (6,992,901 bytes) and its scan, everything after the last SOS marker,
  byte-identical (MD5).
- **Edit mode.** `E` or the title bar's edit button (✎) replaces the info
  panel with the edit inspector: undo and redo, the tools, the history of
  operations, Revert to Original, and Done. In edit mode, turning and
  flipping (keys, ⋯ menu, the HUD's ⟳) add operations to the document
  instead of turning the view; browsing to another image and moving to the
  trash are off until Done or `Esc`. Leaving keeps the document, so its
  operations are still there the next time the image is edited in the
  session. Each state of the document is shown through a registry ID of its
  own, so the viewer, renditions, tiles, and copy work on it unchanged.
- **Crop and straighten.** `C`, or the edit inspector's Crop button, opens
  the crop tool over the image as edited so far: a frame with corner and
  edge handles, aspect presets (free, original, square, 16:9, 4:3, 3:2,
  5:4, each landscape or portrait), and a straighten slider (±45° in
  tenths). Straightening turns the image live and zooms it so the frame
  stays covered, as the result will be: `Op::Straighten` keeps the largest
  centered rectangle with the image's proportions. Enter or Apply adds the
  straightening and the crop together (`edit_crop`; a step that changes
  nothing is left out), and `Esc` or Cancel leaves the document as it was.
  Opening the tool again right after takes those steps back and shows
  them, so they are changed rather than stacked (which would resample
  twice); Cancel puts them back as they were.
  The UI sends the crop as fractions of the straightened image and Rust
  rounds it to pixels, so both always agree on the size.

### 6.3 Resize

Classic resizing uses `fast_image_resize` (Lanczos3 default; bilinear,
Catmull-Rom, and nearest for pixel art). Inputs: exact pixels, percent, or
long edge, with aspect lock. AI upscaling is a separate tool (§6.8).

The Resize tool (`Mod+Alt+I`, or the edit inspector) takes over the
inspector: a Pixels / Percent / Long Edge switch, the fields for that
mode (width and height are linked while Keep Proportions is on), the
resampling filter, and the size it will produce. A size Rust would refuse
(a side outside 1 to 65,535 pixels, or more than 2²⁸ pixels in all) shows
why and disables Apply. Enter applies; `Esc` cancels, from a field too.

### 6.4 Annotate

- **One operation per use of the tool.** `A`, or the edit inspector's
  Annotate button, opens the annotate tool over the image as edited so far;
  Apply adds everything drawn as one `Op::Annotate { shapes, svg }`, and
  Cancel adds nothing. Opening the tool right after takes that operation
  back and shows its shapes again, so annotations stay editable (as the
  crop tool does with its steps). Inside the tool, `Mod+Z` and
  `Mod+Shift+Z` undo and redo the drawing itself.
- **Shapes** are stored in pixels of the image they are drawn on, as
  numbers that may have fractions, and serialize with a `kind` tag. Colors
  are `#rrggbb`; `stroke` is a line width in pixels.

  | `kind` | Fields | Drawn as |
  |---|---|---|
  | `line`, `arrow` | `from`, `to`, `color`, `stroke` | A straight line; an arrow adds a filled head at `to` |
  | `rect`, `ellipse` | `rect`, `color`, `stroke`, `fill` | An outline, or filled when `fill` |
  | `pen`, `highlighter` | `points`, `color`, `stroke` | A freehand path with round joins; the highlighter's is five times as wide and 40 % opaque |
  | `text` | `at` (top left), `text` (lines split at `\n`), `color`, `size` (font size) | Inter SemiBold, falling back to system fonts for other scripts |
  | `badge` | `center`, `number`, `color`, `radius` | A filled circle with its number in white |
  | `redact` | `rect`, `mode` (`solid`, `pixelate`, `blur`), `cell` | Replaces pixels (below) |
  | `magnifier` | `source`, `target`, `radius`, `zoom`, `color`, `stroke` | A disc at `target` showing the area around `source` enlarged `zoom` times, with a ring around each and a line between them |

  A point is `{ "x": …, "y": … }` and a rectangle `{ "x", "y", "width",
  "height" }`.
- **Order.** Redactions go first, then the magnifier discs, then every
  other shape in the order drawn. So nothing drawn covers what a redaction
  should hide only by sitting on top of it, and a magnifier shows the
  redacted image, never what a redaction hid.
- **One drawing, two renderers.** The UI turns the shapes into one SVG
  document the size of the image (`svg`): every shape but the redactions
  and the magnifier discs, whose rings and connecting lines it does draw.
  The webview shows that SVG live over the image; export renders the same
  text with `resvg` 0.51 (Apache-2.0 OR MIT), on `tiny-skia`, with the
  bundled `Inter-SemiBold.ttf` (Inter 4.1, OFL) registered as "Inter" and
  the system's fonts as fallback, so the result does not depend on the
  webview. The webview loads the same font file under the same name. The
  SVG may not load anything: Rust renders it with external resources
  turned off. Colors are drawn as sRGB values over the image's pixel
  values, so on an image with a wide-gamut profile they come out more
  saturated than in the preview. A pixel-diff test compares the webview's
  rendering with the export for every tool.
- **Redaction** permanently replaces pixels in the exported file. The
  rectangle is widened to whole pixels and split into square cells of
  `cell` pixels from its top-left corner (cut short at its right and bottom
  edges). `solid` makes every pixel opaque black; `pixelate` gives each
  pixel the mean of its cell; `blur` interpolates bilinearly between the
  cell means at the cells' centers. Pixelate and blur therefore depend
  only on the cell means, never on single pixels, which a test checks. The
  default is a solid box, because pixelated or blurred text can sometimes
  be recovered from the means; the UI says so when the user picks either.
  The EXIF thumbnail, which would show the image unredacted, is already
  dropped from every copy (§6.2).
- **Magnifier discs** sample the redacted image bilinearly at
  `source + (p − target) / zoom` for each pixel `p` within `radius` of
  `target`, with one pixel of soft edge.
- **Pixel types.** A gray image becomes RGB of the same depth, so colors
  stay colors; 16-bit and floating-point images stay as they were.
- **Preview.** The tool draws the image fitted to the stage, then the
  redactions and magnifier discs on a canvas from the displayed image (the
  same steps at screen size), then the SVG on top. Style (color, line
  width, text size, fill, redaction mode) is set in the edit inspector,
  which the tool takes over as crop and resize do, instead of a popover.
  The colors are Apple's six system colors, black, white, and any other
  from the color picker (§7.4). Line width, text size, and a magnifier's
  zoom are sliders, and each shows the selected shape's value. Line width
  runs in the image's pixels from 1 pixel to 20 units and starts at 4
  units, where a unit is a pixel per 600 pixels of the image's long side
  (at least one), so a new line looks alike on a screenshot and on a
  photo; the highlighter's value is its stroke, five times the pen's. Text
  size runs from 6 pixels to 100 units and starts at 20, a badge's radius
  being three quarters of it; zoom runs from 1.5× to 8× in tenths and
  starts at 2× (Rust takes 1× to 16×). A selected shape follows the picker
  or a slider as it moves, and one pick or drag is one step of the tool's
  undo: the changes join the step its first change made until anything
  else changes the drawing. A value typed after a right-click on the
  number (§7.4) is a step of its own. **[verified on macOS 27.2,
  2026-12-11, posted trackpad-path events]**: on a 4032 px wide photo an
  arrow thickened while the Line Width slider was dragged (27 → 86 px)
  and one ⌘Z put it back; a typed 1 drew a 1 px line; with the pen at
  1 px the highlighter read 5; Text Size and Zoom are sliders, and a 4
  typed on the zoom's number set the selected magnifier to 4×.
  **[verified on Ubuntu 24.04, X11, 2026-12-11]**: on an iPhone photo an
  arrow thickened while the Line Width slider was dragged (95 px at the
  end) and one Ctrl+Z put it back; a typed 1 drew a 1 px line; with the
  pen at 1 px the highlighter read 5; Text Size is a slider (48 px), and
  a 4 typed on a magnifier's 2× set it to 4×, its content growing. Fast
  pen and highlighter strokes reached the pointer in a capture taken
  before the button was released, and a pixelate redaction showed 90 ms
  after the drag ended. Text typed through IBus (Cangjie5) landed in the
  text box, and after Apply the Chinese was drawn, probably in Noto Sans
  CJK SC, the one family of the text's list with Chinese that was
  installed (not traced).

### 6.5 Screenshot

```mermaid
sequenceDiagram
  participant K as Shortcut (in picos or system-wide) / title bar button
  participant R as Rust
  participant O as Overlay windows (one per monitor)
  participant E as Annotate editor
  K->>R: capture requested
  R->>R: capture every monitor now (xcap) = frozen frame
  R->>R: list windows and their bounds (for snapping)
  R->>O: show frozen frame, borderless, always on top
  O->>O: user drags a region or clicks a window
  O->>R: selection in physical pixels
  R->>E: cropped image opens in annotate
  E->>R: copy / save / pin / scan QR / OCR
```

- **Capture** uses `xcap` 0.9.11 (Apache-2.0), which supports macOS, Windows,
  and Linux X11 and Wayland **[verified]**. Capturing before the overlay
  appears means picos never captures its own overlay and the screen cannot
  change under the selection. picos's other windows are captured as they
  are: picos does not hide itself first, so a screenshot can show picos
  (decided 2026-12-11). picos builds a copy of xcap without its
  Wayland video recorder (`vendor/xcap`, its changes in `PICOS.md`): the
  recorder alone links PipeWire, whose Rust bindings need PipeWire 1.0
  headers that Ubuntu 22.04 (0.3.48), the Linux build base (§9), lacks
  **[verified]** (decided 2026-12-09).
- **Coordinates.** Each monitor has its own scale factor. The overlay works
  in logical pixels and converts the selection to physical pixels per
  monitor before cropping. On macOS 27.2 (2026-12-10) a 400 × 300 pt drag
  saved exactly 800 × 600 px of that area, without picos. On X11 the
  overlay asks GTK to be full screen on its monitor (`present_on_x11` in
  `capture.rs`), since mutter keeps an ordinary window in the work area:
  at `56024f4`, at GNOME's 200 % (`Xft.dpi` 192, one 5120 × 2880
  framebuffer), it placed the overlay beside the dock and below the top
  bar (at 132, 64, 4988 × 2816), maximized, so the frozen frame, drawn
  from the overlay's corner, showed a second top bar and dock inside the
  real ones and lost its right 132 and bottom 64 pixels. And on Linux
  xcap divides a monitor's position and size by the display's scale
  (`Xft.dpi` / 96 on X11) but gives windows in physical pixels, so
  `place`, taking the image's width over the monitor's as the scale,
  outlined every window at twice its size and offset at 200 % (hovering
  picos, 2240 × 1520 at 182, 114, outlined "4480 × 2652", and a click
  kept that rectangle); windows are now placed from the monitor's
  physical origin, one image pixel to a pixel (`window_units` in
  `picos_capture`, with a unit test). **[verified on Ubuntu 24.04, X11,
  2026-12-11]**: the overlay lay at 0, 0, 5120 × 2880, full screen
  (`_NET_WM_STATE_FULLSCREEN`) and focused, its frozen frame lining up
  with the screen (one top bar, one dock); hovering picos outlined it in
  its place with "2240 × 1520", and a click saved a 2240 × 1520 PNG of
  picos's window. The overlays of Pick Color from Screen and Scan QR
  Code on Screen also lay at 0, 0, 5120 × 2880, full screen and focused.
  The full-screen request is X11's alone; Wayland was not run.
- **Windows offered.** macOS lists the menu bar, the Dock, and its other
  system windows above the apps' (window layer 0), and the Dock's window
  covers the whole screen, so picos offers only layer 0, as Chromium's
  window picker does (`Window::layer` in `vendor/xcap`). Before that the
  Dock was under every point: no highlight, and a click kept the whole
  screen. The overlay takes the click that makes it key
  (`accept_first_mouse`), since macOS may show it without activating
  picos, and its webview gets the keyboard when it shows. **[verified on
  macOS 27.2, 2026-12-10, posted pointer and key events]**: a Finder window
  is outlined with "1840 × 872" (920 × 436 pt) and a click keeps exactly
  that (n = 3); started while Finder was in front, the first click and the
  first drag act (n = 1 each); Esc before any click cancels. Read from
  tao's code, not checked: the overlay's always-on-top level is below the
  live menu bar and Dock, and with several monitors only the key overlay
  would show the hover **[to verify]**. picos's main window and pins are
  offered like any other window, and on macOS pins although they float
  above layer 0; its other windows never are, neither the overlays, which
  carry a title of their own, nor helper windows such as the
  single-instance plugin's on Windows (`picos_capture::Own` offers only
  picos's windows it names). xcap on Windows left out every window of
  picos's process; `vendor/xcap` lists them (`PICOS.md`). **[verified on
  macOS 27.2, 2026-12-11]**: started from the title bar with picos in
  front, the frozen frame held picos, its window was outlined at 2240 ×
  1520, and a click kept exactly that; a pin (1884 × 1280) was picked the
  same way; no overlay was ever outlined, and each screenshot opened in
  the annotate tool. The window's rounded corners came out black, not
  transparent (n = 1). On X11 (2026-12-11, at `56024f4`), with picos and
  a pin at 40 % open, both were in the frozen frame and no helper window
  showed; hovering the pin outlined picos's main window's doubled
  rectangle, the pin's own lying off at the bottom right, from the
  doubling under "Coordinates", since fixed (the pin was not hovered
  again after the fix, picos's window was); the PNG landed in the
  profile's `screenshots` folder and opened in the annotate tool, and a
  capture started from the palette held the palette still open.
- **The screen eyedropper** reuses the frozen frame, so picking a color from
  anywhere on screen works the same way on every OS.
- **Permissions.** macOS requires the Screen Recording permission; picos
  checks it before the first capture. Without it, picos asks for it and
  shows an alert that says where to turn it on, and to remove picos with −
  and allow it again if it is already on, with Open System Settings, which
  opens the Screen Recording list **[verified on macOS 27.2]**.
- **Wayland** restricts both silent capture and absolute window placement,
  so capture on Wayland goes through the desktop portal and may show the
  portal's own picker **[to verify]** in P4. The Linux checks of
  2026-12-11 ran on X11 only.
- **Starting a capture.** Take Screenshot (`Mod+Shift+X`, the title bar's
  button, the ⋯ menu, or the palette), Scan QR Code on Screen, and Pick
  Color from Screen capture the screen as it is, picos included. After a
  capture with an outcome the main window comes forward (a screenshot
  opens in the annotate tool); Cancel leaves every window where it was.
  The system's own screenshot shortcuts stay as they are. Another request
  while the overlays are open, as from the tray icon on another desktop,
  workspace, or Space, closes them and opens the new capture where the
  user is (owner, 2026-12-12; until then it brought the open overlays
  forward, which could not reach a full-screen app's Space, see "Desktops
  and Spaces"); one while the screens are described starts nothing.
  **[verified on macOS 27.2, 2026-12-12, a test build,
  n = 1 each]**, through the `start_capture` command the tray's items
  call: an Area overlay opened on picos's desktop, then a request from
  full-screen Chrome's Space, opened one overlay there and none was left
  on the desktop; Esc left Chrome in front on its Space, picos in the Dock.
  Area, Window, Scan QR, and Pick Color started from Chrome's Space each
  opened there with picos an accessory app, and Window mode offered Chrome
  as one window; a second request on the desktop replaced the first
  there. Posted clicks opened no status item's menu, picos's or another
  app's (n = 2); by hand **[verified by the owner, 2026-12-12, a
  development build]**, picos's menu opened over full-screen Chrome, its
  Take Screenshot → Area opened the overlay there and Esc left Chrome in
  front on its Space, and an overlay left open on the desktop was
  replaced by one there, none left behind.
- **No screenshot delay** (owner, 2026-12-12). A capture starts at once.
  A delay of 3, 5, or 10 s, counted down in a window of its own where the
  user was, was built and removed as not useful enough for what it took:
  a window that followed the user across desktops and Spaces, a
  system-wide Esc while it counted, and an accessory app over full-screen
  apps from its start. To capture another desktop or Space, the user
  switches there and uses the tray icon, or starts the capture first: on
  macOS it follows ("Desktops and Spaces").
- **System-wide shortcut** (Settings → General, on by default). While
  picos runs, Take Screenshot's chord, as Settings → Shortcuts binds it, is
  registered with the OS through `tauri-plugin-global-shortcut` 2.4.1
  (`hotkey.rs`; no window has its permissions). Pressed with another app in
  front, on another Windows virtual desktop or X11 workspace, or over a
  macOS full-screen app, it captures the screen as it is then, without the
  delay; pressed during the delay, it captures at once. The UI sets the
  chord again whenever the switch or the binding changes. With picos in
  front the OS still gives the press to the shortcut rather than the page,
  so Rust sends it to the main window, which dispatches it to the page as
  the key press it was (`chordKeyInit`): picos's own shortcut then runs,
  delay included, and Settings → Shortcuts can still record that chord. A
  capture never starts twice: `start_capture` starts nothing while one
  waits out the delay or captures. When the OS refuses the chord (another
  app has it) the row says so; picos may then not get the chord at all,
  even in front. On macOS `RegisterEventHotKey` refuses a key only to a
  request for it exclusively, and only while another process holds it
  exclusively, so the copy of `global-hotkey` in `vendor/` asks for it
  exclusively first, then lets go and registers it shared (its
  `PICOS.md`): an app holding the chord exclusively shows in the row, and
  it gets every press, inside picos too; one that shares it cannot be
  seen, and both act on each press.
  picos keeps to itself a chord without ⌘, Ctrl, or Alt, which would take a
  key from every app (F1–F24 and Print Screen are fine), and one ending in
  a symbol, which each keyboard layout places on another key; the row says
  so too. Wayland (`XDG_SESSION_TYPE` or `WAYLAND_DISPLAY`) gives an app no
  shortcut of its own: there the switch is off and disabled, and the row
  points to the delay. The plugin starts the first time a chord is set,
  not at launch, since on X11 its thread wakes every 50 ms. This one
  global shortcut, which lasts only while picos runs, is the exception G2
  allows (decided 2026-12-11). On macOS 27.2 (2026-12-11) registration
  and the press from another app and from another desktop work, and
  Settings → Shortcuts recorded ⇧⌘X again without starting a capture
  **[verified]**; over a full-screen app see "Desktops and Spaces". With
  a Carbon test app holding ⌃⌥⌘K (n = 1 each), plain `global-hotkey`
  registered the chord in either order, exclusive or not, so the row
  never said another app had it; a holder registered exclusively got
  every press, inside picos too, and a plain one shared each press with
  picos **[verified]**, which led to the copy above. With the copy
  **[verified on macOS 27.2, 2026-12-11, n = 1 each]**: a test app holding
  ⇧⌘X exclusively made the row read "Another app uses ⇧⌘X…", and each
  press, in Safari and in picos, went to that app alone; one sharing it
  left the usual text, and each press went to both, picos capturing at
  once from Safari and after the delay's countdown in front; with none the
  row read as usual. While any app holds a chord, Settings → Shortcuts
  cannot record it, since the press never reaches the page. Windows is
  unchecked **[to verify]**. On X11 a press of the shortcut in another
  app reaches picos on the shortcut's own X connection, so GTK has no
  time of a user action to activate the overlay with, and Tauri builds
  an unfocused window that refuses focus until its first draw: at
  `56024f4` (Ubuntu 24.04, GNOME 46, 2026-12-11, before the copy of
  `global-hotkey`) Ctrl+Shift+X with Chrome in front opened the overlay,
  but mutter only marked it as demanding attention
  (`_NET_WM_STATE_DEMANDS_ATTENTION`), and Esc went to Chrome. So on X11
  the primary overlay now accepts focus, takes the X server's current
  time (`gdk_x11_get_server_time`) as its user time, and presents itself
  with that time, as does the refocus when the shortcut is pressed again
  (`present_on_x11`). **[verified on Ubuntu 24.04, X11, 2026-12-11]**:
  with Chrome in front, in 5 of 5 runs the overlay opened full screen and
  focused (the active window "picos capture"), and Esc closed it; with
  full screen but not yet the time, 2 of 3. At `56024f4`, while
  another X client held a passive grab of Ctrl+Alt+Y on the root window
  (with and without Lock and NumLock), that client got the chord when
  Settings → Shortcuts tried to record it, and picos left recording with
  Ctrl+Shift+X kept, probably because the grab's focus change ends the
  recording (not traced): a chord another X client grabs cannot be
  recorded. Bound before the grab and picos restarted, the row read
  "Another app uses Ctrl+Alt+Y, so it works only in picos. Choose
  another in Shortcuts." **[verified]**, but with picos in front the
  press went to the grabbing client and no overlay opened **[verified
  failure, n = 1]**: a passive grab on the root window takes the chord
  from every window, picos's too, so that text was wrong on X11, and the
  current one, that picos may not get the chord, fits what X11 does.
- **Desktops and Spaces.** The overlays open where the user is, whichever
  desktop the main window is on: on X11 they are built on every workspace
  (sticky), while macOS and Windows open new windows on the current Space
  or virtual desktop anyway. On macOS the capture follows the user from
  Space to Space, as macOS's own screenshot does (owner, 2026-12-12). An
  overlay stays on the Space it opened on, so every 50 ms
  `follow_spaces` (`capture.rs`) asks AppKit where each overlay is
  (`occlusionState`, `isOnActiveSpace`). Once one is out of sight on
  another Space than the user's, as on a display whose Space alone
  changed, or back in sight after being out of it, the capture opens its
  overlays anew on the user's Space (`follow`), with that Space's windows
  to offer, and the overlays it left close as the first new one shows. An
  overlay in sight is never replaced: with a Space per display, AppKit
  does not say whether the current Space of a display without the
  keyboard counts as active. Each opening gives
  the overlays a new id in their labels (`capture-{id}-{monitor}`), and a
  command from an overlay with another id acts for no capture, so a left
  overlay never ends or finishes it. Both cases occur: macOS takes the
  overlay along when picos is the active app as the user leaves a
  full-screen Space, never into one, and leaves it behind otherwise
  (macOS 27.2, 2026-12-12, n = 2 each). Opening anew is the step a second
  request already takes ("Starting a capture"), so following needs no
  other way to open overlays. An overlay that joined every Space instead
  showed on each but held the keyboard on none, its crosshair a plain
  pointer and Esc going to the app there, and entered no full-screen
  Space it was not built on; Esc on the desktop then switched to the
  full-screen Space the capture opened on (owner report, 2026-12-12).
  picos learns of a Space change only by asking: `NSWorkspace`'s
  notification comes through a block, which objc2 binds as `unsafe`. The
  new overlays show as soon as they are built, before their page loads
  (WKWebView draws no background, so they are see-through until then),
  and take the keyboard: a key pressed in that time is lost. The
  crosshair shows 95–163 ms (median 128 ms) after macOS ends the switch,
  which itself takes about 1 s from the key press (macOS 27.2,
  2026-12-12, a test build, n = 16): up to 50 ms the check, 30 ms
  listing the windows, 25 ms building the window, and up to 50 ms until
  the next check sees it on screen. Shown once their page had loaded,
  with a check every 100 ms, they took 130–235 ms (n = 16), the page
  loading in 50 ms, and 150 ms from `tauri dev`'s server (237–339 ms in
  all, n = 8). As an overlay comes
  on screen under a pointer that does not move, macOS resets the cursor
  to the arrow, after WebKit set the crosshair in 2 of 14 switches, so
  `follow_spaces` sets the crosshair once more when each opening's
  overlays are in sight (0 of 16 after).
  On macOS the overlays also get
  `NSWindowCollectionBehaviorFullScreenAuxiliary`, which admits them to a
  full-screen app's Space, and picos is an accessory app while they are
  open (`ActivationPolicy::Accessory`, `dock.rs`, set in `begin` or
  `follow` and undone in `follow` or `end`) when another app is in front
  as they open, and while the capture follows the user over a full-screen
  app: one whose frontmost window covers a whole screen, as none on a
  desktop does below the menu bar (`full_screen_app`). Elsewhere picos is
  a regular app, its Dock icon and menu bar on screen (owner,
  2026-12-12: the Dock icon left as the capture followed the user to any
  Space). Overlays that never come in sight did not get into the Space
  they opened for, as one with two apps side by side, and the next
  opening is an accessory app's. macOS draws no regular app's window over another
  app's full-screen Space: on macOS 27.2 (2026-12-11) the overlay of a
  regular picos opened on the main window's Space instead, holding the
  full-screen app's frozen frame, and picos became the active app unseen,
  taking the keyboard from the full-screen app (n = 2). Electron hides
  the Dock icon for the same reason.
  An accessory app has no Dock icon and no menu bar, so picos's leave the
  screen during a capture. A non-activating `NSPanel`, which another Tauri
  app moved to, would keep them, but turning tao's window into one needs
  `unsafe` code or a crate that swaps the window's class; a test app
  showed both an accessory app's window and such a panel over full-screen
  TextEdit, taking Esc, and a regular app's window not (2026-12-11).
  Following opens new overlays rather than moving the old ones: in a test
  app on macOS 27.2 (2026-12-12, n = 1 each), a window built while the
  app was regular stayed out of full-screen Chrome's Space after the app
  became an accessory one, whether reordered, given its collection
  behavior again, or moved to the active Space; one built while the app
  was an accessory one entered it. As the overlay closes, macOS makes
  picos's main window key and switches to its Space, as the test app
  showed even without the policy change, so Cancel first gives the
  keyboard to the app whose window is in front on the Space the user is
  on (`picos_capture::front_app`, of the windows a capture offers; none
  when that is picos's own). Not to the app in front as the capture
  opened: after following, that one may be on another Space, where macOS
  would switch. A capture with an outcome brings picos forward on
  purpose. **[verified on macOS 27.2,
  2026-12-11, n = 2 each]**: ⇧⌘X over full-screen TextEdit showed the
  overlay there within 0.4 s, the whole screen outlined, picos gone from
  the Dock; Esc left TextEdit in front, typing into it, picos back in the
  Dock; a drag saved the area (1200 × 800 px) and macOS switched to picos's
  desktop with it in the annotate tool. With Safari in
  front on a second desktop, the overlay opened there without switching
  and Esc left Safari in front there; a click on Safari's window saved it
  (2648 × 1880 px) and switched to picos's desktop. Started from picos's
  title bar, Esc left picos in front with its Dock icon and menu bar back.
  **[verified on macOS 27.2, 2026-12-12, a test build, n = 2 each,
  Spaces switched with the owner's ⌃⇧P and ⌃⇧Q]**: an Area capture started
  in picos on its desktop followed to full-screen Chrome's Space, on to
  full-screen VS Code's, and back, each time with the keyboard and the
  crosshair, the pointer still, Window mode offering Chrome there and
  picos and Ghostty on the desktop; picos had its Dock tile on the
  desktop and none over Chrome and VS Code. Esc on Chrome's Space left
  Chrome in front there, picos back in the Dock. One started with Chrome
  in front (the tray's path) followed to the desktop, where Esc kept the
  desktop, picos in front with its main window on top. Finished after
  following (`finish_capture`, n = 1), a capture saved the area of
  Chrome's Space (400 × 200 px) and switched to picos's desktop. With one
  display, a second one was not tried **[to verify]**.
  A development build runs the bare executable, which macOS shows in the
  Dock with its generic "exec" icon. Tauri sets picos's icon once at
  launch, and macOS forgets it whenever an accessory app becomes a regular
  one, so after every capture a `tauri dev` picos showed "exec"; it now
  draws its icon as the Dock tile's content each time it becomes regular
  again (`dock.rs`, development builds only). A test app showed the same
  (n = 1 each): a bare executable's icon set with `applicationIconImage`
  turned to "exec" after accessory and back and came back when set again,
  and with the Dock tile's content set at once it never left; in a bundle
  the icon stayed without either, as picos's release bundle takes its
  icon from `icon.icns`. **[verified on macOS 27.2, 2026-12-12, a
  development build]**: after a capture, the Dock showed picos's icon.
  On X11 (2026-12-11, at `56024f4`) Ctrl+Shift+X from workspace 2 showed
  the sticky overlay there, shifted then as under "Coordinates", and a
  click saved the screenshot, after which GNOME switched to workspace 1,
  where picos showed it in the annotate tool **[verified]**.
- **Pin** (Pin to Screen, in the ⋯ menu's Tools and the palette) puts the
  image as shown, edits included, in a borderless, transparent window above
  all others (`pin.rs`): one screen pixel per image pixel unless that is
  more than two thirds of the screen, centered on the main window's screen,
  each new pin 24 px from the last. Drag to move it; scroll to zoom around
  the pointer (down to a 24 px shorter side, up to 800 %); Ctrl or ⌘ +
  scroll sets the opacity, 20 % to 100 %. The right-click menu copies,
  returns to actual size (`1`), offers opacity steps, turns on
  click-through, and closes (also Esc). A pin that lets clicks through
  cannot be clicked to stop, so picos's Make Pins Clickable stops it; Close
  All Pins closes them, and closing the main window closes every pin, so
  none outlives picos (G2). Pins are created by an async command: on
  Windows, building a window in a synchronous one deadlocks (WebView2).
  Transparency, opacity, and click-through work on Windows **[verified]**;
  transparency, opacity, ⌘ + scroll, click-through, and Make Pins Clickable
  also on macOS 27.2 **[verified]**. On X11 (Ubuntu 24.04, GNOME 46,
  2026-12-11, at `56024f4`) a drag moved a pin, Ctrl + scroll set its
  opacity (60 % after four notches), the menu's Opacity → 40 % let the
  desktop show through, it stayed above Chrome (`_NET_WM_STATE_ABOVE`),
  Click Through let a click activate Chrome behind it, and after Make
  Pins Clickable the next click reached the pin **[verified]**. GTK never
  makes a window that cannot be resized smaller than the size it was
  built at, Tauri's 800 × 600 logical pixels when none is given, so at
  `56024f4` no pin was smaller than that (1600 × 1200 at 200 %, which
  `WM_NORMAL_HINTS` gave as both minimum and maximum): a 444 × 444 QR
  code opened as a 1600 × 1200 pin, stretched to 4:3 by the page's
  `img { width: 100%; height: 100% }`, scrolling over it only moved it,
  and a 4032 × 3024 photo shrank no further than 1600 × 1200. On Linux a
  pin is now built at 1 × 1 logical pixels (`inner_size`) before it is
  given its size. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: a
  444 × 444 PNG pinned at 444 × 444 (`WM_NORMAL_HINTS` minimum and
  maximum 444 × 444); three notches down made it 400 × 400 and six up
  524 × 524, square, not stretched. Wayland was not run. On macOS a pin
  stays on its own Space: with TextEdit in full screen it was not shown
  there (n = 1).

### 6.6 QR

- **Decode** with `rxing` 0.9.4 (Apache-2.0; a Rust port of ZXing that also
  reads other barcode types). Sources: the image as shown (its edits
  applied), a screen area, or an image on the clipboard. A screen area is
  chosen with the screenshot overlay (§6.5) started for scanning: the
  overlay says so in its hint, Rust reads the codes in the rectangle and
  sends them to the main window (`capture-scanned`), and nothing is saved.
  Every code found in one image is returned (`picos_core::qr::decode`),
  each with its text, its barcode format, and its corners in image pixels,
  so the UI can mark where it is. Each text is read as one content type
  (`qr::Content`), with a matching action in the results sheet:

  | Type | Read from | Action |
  |---|---|---|
  | `url` | `http://` or `https://` | Open in the browser, copy |
  | `wifi` | `WIFI:T:…;S:…;P:…;H:…;;`, with `\` escapes | Copy the password |
  | `vcard` | `BEGIN:VCARD` … `END:VCARD` (3.0 and 4.0) | Copy |
  | `email` | `mailto:` or `MATMSG:` | Copy the address |
  | `phone` | `tel:` | Copy the number |
  | `text` | anything else | Copy |

  **[verified on Ubuntu 24.04, X11, 2026-12-11]**: Scan QR Code on Screen
  over a code in GNOME's Image Viewer (at `56024f4`, the overlay shifted
  as in §6.5) listed "LINK https://github.com/asingingbird/picos" and
  saved nothing, in `screenshots` or the capture cache; Open Link opened
  a new tab in the default browser (Chrome). A code copied in Image
  Viewer was found by Scan QR Code on Clipboard, and text on the
  clipboard gave "No QR code or barcode on the clipboard. Copy an image
  that has one."

- **Encode** with `qrcode` 0.15 (MIT OR Apache-2.0) from a `Content` of
  any type (`qr::payload` writes its text: `mailto:` for an email, `tel:`
  for a phone number), in a generator sheet with a live SVG preview. Options:
  error-correction level (L, M, Q, H), module and background colors (two
  color wells, §7.4), quiet zone in modules, and pixels per module. A
  center logo forces level H, is drawn on a background square, and is
  limited to 20 % of the code's
  area; picos warns above 15 %. Export as PNG or SVG (the logo embedded as
  a PNG data URL). Round trips (encode, then decode, for every type and
  level, with and without a logo) are unit tests.

### 6.7 Stitch

- **Input:** two or more images, in order, each decoded as the viewer
  decodes it (EXIF orientation applied).
- **Layouts:** `horizontal` (left to right), `vertical` (top to bottom), or
  `grid` with a column count (row by row).
- **Options:** `spacing` between images and `padding` around them, in
  pixels; a `background` color (`#rrggbb`, or transparent: in the sheet
  white, light gray, dark gray, black, transparent, or any color from the
  picker, §7.4); `align` (`start`, `center`, `end`) for images smaller
  than their row, column, or
  cell; and `match`: every image scaled, with the §6.3 filter, to the
  smallest height (horizontal) or width (vertical and grid), so nothing is
  enlarged. Without `match`, a row is as tall as its tallest image and a
  column as wide as its widest.
- **Plan, then pixels.** `picos_core::stitch::plan` gives the output size
  and each image's place from the input sizes alone, so the UI can preview
  the layout and the size without decoding; `stitch` makes the pixels from
  the same plan. Golden-image tests cover each layout and option.
- **Output:** RGB, or RGBA when the background is transparent or an input
  has alpha, at 8 bits. When every input carries the same ICC profile, or
  none does, the output keeps it and the colors as they are; otherwise
  each input is converted to sRGB from its profile (an input without one
  counts as sRGB), as the viewer shows it, and the output carries an sRGB
  profile. Profiles are compared byte for byte; each image is converted
  (`color::ToSrgb`, through moxcms) after it is scaled, as it is drawn
  into the output, and the profile is moxcms's ("sRGB IEC61966-2.1").
  The limits of §6.2 apply, and picos warns before producing more than
  100 MP (`LARGE_OUTPUT` in `features/stitch/stitch.ts`). **[verified on
  Ubuntu 24.04, X11, 2026-12-11]**: three photos side by side, 40 px
  apart, at the same height: the preview had changed in the first
  capture, 104 ms after Same Height was clicked, and the PNG (1618 × 450,
  600 + 600 + 338 + 2 × 40) had the preview's order and spacing. One
  photo was Display P3 and two had another profile; at `56024f4` the PNG
  then carried no profile and held the two's values unconverted, which
  came out 12–16 levels darker than in the preview, where each image is
  color-managed, hence the conversion. A unit test holds it to a
  floating-point Display P3 to sRGB conversion: a P3 panel stitched
  beside an untagged one comes out within 1 level, from 8-bit, 16-bit,
  and RGBA inputs and on a transparent background, the untagged one
  unchanged. The sheet was not run again with mixed profiles, nor with
  inputs sharing one profile.
- **Later:** stitching scrolling screenshots by finding where consecutive
  frames overlap (comparing row hashes), then joining them.

### 6.8 AI upscale

- **Runtime:** `ort` 2.0.0-rc.15 (MIT OR Apache-2.0), which wraps ONNX
  Runtime 1.31 **[verified]**. Its `load-dynamic` feature loads the ONNX
  Runtime library from a path at run time (`ort::init_from`), which OCR
  (§6.9) shares. A 2026-12-08 spike ran PP-OCRv6 this way with Microsoft's
  `onnxruntime.dll` 1.31.0 **[verified]** ([p5.md](perf/p5.md)). The library
  is not in the installer: it downloads from the mirror below together with
  the first model, as Microsoft builds it (Windows x64 17.3 MB, Linux x64
  29.3 MB, Apple Silicon 44.8 MB), with its MIT license and third-party
  notices (decided 2026-12-08). The mirror holds the three libraries at
  `models/runtime/onnxruntime/v1/<platform>/`, uploaded on 2026-12-08 with
  buddy's mirror tool, which now takes a file out of a release archive and
  publishes one artifact on its own (`--only`) **[verified]**. Microsoft's
  Apple Silicon build of 1.31 requires macOS 14 (its `LC_BUILD_VERSION`
  minimum), and neither Microsoft nor pyke publishes one for Intel Macs
  **[verified]**, so OCR and AI upscale need macOS 14 on Apple Silicon and
  are hidden on older or Intel Macs (decided 2026-12-08): the model catalog
  (`picos_ai::models`) has no runtime for them, and the UI then lists none
  of their actions or settings. On Linux, from the `.deb` on Ubuntu 22.04
  (glibc 2.35) and from the AppImage on Ubuntu 24.04, OCR's sheet asked
  before downloading 81.7 MB, the runtime with the OCR models, and
  Microsoft's `libonnxruntime.so.1.31.0` then loaded from the profile's
  `data/models/runtime/onnxruntime/v1/` **[verified, 2026-12-11]**. There
  that library sent telemetry to Microsoft whatever picos asked of it;
  only `ORT_DISABLE_TELEMETRY=1` in the environment as it started
  stopped it, so on Linux picos sets that variable at launch (§8.3, §9).
- **Models:** Real-ESRGAN (BSD-3-Clause) **[verified]**: `realesr-general-x4v3`
  (Fast, 4.9 MB, the default) and `RealESRGAN_x4plus` (Quality, 67.1 MB).
  Both are published only as PyTorch `.pth` files, so
  `tool/upscale/convert.py` downloads them (pinned by URL and SHA-256),
  rebuilds the networks from `tool/upscale/archs.py` (Real-ESRGAN's
  SRVGGNetCompact, BSD-3-Clause, and BasicSR's RRDBNet, Apache-2.0, copied
  with their notices), and exports ONNX with PyTorch 2.15.0's TorchScript
  exporter at opset 17: input `1 × 3 × H × W` RGB in 0..1, output 4H × 4W,
  H and W free. The export is byte-for-byte the same on every run (three
  runs), and ONNX Runtime 1.31's output differs from PyTorch's by at most
  1.1 × 10⁻⁶ (Fast) and 6.3 × 10⁻⁶ (Quality) on a 157 × 113 crop
  **[verified]**. The files are on the mirror at
  `models/upscale/realesr-general-x4v3/v1/` and
  `models/upscale/realesrgan-x4plus/v1/`, each with Real-ESRGAN's LICENSE
  and a NOTICE of the conversion, uploaded on 2026-12-09 with buddy's mirror
  tool, which gained a `converted` source for files a script makes
  (`prepare --from <folder>`); both sites serve byte-identical files with
  the catalog's SHA-256 at the pinned commits **[verified]**.
- **Model mirror:** no model ships in the installer; each downloads on
  first use, after the user agrees, from `bcsoft/buddy-models` on ModelScope,
  the mirror the same owner's buddy app publishes: `modelscope.cn` (mainland
  China) and `www.modelscope.ai` (international), byte-identical, each
  download pinned to a commit. picos keeps the size, SHA-256, and both URLs
  of every file; it uses a file only once both match, and a dropped
  connection resumes, on the other site if need be. Before the first byte,
  a 64 KiB ranged request to each site picks the faster one. A model the
  mirror does not hold yet is added with buddy's mirror tool
  (`tool/model_mirror.dart`), with its upstream license and a notice, before
  picos refers to it. The PP-OCRv6 files from both sites match the SHA-256
  buddy records and PaddlePaddle's own Hugging Face exports **[verified]**.
  Downloads use `ureq` on rustls (no OpenSSL on any OS) and honor the
  standard proxy variables. On a fresh minimal Ubuntu 22.04 without the
  `ca-certificates` package the download failed with "Couldn't reach
  ModelScope. Check your connection, then try again.", which does not say
  a certificate was the cause; once the package was installed, Try Again
  downloaded and OCR read the image in about 12 s **[verified,
  2026-12-11]**. The `.deb` does not depend on `ca-certificates`, which
  Ubuntu desktops have, so only minimal systems meet this.
- **Model manager:** the first use asks in a sheet that shows the download
  size, then shows its progress; closing the sheet stops the download, and
  the next one resumes it. Models are stored in the data directory under
  `models/<id>/<version>/`, each file renamed into place only after its hash
  matches, and a marker records the check so launch never rehashes.
  Settings → General lists the download with its size and a Download or
  Delete button: OCR in one row, each AI upscale model in its own. ONNX
  Runtime goes with the last model that uses it, never before; it cannot be
  unloaded, and Windows cannot delete a library in use, so once it has
  loaded in this run, Delete removes the models now and the runtime at the
  next launch. **[verified on Ubuntu 24.04, 2026-12-11, the AppImage]**:
  Delete on Text recognition, which asks nothing, left only
  `.remove-runtime` and `runtime/onnxruntime/v1/` (the loaded library,
  its license and notices, the check's marker) in `data/models`, and
  after a restart the folder was empty. Meanwhile the row read "Not
  downloaded: 52 MB from ModelScope", the models alone, although the next
  download, after the restart, is the 81.7 MB one with the runtime. The
  AI upscale rows read "Downloaded (4.9 MB)" and "Downloaded (67.1 MB)",
  each with Delete; Delete on the fast one gave "Not downloaded: 4.9 MB
  from ModelScope." with Download and removed its folder.
- **Upscale with AI** (the palette and the ⋯ menu, where OCR is offered)
  opens a sheet: the model (Fast or Quality), the scale (2×, 4× or 8×), the
  size it makes (refused, with Start off, past the limits Resize refuses),
  and, when the model or the runtime is missing, the download's size. Start
  asks where to save (`<name>-4x.png` beside the original, PNG with the
  image's color profile), downloads what is missing, then upscales the image
  as it shows, edits included, with a progress bar and Cancel; the result
  opens in picos with a toast. It is not an edit step: running a model again
  on every later edit would be far too slow. Cancel, or closing the sheet,
  stops it within a tile's operator, or within a row of the PNG once the
  tiles are done, and writes nothing: the PNG is compressed as its rows
  are written, the cancel flag read before each row
  (`export::encode_png_unless`). **[verified on
  macOS 27.2, 2026-12-11]**: 2×, 4×, and 8× are offered; Fast 8× of a 640
  × 480 photo wrote `<name>-8x.png`, 5120 × 3840, with no seam (no column
  or row of the result stands out from its neighbors but the photo's own
  edges); a 2400 × 2200 photo shows Too Large at 8× with Start off.
  Cancel during the tiles stopped the run within 47 ms (the sampling
  interval) and wrote nothing, at 50 % with Fast and 61 % with Quality.
  Once the tiles were done, the bar sat at 100 % while the PNG was
  encoded in one piece, and Cancel there took 2.0 s and 2.2 s to stop
  (nothing written), in an 8× Fast run 70 % of its time; hence the
  row-by-row encoding, with which Cancel at 100 % stopped within 53 ms and
  57 ms, writing nothing, while an uncancelled 8× still took 3.18 s and
  wrote a valid 5120 × 3840 PNG, 4× 0.73 s **[verified]**. A sheet left
  open while a screenshot opened stayed open over it and offered to
  upscale the screenshot. **[verified on Ubuntu 24.04, X11, 2026-12-11,
  the AppImage on the CPU]**: the sheet offered Fast and Quality, 2×, 4×,
  and 8×, and the size it makes ("A new 4608 x 3456 PNG, beside the
  original."); Start opened the GTK save dialog with `photo-1mp-4x.png`
  (`-2x` for 2×) beside the photo; the bar went from the download
  ("Downloading... 0 bytes of 34.6...", the size cut off by an ellipsis)
  to "Upscaling... N %", and the result opened in the viewer. Fast 8× of a
  640 × 480 photo wrote `small-8x.png`, 5120 × 3840, and a 2400 × 1800
  photo at 8× read "Too large: picos makes images of up to 65,535 pixels
  a side and 268 million pixels in all." with Start off; seams were not
  inspected. Cancel at 43 % of a Quality 4× run on a 4 MP photo closed the
  sheet by the next capture, 1.2 s later (the captures' spacing), leaving
  no PNG and no temporary file, and picos idle. At `56024f4`, before the
  row-by-row encoding, the bar sat at 100 % for about 3 s while an 8× PNG
  was written, and Cancel then closed the sheet by the next capture,
  1.1 s later, with nothing written. The times are in
  [p5.md](perf/p5.md#linux-2026-12-11).
- **Execution (`picos_ai::upscale`):** the model runs on 256 px tiles that
  overlap by at least 32 px; across the middle 16 px of each overlap one
  tile fades into the next, so a tile's outer 8 px, where the network saw
  no neighbors, never show. Tiles are blended one row at a time into a band
  as wide as the output and finished rows are written out, so besides the
  output only one band and one tile are held. Tiled against one big tile,
  Fast differs nowhere and Quality by at most 5 levels (mean 0.04) away from
  the image edges **[verified]**. 2× is each tile's 4× result downscaled by
  Resize's Lanczos3 (`picos_core::edit`) before blending, so the 4× image is
  never held whole. 8× is two passes: the 2× result, held whole, upscaled
  4× again. In this order the second pass runs on 4 times the source's
  tiles, where 4× first would make it 16, so 8× runs the model on about 5
  times the tiles of 4× and takes about 5 times as long: on the Mac, Fast
  on a 640 × 480 photo, the tiles took 750 ms at 8× and 145 ms at 4×
  (5.2×), the whole run 3.2 s and 0.74 s (4.3×) **[verified, n = 2,
  [p5.md](perf/p5.md)]**. On Linux (Core i9-13900K, the CPU), Fast on a
  640 × 480 photo took 10.9 s at 8× with the model loaded and 3.3 s at
  4×, timed to about a second from the save dialog to the file, so about
  3.3 times as long, the PNG's writing included (n = 1,
  [p5.md](perf/p5.md#linux-2026-12-11)).
  Transparency is enlarged once, from the source to the final size, by
  Lanczos3 alone, as the models were trained on opaque photos. 16-bit
  images stay 16-bit, between the passes too; gray ones come out RGB.
  Progress counts tiles, those of both passes of 8× in one total known
  before the first, so the bar never goes back; a cancel stops ONNX Runtime
  inside the running tile (`RunOptions::terminate`), 26 ms after it was
  asked on a 4.3 s Quality tile **[verified]**. On the Mac the bar never
  went back in 8 runs sampled every 50 ms (2026-12-11); on Linux it only
  grew, in captures about 0.6 s apart (n = 1), and finer smoothness was
  not measured.
- **Execution providers:** picos tries DirectML on Windows and Core ML on
  macOS (MLProgram, all compute units, the tile shape fixed) and falls back
  to the CPU when the library lacks the provider or it refuses the model.
  Microsoft's CPU `onnxruntime.dll` 1.31.0 on the mirror has no DirectML
  (its available providers lack `DmlExecutionProvider`, and it references
  neither `DirectML.dll` nor D3D12), and Microsoft's separate DirectML
  package stops at 1.24.4, older than the 1.31 `ort` needs **[verified]**,
  so Windows runs on the CPU. The Apple Silicon library links
  `CoreML.framework` **[verified]**, and on an Apple M5 Pro (macOS 27.2)
  Core ML takes both models and runs them on the GPU: Quality 4× on a
  4 MP image took about 26 s with the GPU at 98 % (median) and picos's CPU
  at most 152 %, against 384 s on the Windows CPU; whether the Neural
  Engine shares the work was not measured. On the CPU (Core i9-13900K,
  8 threads), a 512 × 512 image takes 2.8 s to 4× with Fast and 42 s with
  Quality; 1 MP and 4 MP times are in [p5.md](perf/p5.md).

### 6.9 OCR

- **One engine on every OS:** PP-OCRv6 small (PaddleOCR, Apache-2.0):
  detection (9.4 MiB) and recognition (20.2 MiB) with an 18,708-character
  dictionary, plus the PP-OCRv5 Korean recognizer (12.8 MiB) for lines that
  read as Korean: the package buddy ships, `models/ocr/pp-ocrv6-small/v1` on
  the mirror (§6.8); and the PicoDet layout model (`layout_cdla.onnx`,
  7.1 MiB, Apache-2.0, `models/ocr/picodet-layout/v1`), which groups lines
  into blocks. It replaces the earlier plan of the system's own OCR on
  macOS and Windows (decided 2026-12-08): one pipeline reads the same
  everywhere, reads Chinese well, and can be tested on any machine.
- **Pipeline:** `picos_ai::ocr` on `ort`, written for picos (MIT OR
  Apache-2.0) with buddy's verified pipeline (`lib/services/ocr/`) as the
  reference: the image decoded upright and flattened; tall images detected
  in tiles; the detection map turned into line boxes, lines cut at column
  gutters, and small lines detected again at full resolution; each line
  cropped with padding (tilted lines along their axis, short vertical labels
  down their height) and read by greedy CTC decoding, retried with the
  Korean recognizer when it reads as Korean; then grouped into blocks by the
  layout model's regions (geometric cuts where it finds none) and ordered
  by the empty bands between the blocks.
- **Threads and memory:** ONNX Runtime's sessions run with as many intra-op
  threads as the hardware has, at most 8, with the CPU memory arena off and
  threads sleeping between runs, as buddy runs them. On the reference
  desktop's 32 hardware threads, buddy's 57-image evaluation set took 13.1–
  13.4 s with 8 threads against 17.1 s with 4, 16.3 s with 16, and 17.7 s
  with 24; picos's peak was 262 MB against buddy's 303 MB
  ([p5.md](perf/p5.md)).
- **Checked against buddy:** buddy's evaluation set (synthetic images with
  known text, `debug_tools/ocr/eval`) is read by buddy's engine (its Dart
  tool runs on the development PC) and by picos's: the same text in the
  same order on all 57 images, so every group scores the same
  **[verified]**. picos differs only where its JPEG decoder does (line
  confidences on 10 JPEGs) and where buddy rebuilt every line as a level box
  once one line was cut at a gutter.
- **Output:** lines with their text, confidence, and four corners (the
  line's box, level or along its slant, padded a little around the text),
  in reading order and grouped into blocks. Recognize Text (`Mod+Shift+T`,
  the palette, and the ⋯ menu) reads the image as it shows, edits included,
  drawn as buddy draws its reading (owner, 2026-12-09): while OCR reads, a
  soft light sweeps down the image; then each line is outlined in the accent
  color, a thin rounded box along its slant, coming in top to bottom. An
  outline stands a little off its text, loosened by a share of the line's
  height as far as the lines above and below leave room, so it keeps off
  the text without crossing a neighbor's outline; nothing fills the lines.
  Each line's text lies invisible over it, turned and stretched to its box,
  so a drag selects tilted lines as easily as level ones; the layer follows
  zoom, pan, and turns. A floating bar offers Show Text, Copy All, and
  Done; it starts centered at the top as a rounded bar, and a drag on it off
  its buttons moves it off the text it covers, kept inside the canvas, where
  it stays for the session, with double-click returning it to top-center. Show Text opens what OCR read below the bar, grouped
  into paragraphs and list items a blank line apart, to read or to select
  part of. A block under the pointer shows its own copy button. Escape or
  running it again hides the layer. With reduced motion, nothing sweeps and
  the outlines appear at once. Show Text and copying join each paragraph's
  wrapped lines into running text (undoing soft hyphenation and keeping CJK
  tight, as buddy's OCR tool does), while columns of short labels keep
  separate lines and blocks stay a blank line apart. **[verified on Linux, 2026-12-11]**,
  from the `.deb` on Ubuntu 22.04 and the AppImage on Ubuntu 24.04, on
  X11: on a screenshot with two English and two Chinese lines each line
  was outlined, and Copy All gave the four a blank line apart, each line
  being a block of its own; the Chinese showed as boxes in the text panel
  only on the 22.04 system, which had no CJK font. On a photo of a tilted
  page (1582 × 1938) the light swept down (seen at 273 and 387 ms),
  recognition was done by about 490 ms, and the six lines were outlined
  along their slant; whether WebKitGTK keeps the sweep smooth could not
  be told from captures about 55 ms apart over less than 0.5 s. A drag
  across the first two lines selected them, and Ctrl+C gave them with
  one line break between. The bar dragged by its grip and stopped at the
  canvas's bottom-left corner when dragged past the window; Show Text
  then opened with the bar moved up so the panel fitted. The panel held
  only four lines, so its scrolling was not tried. Escape with the text
  panel focused hides the whole layer, not the panel alone.

### 6.10 Other extras

| Feature | Design |
|---|---|
| Eyedropper and palette | *Pick Color* reads pixels of the image as it shows, in sRGB as the viewer shows them; *Pick Color from Screen* reads a pixel of the frozen frame (§6.5). Either copies as HEX, RGB, or HSL. *Extract Palette* reduces the image to 5–12 colors by median cut, copied as text or exported as an image strip (below). |
| Compare | Two images side by side, as a swipe slider, or as onion skin, with zoom and pan synchronized (below). |
| Batch | *Batch Convert* converts, resizes, and renames files of the open folder into new files. It shows each result's name and size before anything is decoded, has a dry run, runs as a cancellable job, and never overwrites without asking (below). |
| Watermark | *Add Watermark* draws a line of text or an image in a corner, in the center, wherever it is dragged, or tiled across the image, at an opacity and a size relative to the image. Stored as an `Op` whose every length is a share of the image, so it stays adjustable until export and previews on a screen-sized copy (below). |
| Image→PDF | *Make PDF* puts images of the open folder into one PDF, one per page: A4, US Letter, US Legal, A3, A5, or the image's own size; portrait, landscape, or each page following its image; margins of 0, 5, 10, or 20 mm. Built with `printpdf` (MIT AND BSD-3-Clause) (below). |
| Metadata scrub | *Remove Metadata* lists what a JPEG, PNG, or WebP file holds besides its pixels and writes the file without it, as a copy or over itself, without encoding the pixels again; the color profile and orientation stay unless turned off. Other formats are refused (below). |
| Light adjustments | Exposure, contrast, saturation, temperature, and tint, previewed in Rust on a screen-sized proxy with the code export uses (below). |

#### Eyedropper and palette

*Pick Color* (`Shift+I`; the palette and the ⋯ menu's Tools group) and
*Extract Palette* (no default key) are available when an image is open,
in edit mode too, and no edit tool or compare is; *Pick Color from
Screen* (no default key) is available with or without an image. Photoshop
and Figma pick colors with `I`, which is the info panel's key here;
`Shift+I` is the key Photoshop steps through its eyedropper tools with.
Colors are read in Rust (`picos_core::color`, `app/src-tauri/src/color.rs`)
from the image as it shows, edits included; the UI is
`app/src/features/color/`.

- **Pick mode.** Pick Color turns the eyedropper on over the viewer: the
  pointer becomes a crosshair, and a round loupe beside the point, above
  and to its right, or across it near an edge of the canvas, shows the
  15 × 15 image pixels around it, 8 CSS pixels each, turned and flipped as
  the view is, the middle one outlined in a dark ring inside a light one.
  The loupe draws the picture the viewer shows and, over it, the
  full-resolution tiles around the point (`picos://…/tile`, level 0:
  lossless PNG carrying the file's profile, §6.1 item 4), so once they
  arrive it shows the image's own pixels at any zoom, its colors managed
  by the webview as the viewer's are. A click (a press released within
  4 CSS pixels of where it went down) picks the pixel under it; the arrow
  keys move the point one image pixel the way they point on screen,
  through the view's turn and flip (ten with Shift), and Return picks it.
  Scrolling still pans and zooms; dragging does not pan. Several picks can
  be made in one visit. Esc, Pick Color again, or the color card's close
  button leaves; another image, a new edit, a tool, or compare ends it.
- **What a pick reads.** `color_sample` reads the pixel at full
  resolution from the decoded image the loupe's tiles are cut from
  (`TileCache`), decoding it as the tile route does if the loupe has not
  yet, so the loupe and the picks share one decode; the viewer releases it
  when picking ends unless it draws its own tiles from it. The pixel is
  converted to 8-bit sRGB from the file's color profile, when the file has
  one that describes RGB pixels (§6.1, item 7), with `moxcms`: the
  conversion the webview makes for the screen, so the value is the color
  the viewer shows. For a matrix-and-curves profile this matches the
  viewer: pure red under the end-to-end suite's profile that swaps red and
  blue picks as `#0000FF` (`picked_pixels_take_the_profile_the_viewer_applies`),
  and so does the screen **[verified on Windows]**. For a profile built on
  lookup tables, moxcms uses its perceptual tables, which may differ from
  the webviews' choice **[to verify]**. A profile moxcms cannot read
  counts as none. Alpha is kept, straight. On a wide-gamut screen the
  viewer shows colors outside sRGB, which a pick clips to sRGB.
- **The color card** (at the top left of the canvas, raised like the HUD)
  shows the swatch and three rows, each with a copy button that copies the
  text and shows the check (§7.4):
  - HEX: `#RRGGBB`, or `#RRGGBBAA` when not opaque, in capitals;
  - RGB: `rgb(r, g, b)`, or `rgba(r, g, b, a)`;
  - HSL: `hsl(h, s%, l%)`, or `hsla(h, s%, l%, a)`, in whole degrees and
    percent: a hue that rounds to 360° is 0°, and grays have hue and
    saturation 0.

  Alpha is written from 0 to 1 with up to three decimals, which tell all
  256 values apart (`0.502`). Before the first pick the card says how to
  pick; it stays after pick mode ends, until it is closed.
- **From the screen.** Pick Color from Screen captures every monitor and
  opens the overlays as Take Screenshot does (§6.5), in a color mode: the
  frozen frame without dimming, the same loupe following the pointer, a
  hint, a click or the arrow keys and Return to pick, Esc to cancel. The
  loupe and the pick work in the frame's own pixels: the overlay's scale is
  the frame's width over its own in CSS pixels, so on a HiDPI monitor each
  physical pixel is reachable (`framePixel`). The overlay ends the capture
  with a one-pixel selection; Rust reads that pixel from the frame in
  memory and sends its color to the main window (`capture-picked`), whose
  card shows it. Nothing is saved; the frames the overlays showed are
  removed as after a screenshot. On Windows and Linux screen pixels are
  taken as sRGB. A macOS capture holds the display's own values, so picos
  reads the display's profile (`CGDisplayCopyColorSpace`), converts the
  picked pixel from it to sRGB as the eyedropper converts image pixels
  (`ToSrgb`), and tags the overlay's frozen frame with it, so the loupe
  shows the colors the screen had. **[verified on macOS 27.2, 2026-12-10]**:
  on a wide-gamut monitor a flat sRGB (200, 60, 40) in Preview is picked as
  `#C83D28`, (200, 61, 40), as Digital Color Meter reads it in sRGB; before,
  it was the display's (165, 67, 41) (n = 1). Saved screenshots still carry
  no profile, while macOS's own embed the display's. On X11 at 200 %
  (Ubuntu 24.04, 2026-12-11) the loupe showed the frozen frame at the
  pointer, each cell one physical pixel (16 physical pixels wide, 8 CSS
  pixels at `Xft.dpi` 192), and a click on a flat `#1E90FF` in GNOME's
  Image Viewer put `#1E90FF`, rgb(30, 144, 255), and hsl(210, 100%, 56%)
  on the card, saving nothing; its HEX and RGB buttons copied those texts
  **[verified]**. At `56024f4` the overlay had the shift of §6.5
  ("Coordinates") and did not cover the monitor; with the fix there it
  lay at 0, 0, 5120 × 2880, full screen and focused **[verified on
  Ubuntu 24.04, X11, 2026-12-11]**. Wayland was not run.
- **Palette.** Extract Palette opens a sheet with the image's main colors
  as swatches, ordered by how much of the image each stands for, each with
  its hex below and its share in its tooltip; a click copies the hex. A
  slider sets the count, 5 to 12 (6 at first); an image with fewer
  colors gives fewer swatches, and the sheet says so. Copy All copies one
  `#RRGGBB` per line in the sheet's order. Export Strip offers
  `<name>-palette.png` (`<name>-调色板.png` in Chinese) beside the image
  and writes the swatches side by side, 120 × 120 pixels each, as a PNG
  (`write_image_file`, §6.2).
- **Median cut** (`color::median_cut`, after Heckbert 1982). The image as
  it shows is decoded, scaled down to at most 65,536 pixels by `Op::Resize`'s
  code with the nearest pixel, so the copy holds only colors the image has
  and flat colors come out exact, and converted to sRGB as a pick is; the
  copy is kept while the sheet changes the count. Fully transparent pixels
  are left out; any other pixel counts with its color, whatever its alpha.
  One box starts with every distinct color and its pixel count. Each round
  splits the box whose pixel count times widest channel spread is largest,
  so a large box of near-identical colors stays whole while a smaller one
  of distinct colors is split, along that channel at the median pixel:
  values up to the median's go to one side, or, when the median holds the
  highest value, only those below it. A box of one color is never split.
  Each swatch is its box's average, weighted by pixels and rounded, and
  swatches are ordered by pixel count, then by color. Ties are settled by
  the boxes' order and by color, never by the pixels' order, so the same
  image and count always give the same palette
  (`palettes_depend_on_the_colors_alone`).

#### Compare

*Compare* (the palette and the ⋯ menu's View group; no default key) is
available when an image is open, its folder has another image, and edit
mode, the tools, and the slideshow are off. It takes over the canvas area,
over the viewer, which stays mounted beneath and is not changed: `Esc` or
Done brings back the same image at the same zoom, pan, and turn (if the
canvas changed size meanwhile, through full screen, the info panel, the
filmstrip, or the window, the viewer has followed it as it always does).
Another file opening in the viewer (a drop, "Open with", a screenshot)
ends compare. The first image is the one shown; the other is the next
image in the folder, or the previous one for the last.

- **Controls.** A floating bar at the top, styled like the HUD, holds the
  mode (Side by Side, Swipe, Onion Skin), the two file names with Swap
  between them, and Done. The second name opens the picker: the folder's
  thumbnails, and Choose File, the open dialog for any supported file. A
  thumbnail in the filmstrip picks it too. A pill at the bottom holds zoom
  out, the zoom level (fit or 100 %), zoom in, and fit or fill; `+`, `−`,
  `0`, and `1` work as in the viewer. While compare is on, only its zoom,
  leaving it, and the window's own actions (full screen, info panel,
  filmstrip, palette, settings) are available.
- **Modes.** *Side by side*: two even panes with a hairline between, the
  first at the left. *Swipe*: both images in one frame, the first left of
  a vertical divider and the second right of it, each side showing only its
  own image (the canvas where it has no pixels). The divider is dragged,
  or focused and moved with the arrow keys (1 % of the width, 10 % with
  Shift; Home and End go to the ends). It stays over the images, so it
  cannot be lost in the margin beside a narrow one, and its place is kept
  as a fraction of the width, so a zoom that pushed it to an edge gives it
  back. *Onion skin*: the second image over the first, its opacity on a
  slider (50 % at first).
- **Alignment.** Both images are placed in one frame, as wide as the wider
  image and as tall as the taller one; each is fitted into it and
  centered, never shrunk. Two sizes of the same photo therefore both cover
  the frame and every point lines up (a 1500 × 1000 export is drawn 4×
  over its 6000 × 4000 original); images of other shapes share their
  centers. 100 % shows the image that sets the frame's width or height
  pixel for pixel. The frame does not depend on the order, so Swap leaves
  the view where it was. Images show upright: the viewer's turn and flip
  are not carried over.
- **Sync.** One view, a scale and an offset like the viewer's (§6.1, item
  5), places the frame in each pane, and each image's own placement
  follows from it. So a wheel pans both, Ctrl or ⌘ + wheel and a pinch
  (WebKit's gesture events on macOS, two fingers on a touchscreen) zoom
  both around the pointer, a drag pans both and glides the same way, and
  the zoom actions act on both at once. In side by side the pointer's
  place in either pane is the anchor, so the same point stays under it on
  both sides. A pane that changes size (another mode, the window) keeps fit
  or fill, or else the point at its center. Another image of a size that
  changes the frame fits again; one that keeps it keeps the view, so a
  zoomed-in detail can be checked across several images in turn.
- **Resolution.** Each image starts from its display rendition for the
  canvas area (the first image's is the one the viewer already decoded)
  and, zoomed past it, swaps in the original or draws tiles exactly as the
  viewer does (§6.1, items 3 and 4), each image on its own. **[verified
  on Ubuntu 24.04, X11, 2026-12-11, with a mouse]**: two 6000 × 4000
  JPEGs zoomed together with Ctrl + wheel (both at 138 % after ten
  notches) and panned together with a drag; Swipe's divider was at the
  pointer in the first capture, 67 ms after each fast move; Onion Skin
  opened at 50 %, and a pan showed in full in the first capture, 62 ms
  later. Two 6000 × 4000 TIFFs (72 MB each) at 458 % showed
  full-resolution detail on both sides in the first capture, 190 ms after
  the last notch, equally sharp (edge variance 206 and 214). The pinch
  was not tried (no touchpad).

#### Batch

*Batch Convert* (the palette and the ⋯ menu's Tools group; no default
key) is available when a folder is open and edit mode is off. Its sheet
works on the files as they are on disk; edits made in picos are not
applied, which the sheet says. The plan is `picos_core::batch`; the job is
`app/src-tauri/src/batch.rs`.

- **Files.** The open folder's images as thumbnails with check marks, all
  chosen at first, with Select All and Select None. The batch takes them in
  the folder's order.
- **Format.** Keep (each file's own; GIF, BMP, ICO, and AVIF, which picos
  does not write, become PNG), JPEG, PNG, WebP (lossless), or TIFF, encoded
  as Export encodes them (§6.2): JPEG quality (92 at first), and Keep
  Metadata (on at first; TIFF keeps only the color profile). An animated
  GIF or WebP gives its first frame, which the preview says. A file kept
  in its format, at its size, with its metadata is copied byte for byte.
- **Resize.** Original, Long Edge (pixels), Percent (up to 1,000 %), or Fit
  Within width × height, with the Lanczos3 filter (§6.3) on the upright
  image. Don't Enlarge, on at first, leaves an image that is already no
  larger than the size asked for as it is. Sides round to the nearest
  pixel and are at least 1.
- **Names.** A pattern of text and tokens names each result, and the
  format's extension follows it: the file's own, as written, when the
  format stays the same (`IMG_1.JPG` stays `.JPG`), else `jpg`, `png`,
  `webp`, or `tiff`. `{name}` is the file's name without its extension,
  `{ext}` that extension, `{n}` a counter from Start At (1 at first) in the
  files' order, `{n:3}` the counter padded with zeros to 3 digits (1 to 9,
  never cut: 100 stays 100), `{date}` the day taken from EXIF
  `DateTimeOriginal`, else the day the file was last modified, in local
  time, as `YYYY-MM-DD`, and `{width}` and `{height}` the result's size.
  `{{` and `}}` stand for braces. The pattern is `{name}` at first. One with
  no text, an unknown token, an unclosed or stray brace, a padding outside
  1 to 9, or a character the file system refuses (on Windows `<>:"/\|?*`
  and control characters, elsewhere `/`) shows why in place of the preview.
- **Folder.** Results go to a new folder `picos-batch` beside the files
  unless Choose picks another; a run makes it.
- **Preview.** A table of each file, its result's name, and its size, from
  the headers alone (`batch_plan`; header facts are kept while a file's
  length and modification time stay the same, so typing in the pattern
  reads nothing again). A row is marked *Exists* when its name is taken in
  the folder, and red when it cannot be written: the header cannot be
  read; the name is empty, longer than 255 bytes, a Windows device name
  (`CON`, `NUL`, `COM1`, `LPT1`, …; on Windows only), or holds a refused
  character a token brought in; another result has the same name; it is
  the name of another chosen file in that folder, which would be replaced
  before it is read; or the size is more than the format takes (16,384
  pixels a side for WebP, 65,535 for JPEG) or a resize may make (§6.2). A
  red row disables Dry Run and Convert. On Windows and macOS names are
  compared without case (lowercased, standing in for the file system's
  case folding), so `A.jpg` and `a.jpg` collide there and not on Linux; a
  name the file system itself finds in the folder is taken too. picos does
  not compare Unicode normalization forms, which APFS treats as one name:
  two results differing only so are not marked in the preview, and the
  second finds the first's name taken as it is written **[to verify]**.
- **Never overwrites without asking.** When any result's name is taken,
  Convert asks once, before anything is written: Skip (leaves those files
  and writes the rest), Replace, Keep Both (the result takes the first free
  name of `name (1).ext`, `name (2).ext`, …, avoiding the batch's own
  names), or Cancel. Keep Both is focused. Each name is checked again as
  its file is written; under Skip, one taken since the preview is skipped.
- **Dry Run** checks what a run would, writing nothing: the options and
  names (as the preview does), that the folder, or the nearest folder above
  it that exists, takes a new file (a temporary file is made there and
  removed), and that each file decodes. It reports each file as ready,
  ready but asking before replacing, or failed and why.
- **Job.** Convert (`batch_run`) is a job on a worker thread. Each file is
  decoded (orientation applied), resized, encoded, and written through
  Export's temporary file in the target folder, renamed over the name only
  when complete, so a result is whole or absent. A channel reports each
  file as it starts and ends, which drives a progress bar. Stop, or closing
  the sheet, sets a cancel flag that is checked before each file and again
  before a finished file is written, so the file in hand is dropped with
  nothing of it on disk. The summary counts converted, skipped, failed
  (with the reason, and the error in English as its tooltip), and files
  not converted, and Show in Finder (File Explorer, Folder) selects the
  first result. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: Choose
  opened the GTK folder dialog and Save To showed `out`; on ext4, with
  `a.jpg` and `A.jpg` in `out`, only `A.jpg`'s row was marked Exists, and
  Keep Both wrote `A (1).jpg` and `b.jpg`, leaving `a.jpg` and `A.jpg` as
  they were and no `.tmp`; Show in Folder opened Files in `out` with
  `A (1).jpg` selected (`FileManager1.ShowItems`). On a loop-mounted FAT
  image (GNOME's automount options; not a USB stick) whose `out` held only
  `a.jpg`, `A.jpg` was marked Exists too, and Keep Both wrote `A (1).jpg`
  and `b.jpg`, leaving no `.tmp`.

#### Watermark

*Add Watermark* (`W`, as `C` crops and `A` annotates; the edit inspector,
the ⋯ menu, and the palette) opens the watermark tool on the image as
edited so far, entering edit mode first if needed.

- **Settings.** `Op::Watermark` (`picos_core::watermark`) holds a mark, a
  placement, and whole numbers, each a share of the image the operation
  applies to, so it draws the same picture on an image of any size:

  | Setting | Unit | Range | Default |
  |---|---|---|---|
  | `size` | The mark's width, in thousandths of the image's width; its height follows its proportions | 20–1,000 | 250 |
  | `opacity` | Percent | 1–100 | 70 |
  | `margin` (a corner) | Thousandths of the image's shorter side, from both edges | 0–200 | 30 |
  | `angle` (tiled) | Degrees counterclockwise, so text rises to the right | −45–45 | 30 |
  | `spacing` (tiled) | The gap between marks and between rows, in thousandths of the image's shorter side | 0–500 | 120 |
  | `x`, `y` (dragged) | The mark's center, in thousandths of the image's width from its left edge and of its height from its top, so the center stays on the image | 0–1,000 | Where the drag left it |
  | `offsetX`, `offsetY` (tiled) | How far the pattern was dragged from the image's center, in thousandths of the image's width (to the right) and of its height (down) | −1,000–1,000 | 0 |

  The mark is text (`text`, one line of 1 to 500 characters that is not
  blank and holds no control characters; `weight`, `regular` or `bold`;
  `color`, `#rrggbb` as sRGB; `shadow`) or an image (`key`, `name`). The
  placement is a corner (`topLeft`, `topRight`, `bottomLeft`,
  `bottomRight`, with its margin), the center, `free` (dragged, with `x`
  and `y`), or tiled (with `angle`, `spacing`, `offsetX`, `offsetY`). For
  example `{"kind":"watermark","mark":{"kind":"text","text":"© 2026 Ada",
  "weight":"regular","color":"#ffffff","shadow":true},"placement":
  {"kind":"corner","corner":"bottomRight","margin":30},"size":250,
  "opacity":70}`; dragged, its placement is
  `{"kind":"free","x":620,"y":180}`, and dragged tiles are
  `{"kind":"tiled","angle":30,"spacing":120,"offsetX":-150,"offsetY":40}`.
- **Text** is laid out by `usvg` and drawn by `resvg` with the fonts of
  annotations (§6.4): the bundled Inter, then, for characters Inter lacks,
  the families the annotate tool's text names, in order (PingFang SC,
  Hiragino Sans GB, Microsoft YaHei, Noto Sans CJK SC), then any installed
  face that has them. Regular is Inter Regular, bundled for this
  (`Inter-Regular.ttf`, Inter 4.1, OFL) and named "Inter Regular", so
  text naming "Inter" stays SemiBold at any weight, as the webview draws
  annotations; Bold is Inter SemiBold, the annotate tool's face, so picos
  carries two faces of Inter rather than three. Chinese falls back at the
  weight asked for (400, or 600, which picks Microsoft YaHei Bold on
  Windows). The text is laid out once at
  100 units and scaled so that its ink, the outlines of its glyphs rather
  than its line box, is the mark's width; a margin is measured from the
  letters themselves. The shadow is an SVG `feDropShadow` 0.03 em down,
  blurred with a standard deviation of 0.04 em, 50 % opaque: black under
  text whose luma is at least half, white under darker text.
- **Image marks: read once, kept in memory.** Choose Image opens the
  open dialog, and `watermark_image` decodes the file as the viewer does
  (orientation applied), as 8-bit RGBA scaled down to fit 4,096 × 4,096
  if larger, and keeps it in memory under a BLAKE3 hash of its size and
  pixels (128 bits), which the operation holds as `key`; `name` is the
  file's name, for the history. The preview and the export draw from that
  copy, so editing, moving, or deleting the file after choosing it changes
  nothing, and choosing the same pixels again shares one copy. Copies stay
  until picos quits, since a document may name them until then, and
  documents are not kept across runs, so a key always finds its image; an
  operation naming a key that is not in memory is refused ("the
  watermark's image is no longer in memory; choose it again"). A path with
  a size and modification-time check was the alternative: it would make
  an export fail once the file moved, and miss a file rewritten within
  the time stamp's resolution. The image's color profile is not applied:
  its values are drawn as sRGB, as annotation colors are. **[verified on
  Ubuntu 24.04, X11, 2026-12-11]**: the GTK open dialog listed images
  only; a PNG logo was tiled with its transparent corners; after the file
  was deleted, the next JPEG export still held it.
- **Drawing.** The mark is drawn once into an 8-bit premultiplied
  `tiny-skia` pixmap: text through `resvg`; an image scaled to the mark's
  size in pixels with Lanczos3 (`Op::Resize`'s code), then copied pixel
  for pixel, or resampled bicubically when tiles turn it. In a corner, in
  the center, or where it was dragged, the mark goes at its exact place,
  text to a fraction of a pixel, and only its part on the image is drawn.
  Tiles are rows turned by the angle about the image's center moved by
  the offset, where one mark is centered, with marks a width and a gap
  apart along a row and rows a height and a gap apart, every other row
  shifted half a step along; each tile is placed at the nearest whole
  pixel. More than 100,000 tiles are refused. The
  pixmap then goes over the image `opacity` times as opaque, in the
  image's own sample type, with the annotate tool's compositing, in bands
  of 64 rows on `rayon`: the size stays, 16-bit and floating-point images
  keep every bit beneath translucent edges, alpha grows under the mark,
  and gray stays gray unless the mark has color (a text color that is not
  a gray, or an image with a pixel that is not), when it becomes RGB of
  the same depth.
- **The tool** takes over the edit panel: Text or Image; for text, the
  field, the weight (Regular, Bold), the color (white, black, gray
  `#8E8E93`, red `#FF3B30`, blue `#007AFF`, or any other from the color
  picker, §7.4), and Shadow; for an image, its name and
  Choose Image; Opacity; a position picker (a small frame with a spot at
  each corner and the center, and Tiled); Size; and Margin for a corner,
  or Angle and Spacing for tiles. It opens with "© " and the year in
  white with a shadow, bottom right, previewed at once. Text that is
  blank, or Image with none chosen, says what is missing and turns Apply
  off. Enter or Apply adds one `Op::Watermark`, from the text field too,
  which keeps every other key to itself; `Esc` or Cancel adds nothing.
  Opening the tool right after a watermark takes it back and shows its
  settings, so it is changed rather than stacked; Cancel puts it back.
  The history names it by its text, cut at 32 characters ("Watermark
  “© 2026 Ada”"), or by the image's file name. **[verified on Ubuntu
  24.04, X11, 2026-12-11, with a mouse]**: typing "WER rew " in the field
  triggered none of picos's keys; "© 2026 Ada " and 水印 through IBus
  (Cangjie5) landed in the field and the preview; the color wheel opened
  picos's picker over the panel, a picked blue reached the preview, and
  Esc closed only the picker; the preview followed Opacity and Size as
  they were dragged; with Tiled at −7°, Return, then `W` again changed
  the same step, and Return kept one Watermark step. A PNG export matched
  picos's view (mean difference within 1.2 levels, 95th percentile 4).
  Which face drew 水印 was not recorded. Return with Choose Image focused
  opens the file dialog again, since the button takes Return.
- **Dragging on the image.** A layer over the viewer's image
  (`WatermarkLayer`) moves the mark where it is drawn. A single mark is
  found under the pointer by its box as Rust lays it out
  (`watermark_area`: its text's ink or its image, as fractions of the
  image, asked for after each change as previews are, so the UI never
  measures text itself), widened by 6 CSS pixels, and outlined while the
  pointer is on it. A drag on it of 3 CSS pixels or more makes the
  placement `free`, centered where the mark was plus the drag, rounded to
  thousandths and kept on the image; the outline follows the pointer at
  once and the previews catch up. A press anywhere else reaches the
  viewer, which pans a zoomed image as usual. With Tiled, a drag anywhere
  on the image moves the whole pattern, up to the image's width or height
  either way; the wheel and two-finger scroll still pan, and Ctrl or ⌘
  with the wheel zooms (§6.1). A click moves nothing, and a drag the
  system cancels puts the mark back. A drag only changes the settings, so
  however long it is, Apply adds one step. After a single mark is dragged
  no spot of the picker is current, the position reads Custom, and Margin
  hides; choosing a spot puts the mark there, and choosing Tiled, even
  when it is current, centers the pattern again. Reopening the tool keeps
  where the mark or the pattern was dragged. **[verified on macOS 27.2,
  2026-12-11, posted trackpad-path drags]**: the text mark followed a drag
  from its corner to the middle with its outline, the picker read Custom
  and Margin hid; at 265 % a drag beside the mark panned the image; with
  Tiled a drag shifted the whole pattern and two-finger scroll still
  panned; a spot snapped the mark back, and Apply added one step.
  **[verified on Ubuntu 24.04, X11, 2026-12-11, with a mouse]**: the text
  mark followed a drag from its corner to the middle with its outline,
  the position read Custom and Margin hid; at 169 % a drag beside the
  mark panned the image; with Tiled a drag shifted the pattern, not the
  image, and the wheel panned; the bottom-right spot snapped the mark
  back, Margin showing again, and Apply added one step.
- **Preview.** As the adjust tool's (below, "Light adjustments"):
  `edit_preview` applies the operation to the screen-sized proxy, one
  request at a time, the newest waiting (`LatestLoader`), so typing and
  dragging never queue stale previews. As the adjust tool's do, a
  preview replacing an image of the same proportions keeps a zoom and
  position the user chose (`carryView`) instead of fitting the window, so
  the mark can be dragged on a zoomed image; once the tool closes, the
  edit fits again. Every length being a share of the
  image, the same operation on a copy twice the size draws a mark twice
  the size (`the_same_watermark_on_a_copy_twice_the_size_is_twice_the_size`
  in `watermark.rs`, dragged marks and tiles included); the preview
  differs from the export only where the proxy was resampled and where
  tiles round to whole pixels.
- **Export** writes the mark into the pixels, as every operation is: the
  file holds no separate layer and no record of the watermark, and its
  metadata is kept or stripped as the export sheet says.

#### Image→PDF

*Make PDF* (the palette and the ⋯ menu's Tools group; no default key) is
available when an image is open and no edit tool is. Its sheet starts with
the image showing; Add Images from This Folder adds others, one at a time
or all at once, and each row moves up or down with its buttons or by
dragging its grip, or goes with Remove. Clicking a row shows its page in
the preview: the paper, the margins as a dashed line, and the image's
thumbnail where it goes, with the page's number and size (millimetres;
inches for US paper), and the footer counts the pages. Export offers
`<first image's name>.pdf` beside the first image. A toast then names the
file and offers Show in Finder (Explorer, Folder): `pdf_reveal` shows the
PDF made last, so the UI never passes a path to reveal (§8.2). The PDF
uses the files as saved, and the sheet says so: edits not yet saved are
not in it (decided 2026-12-09: the folder's other images have no edits to
take, and taking them for the image showing alone would make the rule
harder to tell). **[verified on Ubuntu 24.04, X11, 2026-12-11, with a
mouse]**: Add All took the folder's three images; a row's grip dragged
to the top showed an accent line where it would land and moved the row
there; Export offered `3-rounded.pdf`, the first row's name, in that
folder; Show in Folder in the toast opened Files with the PDF selected
(`FileManager1.ShowItems`). A touchpad drag was not tried.

- **Pages** (`picos_core::pdf::plan`), from the files' headers alone, so
  the preview decodes nothing. Paper is A4 (210 × 297 mm), US Letter
  (8.5 × 11 in), US Legal (8.5 × 14 in), A3, or A5, in Portrait,
  Landscape, or Automatic, where each page is landscape when its image is
  wider than tall. Margins are None, Small (5 mm), Medium (10 mm), or
  Large (20 mm) on every side: Small keeps clear of the edge most printers
  cannot print, Large is near a typed page's inch. Each image is scaled,
  keeping its proportions, to the largest size that fits inside the
  margins, and centered. Small images are enlarged too, as Preview's
  Scale to Fit and img2pdf's default do, so the pages look alike and the
  preview shows what prints (decided 2026-12-09). Fit to Image makes each
  page the image at its own size with the margins around it, so the
  orientation does not apply: its pixels at the resolution its file
  records (a JPEG's JFIF density, else EXIF `XResolution` in its unit; a
  PNG's `pHYs`, else EXIF; EXIF for TIFF, WebP, and AVIF), so a 300 dpi
  scan of an A4 sheet makes an A4 page, or at 72 dpi, a pixel to a point,
  when the file records none. Pixels are taken as square. Page sides stay
  between 3 and 14,400 points, what PDF readers take (ISO 32000-1,
  Annex C): a larger image is scaled down to fit. **[verified on Ubuntu
  24.04, 2026-12-11]**: A4, Automatic, Small gave three pages in the
  sheet's order (`pdfinfo`, `pdftoppm`), the two wide images on landscape
  A4 pages (841.89 × 595.28 pt), the photo tagged to turn 90° upright on
  a portrait one, and the PNG's transparent corners white; Evince opened
  it, its Properties giving the paper size as "A4, Landscape (297 x 210
  mm)".
- **Images in the file** (`picos_core::pdf::make`). An 8-bit gray or
  YCbCr JPEG goes in as its own bytes, unchanged (`DCTDecode`), and the
  page's transform applies its EXIF orientation, so no JPEG is encoded
  again. Its metadata goes in with it, a location too: a PDF of photos
  carries what the photos did. Every other image (PNG, WebP, GIF, BMP,
  ICO, TIFF, AVIF, and the JPEGs a PDF reader would show otherwise: CMYK,
  12-bit, and RGB-coded without the Adobe marker) is decoded upright as
  the viewer decodes it and goes in as lossless 8-bit samples, gray when
  it has no color and no profile and RGB otherwise, Flate-compressed after
  the PNG Paeth predictor. The predictor brings a photograph to about 40 %
  of plain Flate's size (the 6000 × 4000 bench photos, measured with
  zlib); a screenshot compresses as well either way. Transparency goes in
  as a soft mask (`/SMask`) when a pixel has any. An RGB ICC profile goes
  in with the pixels it describes (`ICCBased`), for a JPEG too, since PDF
  readers ignore the copy inside it; without one, colors are sRGB
  (`DeviceRGB`). The header says PDF 1.4, for soft masks; the document's
  title is the file's name, picos its creator, and "picos (printpdf)" its
  producer. Evince read the title (`3-rounded`) and the producer, and
  the JPEGs went in as they were (9.0 MB in all) (2026-12-11). The
  creation date is written in UTC (`D:20261211071554+00'00'`), which
  Evince showed as 07:15:54 while the local time was 15:15 (CST).
- **Memory and writing.** Images are read one at a time, and each one's
  decoded pixels are dropped once its stream is made, so memory holds one
  decoded image and the streams made so far; writing copies the streams
  once more, so the peak is about twice the PDF's size on top of one image
  (from the code; not measured). The file is written as every picos write
  is (`write_image_file`, §6.2): to a temporary file renamed over the
  target only once whole, so an image that fails to decode leaves no file
  and replaces none. `printpdf` builds the document (without its default
  HTML, text layout, and image codec features: picos makes its own image
  streams), and `lopdf`, the version printpdf uses, writes it, so the
  header can say 1.4 (printpdf writes 1.3) and the document information
  leaves out the empty entries printpdf adds, among them a PDF/X version
  that would claim a standard the file does not follow.

#### Remove Metadata

*Remove Metadata* (the palette and the ⋯ menu's File group; no default
key) is available when an image is open and edit mode is off. Its sheet
reads the file (`scrub_report`) and lists what it holds, each marked
Removed or Kept: the location first, highlighted, in decimal degrees
(`31.2304° N, 121.4737° E`); the camera, date taken, artist, copyright, and
software from EXIF; EXIF as a whole; XMP; IPTC; each comment; data after
the image; other blocks picos does not name; the color profile by its
description; and the orientation in words. Two switches, Keep Color
Profile and Keep Orientation, both on, decide the last two (each is
dimmed when the file has no such thing). Save Copy offers
`name-clean.ext` beside the original (`name-已清理.ext` in Chinese), writes
it, and opens it. Remove from Original asks first, replaces the file, and
opens it again, so the info panel describes the new version. A file with
nothing to remove, as the switches are set, says so and offers only Done.
GIF, BMP, ICO, TIFF, and AVIF files get "picos can't remove metadata from
… files": picos does not rewrite those containers, and it does not encode
the pixels again to strip them.

- **What stays.** `picos_core::scrub` copies the compressed image data as
  it is (`img-parts`), so the copy shows exactly the pixels the file did.
  A copy keeps what showing the image needs and drops everything else:
  - JPEG: the frame, tables, scans, and the segments between them, the
    JFIF APP0 segment as it is, and the Adobe APP14 segment, which says
    how to read the colors. Every other APPn segment goes (EXIF and XMP,
    standard and extended, in APP1; MPF and FlashPix in APP2; the
    Photoshop resources with IPTC in APP13; Ducky in APP12; maker data),
    and so does every COM segment, before the image data or between scans.
  - PNG: IHDR, PLTE, IDAT, IEND, tRNS, gAMA, cHRM, sRGB, sBIT, cICP, mDCV,
    cLLI, pHYs, bKGD, and the APNG chunks acTL, fcTL, and fdAT. eXIf, every
    tEXt, zTXt, and iTXt (XMP, ImageMagick's raw EXIF, IPTC, and XMP
    profiles, comments), tIME, and every other chunk go.
  - WebP: VP8X, VP8, VP8L, ALPH, ANIM, and ANMF, with the VP8X flags for
    ICC, EXIF, and XMP set to what is left. EXIF, XMP, and every other
    chunk go.
  - The ICC profile (JPEG's APP2 segments, PNG's iCCP, WebP's ICCP) stays
    as it is while Keep Color Profile is on.
  - Keep Orientation keeps an EXIF orientation of 2 to 8 as EXIF holding
    nothing else, the block Save writes for turned-only JPEGs (§6.2); EXIF
    that already holds only the orientation stays byte for byte. An
    upright file (no orientation, or 1) keeps no EXIF.
- **After the image.** A copy ends where the image does: at a JPEG's end
  of image, PNG's IEND, or the size in WebP's RIFF header. What follows
  goes, in particular the further images a JPEG's MPF segment lists
  (camera previews, depth maps, Ultra HDR gain maps), which carry EXIF of
  their own, often with the location. So an Ultra HDR photo becomes a
  standard one and a portrait photo loses its depth map: keeping those
  images scrubbed would mean rewriting every MPF offset, which picos does
  not do.
- **Writes** go through `write_image_file`, as Save does (§6.2), with its
  messages when the OS refuses. A replaced file keeps its permissions,
  creation date, and extended attributes: Finder tags and comments, and
  also macOS's "Where from", which belong to the file system, not to the
  image. **[verified on Ubuntu 24.04, ext4, 2026-12-11]**: an iPhone JPEG
  given a location, mode 664, and `user.xdg.tags=test` listed Location
  31.2304° N, 121.4737° E, Camera Apple iPhone 11 Pro Max, Date Taken,
  Software, EXIF, and Other as Removed and its Display P3 profile as
  Kept; Save Copy offered `photo-clean.jpg` beside it in the GTK dialog,
  and the copy had no GPS or Model tag, only the profile (`exiftool -a
  -G1 -gps:all`). Remove from Original asked first ("… picos can't bring
  it back."), then left the file with no GPS or Model tag, still 664 with
  `user.xdg.tags` (a new inode), and the info panel showed File and
  Color but no Camera. Nautilus 46 has no Image tab in Properties, so
  `exiftool` was the check.
- **The report** cuts comments at 200 characters and names compressed PNG
  text (zTXt, compressed iTXt) by its keyword only.

#### Light adjustments

*Adjust Light and Color* (`Mod+Alt+C`, Preview's key for Adjust Color, as
resize takes its Adjust Size key; the edit inspector, the ⋯ menu, and the
palette) opens the adjust tool on the image as edited so far, entering
edit mode first if needed.

- **Settings.** `Op::Adjust` holds five whole numbers, so a document
  serializes exactly: exposure in hundredths of a stop (−200 to 200, so
  ±2 EV), and contrast, saturation, temperature, and tint, each −100 to
  100. 0 changes nothing, and an adjustment with every setting at 0 is
  refused. The panel has a slider per setting with its value (exposure in
  stops, "+0.50"); double-clicking a slider, or the reset button beside a
  changed value, puts it back at 0, and Reset All puts back all five.
  Enter or Apply adds one `Op::Adjust`; `Esc` or Cancel adds nothing.
  Opening the tool right after an adjustment takes it back and shows its
  settings, so it is changed rather than stacked; Apply with every setting
  at 0 then leaves it out, and Cancel puts it back. The history names the
  settings changed ("Adjust Exposure, Saturation").
- **Math** (`picos_core::adjust`), on sRGB samples from 0 to 1, in order:
  1. White balance and exposure, in linear light: each channel is
     linearized and multiplied by a gain. Temperature `t` (−1 to 1) gives
     red `1 + 0.3t` and blue `1 − 0.3t`; tint `m` gives green `1 − 0.2m`
     (positive toward magenta). The three are divided by their Rec. 709
     luminance, so a neutral gray keeps its brightness, then multiplied by
     2^(stops). Light past white clips.
  2. Contrast, in sRGB values: `0.5·(2v)^k` below mid-gray (0.5) and its
     mirror image above, `k = 2^(contrast / 100)`. Black, mid-gray, and
     white stay; +100 doubles the slope through the midtones, −100 halves
     it.
  3. Saturation, in sRGB values: each channel moves away from the pixel's
     luma (Rec. 709 weights) by `1 + saturation / 100`, so −100 is gray;
     what passes 0 or 1 clips.

  Steps 1 and 2 act on each channel alone, so 8- and 16-bit images look
  them up in a table of every value, built per image (holding the final
  samples when saturation is 0); floating-point images, taken as 0 to 1,
  compute each sample. Bands of pixels run in parallel on `rayon`. The
  color type stays, so 16-bit stays 16-bit and alpha is untouched; gray
  becomes RGB only when temperature or tint is set.
- **Preview.** While the tool is open, the viewer shows what
  `edit_preview` returns: the operation applied to a proxy, the state
  fitted inside the screen's longer side in device pixels by the code
  `Op::Resize` uses (Lanczos3). The proxy is made once per state and kept
  until a preview of another state replaces it, so moving a slider only
  applies the operation again. Each preview is an image ID of its own,
  whose operations are the proxy's and one more, so `picos://` serves it
  from the proxy without decoding the file; its renditions are not cached.
  The UI sends one request at a time, and changes made meanwhile replace
  each other, so only the newest is sent next (`LatestLoader`): a dragged
  slider shows each preview that finishes and never queues stale ones. As
  with the watermark tool's (owner, 2026-12-11), a new preview keeps a zoom
  and position the user chose (`carryView`), so a detail stays in view
  while a slider moves; zoomed past the proxy's size, it shows the proxy's
  pixels, and once the tool closes the edit fits. The UI hands the viewer
  each preview only once its display rendition is decoded
  (`Viewer.preload`), because the viewer drops a rendition still loading
  when another image comes, which left a dragged slider showing nothing
  until it stopped. On the Windows development PC (32 threads), a release
  build adjusts a 2560 × 1707 proxy of a 24 MP photo in 5 ms and the whole
  photo in 25 ms, makes the proxy in 22 ms once the photo is decoded, and
  takes about 50 ms more for each preview's display rendition.
  **[verified on Ubuntu 24.04, X11, 2026-12-11, with a mouse]**:
  `Mod+Alt+C` reached picos; after a fast slider drag the preview settled
  within 197 ms of the release and stayed; a double-click put Contrast
  back at 0; Return added "Adjust Exposure", and `Mod+Alt+C` again showed
  Exposure −1.85; a JPEG export looked like the preview in GNOME's Image
  Viewer (mean difference within 0.6 levels, 95th percentile 1). The
  touchpad and Wayland were not tried.
- **Why the preview matches the export.** Both run the same function
  (`picos_core::edit::apply`) with the same parameters on the same pixels;
  the preview only scales them down first, so the one difference is
  adjusting before or after resampling. Tests bound it to less than one
  level in 8 bits on average, comparing an adjusted export scaled down with
  the preview (`adjusting_a_scaled_copy_looks_like_the_adjusted_image_scaled`
  in `edit.rs`, `previews_show_on_a_screen_sized_copy_what_export_writes`
  in `edits.rs`). `edit_preview` takes any operation whose parameters do
  not depend on the image's size in pixels.

## 7. UI design system

### 7.1 Principles

1. **The image is the interface.** Chrome stays quiet and gets out of the
   way; the canvas runs edge to edge.
2. **Flat and calm.** Solid surfaces, hairline borders, generous spacing,
   one accent color. Shadows only on things that float (popovers, the HUD,
   dialogs). No gradients or textures in the chrome.
3. **Same everywhere.** One design on all three operating systems. The only
   per-OS differences are where the window buttons sit and which modifier key
   shortcuts use.
4. **Quick, never flashy.** Motion explains a change of state and finishes
   in 300 ms or less.
5. **Show tools in context.** Edit tools appear in an inspector when needed
   instead of filling permanent toolbars.

### 7.2 Window anatomy

```
┌──────────────────────────────────────────────────────────────────┐
│ ● ● ●   ▭ ⊡ IMG_0231.jpg   6000 × 4000 · 3 of 24       ⌕   ⓘ   ⋯ │ title bar, 44 px, draggable
├────────────────────────────────────────────────────┬─────────────┤
│                                                    │  Info panel │
│                                                    │  280 px,    │
│                    image canvas                    │  toggled    │
│                                                    │  (`I`); the │
│                                                    │  inspector  │
│                                                    │  in edit    │
│                                                    │  mode       │
│          ┌────────────────────────────────┐        │             │
│          │  ‹  −  100 %  +  ⤢  ⟳  ›       │        │             │ floating HUD, auto-hides
│          └────────────────────────────────┘        │             │
├────────────────────────────────────────────────────┴─────────────┤
│  ▢  ▢  ▢  ▣  ▢  ▢  ▢  ▢  ▢                                       │ filmstrip, 72 px, toggled (`T`)
└──────────────────────────────────────────────────────────────────┘
```

By default the title bar holds Open (▭), Take Screenshot (⊡, §6.5), Scan
QR Code in Image, and Recognize Text at the leading edge and, at the
trailing edge, Copy Image, Move to Trash, the command palette (⌕), the edit
toggle (✎, §6.2), and the info panel toggle (ⓘ), then the ⋯ menu; the HUD
carries previous, zoom, fit or fill, rotate, and next, and can be dragged by
its grip (or off its buttons) anywhere inside the canvas and double-clicked to
recenter, keeping its place for the session. In full screen the
title bar, the filmstrip, and the info panel step aside (§6.1, item 10).

**Customize Title Bar** (owner, 2026-12-10; Settings → Appearance, the ⋯
menu, the palette, and a right-click on the title bar) arranges every
button but the ⋯ menu, as macOS's
Customize Toolbar does. The sheet shows the bar as it will look, the title
in the middle, and below it a shelf of the tools the bar does not hold: 41
actions that work as buttons (`BAR_TOOLS` in `lib/title-bar.ts`: file
actions, view toggles, rotate and flip, the edit tools, the extras, the
palette, Settings), less those this system lacks. A tool is dragged from
the shelf onto either side of the title, along the bar, or off it to
remove it; the buttons stay put while an accent line shows where it will
land, and where it is let go decides (Chromium sends pointer moves once a
frame). Clicking a shelf tool adds it at the end of the leading side. Only
the shelf scrolls: the bar, the notes, and the shelf's heading stay put,
so a tool dragged from the shelf's last row still finds the bar (owner,
2026-12-12; the whole sheet used to scroll, and a tool dragged from
below could not reach a bar scrolled out of view). **[verified on macOS
27.2, 2026-12-12]**: with the shelf scrolled to its end, the bar stayed
where it was; a drag from there was not tried again. From
the keyboard the arrow keys
move between buttons, Alt (⌥) with an arrow moves one, crossing the title
at a side's inner end, and Delete (⌫ on a Mac) removes one. What changed
is said 100 ms after focus has moved where the change left it, so the
focus is spoken first: in a live region (`role=status`, polite, atomic,
emptied at once so the same words twice are spoken twice), and on Linux,
where WebKitGTK tells a screen reader nothing when a live region
changes, through ATK instead (§7.6). Changes apply at once; Reset
returns to the bar above. Dragging uses pointer events, since Tauri's
file drop takes HTML drag and drop on Windows. The setting is
`titleBar`: the action IDs of each side in order (`leading`,
`trailing`), null for the defaults.

Each button runs its action as the ⋯ menu does and is disabled when the
action is unavailable, except Open, Take Screenshot, the palette, Info, and
Edit, which keep the states they had as fixed buttons; toggles (Edit, Info,
Filmstrip, Pick Color, Compare, Slideshow, Full Screen) show as pressed
while on. The title keeps its width first: each side's buttons get what the
side has left, and those that do not fit are hidden, nearest the title
first, so they are neither seen nor reached with Tab. The ⋯ menu lists
every tool the bar does not hold or a narrow window hides, each with the
icon its button has (menu-only actions have their own), in one list under
a heading per group (File, Browse, View, Edit, Tools, Window); when it is
taller than the room below the bar it ends at the window's bottom and
scrolls. The palette lists every action. **[verified on macOS 27.2,
2026-12-11, posted events]**: the default bar is as above; at the
narrowest window (500 × 360) Take Screenshot, Scan QR Code, Recognize
Text, Copy Image, Move to Trash, and Search hid, Open, Edit, Info, and ⋯
stayed, and nothing overlapped the traffic lights or the title; the ⋯
menu listed the hidden tools with their icons under the group headings,
ended at the window's bottom, and scrolled with two fingers and the
arrow keys. In the sheet an accent line showed where a dragged tool
would land; Pin to Screen dragged from the shelf, Open dragged across the
title, Info dragged off, ⌥→, and ⌫ each showed in the window's bar at
once and survived a relaunch, and Reset restored the defaults. The
right-click menu offered Remove “截屏” and Customize Title Bar on a
button and only the latter between buttons, neither started a window
drag, and Remove took the button off. VoiceOver was not run.
**[verified on Ubuntu 24.04, X11, 2026-12-11, mouse and keyboard]**:
the default bar is as above; narrowing hid the trailing side's buttons
first, nearest the title first (at 700 CSS pixels only Info stayed
there), and nothing went under the caption buttons, but at 500 CSS
pixels the title's "· 1 of 3" ran into the ⋯ button with no gap or
ellipsis. The ⋯ menu listed the hidden tools with their icons under the
group headings and scrolled when taller than the window (End reached
Check for Updates), ending at the window's bottom in a window 360 CSS
pixels tall. In the sheet an accent line showed where a dragged tool
would land; Pin to Screen dragged from the shelf, Open dragged across
the title, Info dragged off, Alt+→ twice, and Delete each showed in the
window's bar at once and survived a relaunch, and Reset restored the
defaults. At `56024f4` Orca re-read the dialog and the focused button
after Alt+→ and Delete but never spoke the live region's text, which
led to the ATK announcement above. **[verified on Ubuntu 24.04, X11,
2026-12-11, Orca 46.1]**: Alt+→ on Take Screenshot made Orca say "Take
Screenshot moved to place 3 on the left" (an `object:announcement` from
picos's window), and Delete "Take Screenshot removed". The live
region's new attributes and timing were not run on Windows or macOS.

A right-click on the title bar (owner, 2026-12-11) opens a menu as macOS's
toolbars do: Remove “tool” when it was on a button, and Customize Title
Bar. A right-click on a slider's number turns it into a field to type a
value (§7.4). Elsewhere a right-click does nothing, leaving it free for a
use of its own later (owner, 2026-12-09). The webview's page menu (Back,
Reload, Save As, Print, Inspect) never shows, in any window, read-only text
such as OCR's text panel included; editable text fields keep the system's
Cut, Copy, and Paste, and a pin keeps its own menu (§6.5). In the macOS
release build a right-click on the image, OCR text, OCR's text panel, and
the title bar (before its menu) opened nothing, and the palette's field
showed WKWebView's text menu **[verified on macOS 27.2 with posted
right-clicks]**. On Ubuntu 24.04 (X11, 2026-12-11) the title bar's menu
offered Remove “Pin to Screen” and Customize Title Bar on a button and
only the latter between buttons, neither moved the window, and Remove
took the button off; a right-click on the image, on selected OCR text,
on the canvas, in OCR's text panel, and on text selected there opened
nothing, and the palette's field showed WebKitGTK's edit menu (Cut,
Copy, Paste, Delete, Select All, Insert Emoji, Insert Unicode Control
Character); Back, Forward, Stop, and Reload showed nowhere **[verified]**.

- **macOS:** Tauri's overlay title bar (`titleBarStyle: "Overlay"`,
  `hiddenTitle: true`; both are Tauri 2 config keys **[verified]**) keeps the
  native traffic lights at the left; picos draws everything else. On macOS
  27.2 dragging the bar, double-clicking it to zoom, and the three buttons
  work, the buttons are centered on the 44 pt bar **[verified in P0]**, also
  at 130 % (P1). In full screen picos's bar is hidden and slides in at the
  top edge **[verified on macOS 27.2]**. There macOS also shows its menu
  bar (0–30 pt) and a title strip with the traffic lights (30–62 pt) over
  picos's buttons (7–36 pt), so on macOS the bar also slides in as the
  pointer comes within its 44 pt from below, which does not bring macOS's
  strips; its buttons can be clicked then **[verified on macOS 27.2,
  2026-12-10, posted pointer events]**: the command palette button opened
  the palette (n = 1). From the top edge the strips still cover it.
- **Windows:** the native title bar, with the system's minimize, maximize,
  and close buttons, sits above picos's bar. picos's own buttons lost
  Windows 11's Snap Layouts flyout: Windows shows it only when the window
  answers `WM_NCHITTEST` with `HTMAXBUTTON` over the maximize button
  ([Microsoft](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-snap-layout-menu)),
  which an HTML button cannot. With the native button the flyout appears on
  hover **[verified in P0]**. The minimum window size is 640 × 480
  effective pixels, keeping comfortable canvas room beside a docked
  inspector and room for modal sheets while still fitting half-screen snap
  on scaled 1080p screens.
- **Linux:** `decorations: false` and picos draws minimize, maximize, and
  close at the right in its own style. On Ubuntu 24.04 with GNOME 46 on
  X11 (2026-12-11) they work as in other GNOME apps **[verified]**:
  Maximize filled the work area and, pressed again, restored the
  window's size and place, as a double-click on the bar did; dragging
  the bar moved the window, and an edge and a corner resized it;
  Minimize hid the window until it was activated; Close quit picos.
  Wayland was not run.
- **Modes:** *View* (default), *Edit* (crop, resize, adjust, annotate,
  watermark share the inspector), *Tools* (screenshot, QR, stitch, batch,
  PDF), which open as sheets or their own windows, and *Compare*, which
  takes over the canvas (§6.10).

### 7.3 Design tokens

All tokens are CSS custom properties in `app/src/lib/design/tokens.css`;
components never hard-code values.

**Color**

| Token | Light | Dark |
|---|---|---|
| `--bg` (window) | `#FFFFFF` | `#1C1C1E` |
| `--surface` (sidebars, inspector) | `#F5F5F7` | `#232325` |
| `--surface-raised` (popovers, HUD) | `#FFFFFF` | `#2C2C2E` |
| `--border` (hairlines) | `rgba(0,0,0,0.08)` | `rgba(255,255,255,0.10)` |
| `--text` | `#1D1D1F` | `#F5F5F7` |
| `--text-secondary` | `#6E6E73` | `#98989D` |
| `--text-tertiary` | `#A1A1A6` | `#636366` |
| `--accent` (Settings: blue, purple, pink, red, orange, yellow, green, graphite — Apple's system colors, each with a light and a dark value) | `#007AFF` | `#0A84FF` |
| `--success` / `--warning` / `--danger` | `#34C759` / `#FF9F0A` / `#FF3B30` | `#30D158` / `#FF9F0A` / `#FF453A` |
| `--success-text` / `--warning-text` / `--danger-text` (the status colors as text: 4.5:1 on every surface) | `#217F39` / `#9C6106` / `#D13027` | `#30D158` / `#FF9F0A` / `#FF7B73` |
| `--danger-fill` (behind `--on-danger` text: 4.5:1) | `#DE332A` | `#D93B31` |
| `--accent-text` (the accent as text, focus rings, and thin marks: darkened in light, lightened in dark, only until it reads at 4.5:1 on a hover fill over a raised surface, `#F2F2F2` / `#3A3A3C`; computed for each accent in `settings.svelte.ts`) | `#006ADE` | `#51A8FF` |
| `--accent-fill` (the accent behind `--on-accent` text: darkened, or lightened under black text, until that text reads at 4.5:1) | `#0071ED` | `#0975E3` |
| `--on-accent` (text on the accent: white, or black where white falls below 3:1 on the accent itself, e.g. on yellow) | `#FFFFFF` | `#FFFFFF` |
| `--border-control` (the outline that alone shows a control: an empty check box, a switch that is off, the chosen segment; 3:1 on the window) | `rgba(0,0,0,0.45)` | `rgba(255,255,255,0.40)` |
| `--canvas` (behind the image; a `background` value, since one choice is a pattern; Settings: auto, black, dark gray `#1C1C1E`, light gray `#F5F5F7`, an 8 px checkerboard) | `#F5F5F7` | `#000000` |

**Theme** — Settings → Appearance: system, light, or dark. `<html
data-theme>` holds the choice, and `system` follows
`prefers-color-scheme`, so the dark palette appears twice in
`tokens.css` and both copies must stay the same. The native window theme
(`setTheme`) follows too, so Windows' title bar and macOS's traffic lights
match. The settings load before the first frame, so the window never
flashes the wrong theme.

**UI scale** — Settings → Appearance: 90–130 % in steps of 10, as
`--ui-scale`. Type, spacing, radii, control heights, and `--icon-size`
(16 px scaled) are `calc(<px> * var(--ui-scale))`; the 44 px title bar
(where macOS places its traffic lights), hairlines, durations, and the
image canvas do not scale.

**Typography** — Inter, bundled (`@fontsource-variable/inter`, OFL-1.1
**[verified]**). Numbers that change (zoom, dimensions) use tabular figures.

| Style | Size / line height | Weight | Use |
|---|---|---|---|
| Caption | 11 / 14 | 500 | Badges, hints, filmstrip labels |
| Footnote | 12 / 16 | 400 | Secondary text, metadata values |
| Body | 13 / 18 | 400 | Default UI text |
| Headline | 13 / 18 | 600 | Section titles in the inspector |
| Callout | 15 / 20 | 500 | Dialog body, empty states |
| Title 3 | 17 / 22 | 600 | Sheet titles |
| Title 2 | 22 / 28 | 600 | Welcome screen |

**Spacing** — 4-point grid: 4, 8, 12, 16, 20, 24, 32.
**Radius** — 6 px controls, 10 px popovers and cards, 14 px sheets, full for
pills and the HUD.
**Elevation** — flat by default. Floating: `0 4px 16px rgba(0,0,0,.12)` plus
a hairline border. Modal: `0 12px 40px rgba(0,0,0,.18)`.
**Motion** — 120 ms for hover and press, 200 ms for popovers and the HUD,
300 ms for sheets and mode changes; easing `cubic-bezier(0.2, 0, 0, 1)`.
With the OS "reduce motion" setting on, movement becomes a short cross-fade.

### 7.4 Components

Built on Bits UI headless primitives (focus management, keyboard behavior,
ARIA) and styled only with the tokens above.

Button (primary, secondary, plain, destructive), IconButton, SegmentedControl,
Slider, NumberField, Switch, Checkbox, Select, Sheet, ConfirmDialog, Toast,
tooltips, and the color controls below (`lib/design`); the title bar and
Linux's caption buttons (`lib/chrome`); the filmstrip, the HUD, the command
palette, and the ⋯ menu in their features.

**Colors.** Wherever a color is chosen (annotate, watermark, stitch's
background, a QR code's colors), `ColorChoice` offers the feature's presets
and then a color wheel, or a `ColorWell` on its own shows the color. Either
opens `ColorPicker` in a popover: a saturation and brightness area, a hue
slider, a hex field, and up to eight colors picked since picos opened. picos
draws it rather than opening the system's picker, which looks different on
each system. The area moves 1 % per arrow key, 10 % with Shift; the hex
field applies six digits as they are typed and takes CSS's three on Return
or on leaving it. Colors stay sRGB `#rrggbb`. The accent color in Settings
keeps Apple's eight, as macOS does. On macOS 27.2 (`27c07a3`, 2026-12-10,
posted pointer events) the picker opens beside its wheel or well, the
annotate one in both themes and the others in dark. The arrow follows the
area and hue drags while they are held, and the watermark and the QR code
take each drag and recent color; `0a8` and Return give `00AA88`; Esc
closes only the picker (in the QR sheet a second Esc closes the sheet);
one ⌘Z undoes the whole pick. In the Stitch and QR sheets the picker sits
above the sheet, and clicks in the part of it outside the sheet leave the
sheet open. Recent gains the color each picker closes with, not the ones
passed on the way. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: the
wheels in annotate, Add Watermark, and Stitch and both wells of Create QR
Code opened picos's picker; a drag in the area moved its thumb with the
pointer and the color reached the preview at once (the QR code turned
red); → moved the focused hue and area; Esc closed only the picker; in
the Stitch and QR sheets it drew above the sheet, past its edge,
unclipped.

**Copy buttons** work as buddy's do: a click copies, the button's icon
turns into a green check (`--success-text`) and its label or tooltip says
"Copied" for 1.5 s, then the copy icon comes back; the check grows in
unless motion is reduced (`CopyIcon`, `Copied`). It replaces the success
toast for the color card's rows, an OCR block's button, OCR's and the
palette's Copy All, and the QR results' Copy. A failure says so in a toast.
A copy no button shows keeps its toast: ⌘C on OCR text and a click on a
palette swatch. The title bar's Copy Image and Copy Path show the check
and keep their toast, since a shortcut or the ⋯ menu runs them too.
**[verified on macOS 27.2, 2026-12-11, screen recorded at 60 fps]**: the
color card's HEX row, the palette's Copy All, a QR result's Copy, OCR's
Copy All, and an OCR block's button each copied the right text, read
"已拷贝" for about 1.4 s as the accessibility tree saw it, showed the
green check for 1.46–1.49 s, grown from a few pixels to full size over
about 110 ms, and showed no toast; with Reduce motion on, the check was
full size in its first frame. **[verified on Ubuntu 24.04, X11,
2026-12-11]**: the same five buttons copied the right text, showed the
green check ("Copied" on the labelled ones) at 0.3 s and about 1.0 s,
were back by 1.4 s, and showed no toast; Reduce motion was not tried.
"Copied" is narrower than "Copy All", so the palette's Export Strip
button moves left while it shows, and an OCR block's copy button sits on
the line above the block, covering part of that line's text.

**Sliders or segments.** A choice among fewer than 5 options is a
segmented control, not a slider (owner, 2026-12-11): the upscale scale
(2×, 4×, 8×) and model, the redaction
style, the export format. Sliders are for ranges; the shortest today is
the palette count, 8 values (5 to 12).

**Slider values.** Every slider that shows its value (annotate, watermark,
adjust, straighten, export and batch quality, palette count, compare
opacity, the QR code's image size, the slideshow interval) takes a typed
one: a right-click on the number turns it into a field holding the value,
selected (`SliderValue`). Return or leaving the field takes it, kept inside
the slider's range and moved to its nearest step; Escape closes only the
field. It reads the number as people type it: a decimal point or comma, a
true minus sign, and a unit after it. The tooltip on the number says so. A
typed slideshow interval may fall between the slider's stops. **[verified
on macOS 27.2, 2026-12-11]**: the right-click opened the field holding
the value, selected, for the watermark's Size, Exposure, Export quality,
and the slideshow interval; `-0,5` set Exposure to −0.50 and 7 set the
interval to 7 s; Return in the watermark panel and in the Export sheet
took the value without applying or exporting, and Escape closed only
the field. **[verified on Ubuntu 24.04, X11, 2026-12-11]**: the field
opened holding the value, selected, for the watermark's Size; 50 typed
for its Opacity and Return gave 50 % without applying the watermark;
Exposure read both `-0,5` and `-0.5` as −0.50; 80 typed for Export
quality and Return kept the sheet open, with no save dialog; Escape
closed only the field, for Size and the slideshow interval. The tooltip
"Right-click to type a value" stayed over the next control (Shadow)
after a value was typed.

**Icons:** Lucide at 16 px and 20 px with a 1.5 px stroke.

### 7.5 Keyboard shortcuts

`Mod` is ⌘ on macOS and Ctrl on Windows and Linux. Every shortcut is
rebindable in Settings → Shortcuts, which also lists them all (`?` opens it).
The actions, their default chords, and the command palette's entries come
from one registry, `app/src/lib/shortcuts.ts`; a rebinding replaces an
action's defaults with one chord or with none. Taking a chord another
action uses asks first, then removes that chord from the other action.
Single-letter shortcuts never fire while typing in a field, a menu, or a
dialog.

| Action | Shortcut | Phase |
|---|---|---|
| Open | `Mod+O` | P1 |
| Next / previous image | `→` / `←` | P1 |
| First / last in folder | `Home` / `End` | P1 |
| Zoom in / out | `+` (or `=`) / `−` | P1 |
| Fit, then fill / actual size | `0` (again: fill) / `1` | P1 |
| Rotate right / left (the view only) | `R` / `Shift+R` | P1 |
| Flip horizontal / vertical (the view only) | `H` / `V` | P1 |
| Full screen; leave it | `F`; `Esc` | P1 |
| Slideshow; pause; stop | `S`; `Space`; `Esc` | P1 |
| Info panel / filmstrip | `I` / `T` | P1 |
| Copy image / copy path | `Mod+C` / `Mod+Shift+C` | P1 |
| Show in Finder / File Explorer / folder | None by default | P1 |
| Move to trash | `Mod+Backspace` (macOS), `Delete` (Windows, Linux) | P1 |
| Command palette | `Mod+K` | P1 |
| Settings / keyboard shortcuts | `Mod+,` / `?` | P1 |
| Crop / annotate | `C` / `A` | P2, P3 |
| Adjust light and color | `Mod+Alt+C` | P5 |
| Add watermark | `W` | P5 |
| Save / Export | `Mod+S` / `Mod+Shift+S` | P2 |
| Undo / redo | `Mod+Z` / `Mod+Shift+Z` | P2 |
| Take screenshot (also system-wide while picos runs, §6.5) | `Mod+Shift+X` | P4 |
| Edit mode; resize | `E`; `Mod+Alt+I` | P2 |
| Recognize text (where OCR is offered, §6.8) | `Mod+Shift+T` | P5 |
| Remove metadata, AI upscale, batch convert, make PDF | None by default (the ⋯ menu and the palette) | P5 |
| Scan QR code in the image / on screen / on the clipboard; create QR code; stitch images; pin to screen, make pins clickable, close all pins | None by default (the ⋯ menu's Tools group and the palette) | P4 |
| Compare two images; leave compare | None by default (the ⋯ menu's View group and the palette); `Esc` | P5 |
| Pick color; leave it / pick color from the screen; extract palette | `Shift+I`; `Esc` / none by default (the ⋯ menu's Tools group and the palette) | P5 |
| About picos and its third-party notices | None by default (the ⋯ menu's Window group and the palette; on macOS also picos ▸ About picos in the menu bar) | P6 |

A chord's modifiers and its key are split once (`splitChord`), for
`chordLabel` and `chordKeyInit` alike, so a key that is itself `+` shows
as "+", "Ctrl++", or "⇧⌘+" (unit tests). The filmstrip, a
`role=listbox`, carries `data-passes-shortcuts`: it keeps ←, →, Home,
and End, and `ownsKeys` in `App.svelte` lets every other key reach the
shortcuts, `Mod+K` included; other list boxes, menus, and dialogs keep
their keys. Both were faults on every OS, found on Linux at `56024f4`:
Settings → Shortcuts showed Zoom In's first chord, `+`, as an empty
chip, since `chordLabel` split a chord on `+` and dropped the empty
parts, and once a filmstrip cell was clicked every shortcut was ignored
until focus left the strip. **[verified on Ubuntu 24.04, X11,
2026-12-11]**: Settings → Shortcuts → View shows Zoom In's first chip as
"+", and after a click on a filmstrip cell `Mod+K` opened the palette.
Not run on Windows or macOS.

### 7.6 Accessibility

- Text meets WCAG 2.2 AA contrast (4.5:1) in both themes, and the marks
  that alone show a control or its state (focus rings, check boxes, a
  switch that is off, the chosen segment) meet 3:1. Text in the accent or
  a status color uses the `-text` tokens, text on a filled button or a
  highlighted row sits on `--accent-fill` or `--danger-fill` (§7.3); hover
  and press darken those fills rather than lighten them. `--text-tertiary`
  (below 4.5:1) is kept for disabled text and decoration such as drag
  grips and placeholder icons, which WCAG exempts.
- Every control is reachable by keyboard and shows a visible focus ring
  (2 px `--accent-text`, 2 px offset), number fields included; the
  caption buttons picos draws on Linux, which reach the window's top and
  right edges, draw it 2 px inside (`outline-offset: -2px`), white on
  Close's hover red. The HUD shows itself while a control in it has
  keyboard focus, so Tab never lands on an invisible button. Composite
  widgets take one Tab stop and arrow keys (the filmstrip, segmented
  controls, menus, the palette's list).
- Every control has an accessible name; icon-only buttons have tooltips.
  A shortcut in Settings ▸ Shortcuts is named by its action and the keys
  it shows (WCAG 2.5.3), with the footer's hint as its description.
- What changes without moving focus is announced: toasts and Customize
  Title Bar's messages (§7.2) sit in live regions. WebKitGTK tells a
  screen reader nothing when a live region changes, so on Linux the page
  hands the words to Rust (`announce` in `window.rs`), which raises
  ATK's `announcement` signal on the window's accessible object where ATK
  has it (2.46 and later; Ubuntu 22.04's ATK 2.36 lacks it, so there they
  stay silent); elsewhere `announce` does nothing.
- The OS "reduce motion" setting is honored (§7.3): durations shrink to
  0–80 ms and `--motion` becomes 0, which removes the slide of sheets,
  the palette, the title bar, the update prompt, the HUD, and toasts and
  the scale of alerts, leaving a fade. Panning glides, the filmstrip's
  scroll, and the OCR sweep check the setting when they run. Everything
  follows one attribute, `data-reduce-motion` on the root element
  (`lib/motion.ts`): Windows and Linux copy `prefers-reduced-motion` into
  it as it changes; on macOS, where an open WKWebView keeps the value it
  started with, picos reads `NSWorkspace`'s
  `accessibilityDisplayShouldReduceMotion` when a window opens and
  whenever one of its windows gains focus (`motion.rs`) and sends a change
  to every webview. On Ubuntu 24.04 (GNOME 46, X11, 2026-12-11)
  WebKitGTK reported the setting from GNOME's `enable-animations`, live:
  turned off while picos ran, the palette appeared in about 100 ms
  without moving, against about 200 ms with a slide when on **[verified,
  the palette only, n = 1]**.
- A UI scale setting (90–130 %) is offered in addition to the OS scale.

**How it was checked (P6, Windows 11, WebView2 158).** axe-core 4.14.1
(MPL-2.0, injected through WebDriver from a temporary folder; it is not a
dependency of picos), tags `wcag2a`, `wcag2aa`, `wcag21a`, `wcag21aa`,
`wcag22aa`, and `best-practice`, ran on each surface in the light and the
dark theme: the empty state, the viewer with the HUD and filmstrip, the
info panel, the command palette, the ⋯ menu, each Settings tab, the
Export, Batch, PDF, Stitch, QR (create and scan), Palette, Remove
Metadata, Upscale, and OCR download sheets, edit mode and its five tools,
compare, the OCR text layer and bar, the color card, a toast, and the
trash alert. Before the pass it reported 1 to 3 failing rules on every
surface except the info panel, the color card, the toast, and the Resize
and Annotate tools (the primary button's
white text at 4.01:1 on `#007AFF` and 3.64:1 on `#0A84FF` everywhere;
accent, red, and tertiary text; a duplicate banner landmark in every
sheet; Settings ▸ Shortcuts' names). After it, every surface reports 0 in
both themes but two best-practice notes left as they are: the palette's
list is a scroll region without a Tab stop (the arrow keys in the search
field move through it), and compare has no level-one heading. Tab and
Shift+Tab walks, Escape, and the arrow keys in segmented controls were
driven through WebDriver; every stop showed the ring. Reduced motion was
emulated by making the webview's `prefers-reduced-motion: reduce` queries
match. At 130 % every sheet, Settings tab, edit tool, and the ⋯ menu was
checked for clipped text in English and Simplified Chinese; none clipped.

**On macOS (P6, macOS 27.2, WKWebView).** VoiceOver was run on
2026-12-10, its caption panel read after each key. It reads each HUD and
title-bar button by name with its key ("上一张 ←, button"; the name is
spoken twice), the filmstrip's image with "selected" and its position
("photo-1.jpg, 已选择, 2/6"), the palette as a web dialog and the row ↓
moves to, Rotate Right's key as "向右旋转 R" with its hint, the trash alert
(opened with ⌘⌫) as "移到废纸篓, button" followed by its title, its text,
and "web alert dialog", the Appearance segments as radio buttons with the
chosen one and its place ("蓝色, 已选择, radio button, 1/8, 强调色"), the
update switch with its state, a Batch check box with "已勾选", and the
toast after ⇧⌘C once ("已拷贝路径"). Found:

- Reduce motion was read only when a webview started: a WKWebView already
  open did not see the setting change, either way, within 8 s. Started
  with it on, the Export sheet and the palette fade in within 30–60 ms
  with no movement; with it off the sheet slides about 7 pt over about
  250 ms and the palette 2 pt over about 150 ms (screen video at about
  51 fps; sheet n = 2 each way, palette n = 1). The full-screen title bar
  slides in over about 170 ms with it off and appears in one frame with
  it on, and OCR's sweep runs with it off and is skipped with it on, the
  outlines appearing at once (n = 1 to 2 each). Since picos reads the
  setting itself, a change made in System Settings applies on returning
  to picos: a toast's fade took one frame after turning it on and seven
  after turning it off again (n = 1 each). A change that leaves picos
  focused throughout (an accessibility shortcut) waits for picos's next
  focus.
- A toast appeared in one frame whether Reduce motion was on or off
  (n = 3), on every system: the build's minifier writes the token
  `--duration-medium: 200ms` as `.2s`, which the toast read as 0.2 ms.
  It now reads either unit (`milliseconds`), and its transition is global,
  so the first toast and the last also move. A toast now fades in and
  slides over about 180 ms and fades out over about 170 ms (n = 1).
- After leaving full screen, keyboard focus was on the window rather than
  the page until a click (2 of 2). picos now gives the page the keyboard
  back when full screen ends: `←` and `→` worked at once after `Esc` (2
  of 2) and after View ▸ Toggle Full Screen (1 of 1).
- Increase contrast changes nothing in picos, as intended; with the
  Yellow accent the primary button's text is black. Tab reaches the same
  controls with macOS keyboard navigation on and off.

Left as they are, on purpose:

- With the yellow, orange, or green accent in the light theme, the accent
  fills that carry no text (a switch that is on, a slider's range, a
  checked box) are below 3:1 against the window. The state still shows in
  the knob's place, the check mark, or the value beside the slider, and
  the default blue passes.
- Text fields, selects, and slider tracks keep their hairline borders
  (below 3:1): each sits beside its label and shows its value or
  placeholder.
- The palette's search field has no ring: it is the dialog's only field
  and always holds focus while the palette is open.
- In full screen the title bar leaves the Tab order with the bar; Esc,
  the shortcuts, and the palette still work.
- The update prompt on a first launch can cover the middle of a narrow
  window's compare and OCR bars until it is answered.
- The screenshot overlay and pins are separate windows over the whole
  screen and were read in code, not audited live.

**On Linux (Ubuntu 24.04, GNOME 46 on X11, WebKitGTK, 2026-12-11).**
Orca 46.1 read the title-bar, caption, and HUD buttons by name ("Open
push button", "Minimize push button", "Zoom In push button", "Zoom level
100% push button. Actual Size 1", "Edit toggle button not pressed",
"More combo box opens popup"), the filmstrip as "Filmstrip List with 3
items" and each image's name as the arrows moved, Settings' tabs
("General page tab"), Rotate Right's keys with the hint ("Rotate Right
Rotate Right R push button. Click a shortcut, then press the new keys.
Esc cancels.", the name twice), and the trash alert's title, text, and
buttons ("alert Move “p3-photo.jpg” to the Trash? You can restore it
from the Trash. Move to Trash push button."); Esc there kept the file.
Found:

- The palette's search field got no focus event at `56024f4`: Orca
  stayed on the previous button, in browse mode, and ↓ then read
  "Suggestions… list box, File panel, Copy Image Ctrl+C". WebKitGTK
  reports a combo box that names an active descendant as not focused,
  the item being focused instead, so Orca dropped the event; the field
  now names none until the first key pressed in it, and is labelled
  "Search actions and recent files". **[verified on Ubuntu 24.04, X11,
  2026-12-11]**: `Mod+K` made Orca say "Search actions and recent files
  combo box. opens popup". The field's change, shared by every OS, was
  not run on Windows or macOS.
- Typing in the palette still does not work with Orca 46.1 on: Orca
  takes the typed letters as structural navigation keys ("c": "Wrapping
  to top", "r": "No more radio buttons"), so `crop` never reaches the
  field. Orca's WebKitGTK toolkit script never suspends structural
  navigation in a text field, which only its web script does
  (`scripts/toolkits/WebKitGtk/script.py` against `scripts/web/script.py`,
  read in the installed source), so picos cannot change it; Orca's own
  toggle for structural navigation (Orca+Z) should let the letters
  through (not tried). The same takes picos's single-letter shortcuts
  while Orca runs (`S`: "No more separators"). Also with Orca on, at
  `56024f4`, `Mod+K` after a click on the image opened no palette,
  twice; without Orca it did (not pursued).
- The filmstrip leaves one silent Tab stop after it, focus staying on
  its item.
- At `56024f4` the 2 px ring of Minimize, Maximize, and Close showed
  only its left and right edges, at 130 %, light and dark, and at 100 %,
  Close losing its right edge too at the window's edge: drawn 2 px
  outside buttons that fill the bar up to the window's top and right
  edges, it was cut off there. It is now drawn inside them, as above.
  **[verified on Ubuntu 24.04, X11, 2026-12-11, light theme]**: Tab to
  Minimize, Maximize, and Close showed the whole ring inside each
  button, top and bottom included, after Appearance's 130 % was clicked
  (the scale itself not confirmed); the dark theme was not checked
  again. Close's hover red keeps its white × readable.
- Toasts are spoken through ATK's announcement (above): `Mod+C` made
  Orca say "Image copied" **[verified on Ubuntu 24.04, X11,
  2026-12-11]**.

Narrator was not run; the names, roles, and states it reads were checked
in the DOM. VoiceOver was run on macOS and Orca on Linux (above).

### 7.7 Localization

All user-visible strings live in message catalogs from the first commit, so
adding a language is translation work only. picos ships in English and
Simplified Chinese (decided, §13).

Commands and buttons are named without the ellipsis macOS menus add to a
command that asks for more ("Export", not "Export…"; owner, 2026-12-10).
Messages about work in progress keep theirs ("Recognizing text…").

## 8. Non-functional requirements

### 8.1 Performance budgets

Measured in P0 and P1 on three reference machines: the development Windows
PC, an Apple Silicon Mac, and a Linux PC with an NVIDIA GPU (the riskiest
webview setup, §12). Windows and macOS results from P0 are in
[perf/p0.md](perf/p0.md); Linux's, from the NVIDIA machine on
2026-12-11, in [perf/p1.md](perf/p1.md#linux-2026-12-11). macOS memory
is the physical footprint, which is not the same measure as Windows
private bytes. Linux memory is the dirty private memory, `Private_Dirty
+ SwapPss` from `/proc/<pid>/smaps_rollup`, summed over picos and its
child processes: what only these processes hold and the kernel cannot
drop and read back from a file. Like Windows' private bytes and macOS's
footprint it leaves out clean pages mapped from files, such as the code
of the picos binary, which only picos maps. Linux figures before the
2026-12-11 re-check (P0's container, `56024f4`) were counted as
`Private_Clean + Private_Dirty`, which includes those pages; they are
marked "old count".

| Metric | Target | Windows (P0 unless noted) | macOS (P0 unless noted) | Linux (2026-12-11; 3 runs unless noted) |
|---|---|---|---|---|
| Installer size, without models | ≤ 15 MB (not the AppImage, see below) | 2.68 MiB; 4.22 MiB (NSIS) in P1, with AVIF; 5.73 MiB in P3, +1.30 MiB for annotation rendering ([p3.md](perf/p3.md)) | 3.10 MiB (Apple Silicon), 4.10 MiB (Intel) | `.deb` 14.58 MiB at `56024f4` (15,289,264 bytes: over 15 MB, under 15 MiB); `.rpm` 14.59 MiB; 4.8 MiB each in P0 |
| Cold start to a visible window | ≤ 500 ms | 299 ms; 358 and 453 ms in P1 (back-to-back runs, settings read first) | 324 ms after a fix; 3,222 ms before it, when the window waited for a 3 s fallback; 352–368 ms in P1 | 382–393 ms with the launch environment (§9); 1,053–1,489 ms at `56024f4`, before it |
| Open a 24 MP JPEG to first pixels | ≤ 300 ms | 170 ms; 146–178 ms in P1 | 122 ms; 120–141 ms in P1 | 165–198 ms at `56024f4` |
| Next image when prefetched | ≤ 50 ms | 1.3 ms; 1.5–2.2 ms in P1 | 2 ms; 4–5 ms in P1, one of eight 22 ms | 7–23 ms; 8–30 ms at `56024f4` |
| Zoom and pan | 60 fps without dropped frames | 157–160 fps, p95 frame 6.4 ms; 155–160 fps in P1 | 58–60 fps (frames at 60 Hz), p95 frame 18 ms; one 107–113 ms stall per pan; 78–80 fps, p95 14 ms in P1 on a 160 Hz display, the same first-frame stall | Pan 62.2–62.7 fps, none dropped, p95 frame 17 ms; zoom 62.3–62.6 fps, one frame dropped in one run of three. Missed at `56024f4`: pan 30.7–31.4 fps, 82–84 of 93–95 frames dropped, p95 frame 36–38 ms; zoom 31.2–32.2 fps, 79–84 dropped |
| Memory of the picos process | ≤ 50 MB private | 10 MB; 12–14 MB in P1 at rest, 17–19 MB at peak while thumbnails generate (242 MB before JPEG thumbnails were decoded at reduced scale) | 28 MB after a fix; 144–145 MB before it, mostly freed blocks malloc kept; 33 MB in P1 at rest, 36–39 MB while thumbnails generate | 47.4–47.8 MiB (49.7–50.1 MB), at the target: within it in MiB, one run of three 0.1 MB over in decimal MB; 66 MiB in the old count; 196–198 MiB at `56024f4`, old count |
| Memory of picos plus its webview, one 24 MP image open | ≤ 350 MB private | 279 MB; 315–317 MB in P1 with the filmstrip | 269–272 MB after the same fix; 382–387 MB before it; 308–309 MB in P1 with the filmstrip | 157 MiB with the filmstrip (180 MiB in the old count); 359–365 MiB at `56024f4`, old count, missed |
| Memory after browsing a folder, 15 s after the last image | ≤ 1,000 MB private | 931–942 MB in P1 for 50 JPEGs with the filmstrip, met (865–868 MB for 24); almost all in the WebView2 GPU process ([p1.md](perf/p1.md)) | 460–573 MB in P1 for 50 JPEGs with the filmstrip, met (410–500 MB for 24 before it); most in WebContent, 107–112 MB in picos for the TIFF's tiles ([p1.md](perf/p1.md)) | 316–344 MiB for 50 JPEGs and a TIFF with the filmstrip, 140–143 MiB of it in picos (339–367 / 159–161 MiB in the old count). At `56024f4`, old count, 1,413–1,468 MiB (4 runs), missed, 1,044–1,102 MiB of it in picos |
| CPU while idle | 0 % | ≤ 0.8 % of one core | < 0.1 % of one core | 0.20–1.20 % of one core (n = 6); 0.34–0.47 % at `56024f4` |

The memory targets were revised in P0. The original 250 MB total assumed a
142 MB WebView2 baseline from a published test
([source](https://dawloom.com/blog/tauri-or-electron-in-2026)); on the
development PC an empty window already uses 225 MB private, almost all of
it in WebView2's processes.

In P1 the browse figure moved to 15 s after the last image, once decode
buffers are freed. Chromium's cache of recently drawn images did not shrink
within 60 s, so it, not picos, sets most of that figure, and the target was
raised from 600 to 1,000 MB for every platform. macOS meets it with room
to spare; Linux missed it at `56024f4` and meets it now (below).

On macOS, P0 first missed three targets ([p0.md](perf/p0.md)); both causes
are fixed. Cold start: the UI waited for a frame that
WKWebView does not paint while the window is hidden. Memory: macOS's malloc
keeps freed large blocks, such as decode buffers, in the process
footprint, so picos held over 100 MB it no longer used. The app's
`Info.plist` now sets `MallocLargeCache=0` through `LSEnvironment`, which
returns them at once for about 5 ms per large allocation.

On Linux the NVIDIA reference machine (Ubuntu 24.04, GNOME 46 on X11, an
RTX 4090 with NVIDIA's driver 580.196.07, a Core i9-13900K, one 4K
monitor at 60 Hz and 200 %) missed the cold start, the frame rate, and
all three memory targets with the release build of `56024f4` on
2026-12-11, and its `.deb` is 15.29 MB, over the installer target in MB
though under 15 MiB ([p1.md](perf/p1.md#linux-2026-12-11)). Cold start
and frame rate came from WebKitGTK's DMABUF renderer with this driver.
Most of picos's own memory was decode buffers glibc kept once they were
freed: after browsing, 971 MiB of its 1,074 MiB were anonymous mappings
outside the heap, which glibc's per-thread arenas hold, and as glibc
raises its mmap threshold each time a large block is freed, later
decode buffers stayed in the heap. picos now sets, at launch on Linux,
the variables that answer each (§9): `WEBKIT_DISABLE_DMABUF_RENDERER=1`
where NVIDIA's driver is loaded, `MALLOC_ARENA_MAX=2`, and
`MALLOC_MMAP_THRESHOLD_=131072`. What each changed (memory as picos and
its children / picos alone, in the old count but for the last row; —
not measured):

| Launch environment | Cold start | Zoom and pan | One image open | After browsing |
|---|---|---|---|---|
| None, at `56024f4` (n = 3; browsing 4) | 1,053–1,489 ms | 31–32 fps, most frames dropped | 359–365 / 196–198 MiB | 1,413–1,468 / 1,044–1,102 MiB |
| DMABUF renderer off, at `56024f4` (n = 3; memory n = 1) | 364–381 ms | 62 fps, 0–1 dropped | 314 / 200 MiB | — |
| `MALLOC_ARENA_MAX=2` alone, at `56024f4` (n = 1) | — | — | — / 104 MiB | 646 / 251 MiB |
| Both, without the mmap threshold (n = 3) | 370–404 ms | about 62 fps, 0–1 dropped | 202–268 / 89–155 MiB | 458–465 / 253–257 MiB (445 MiB total at `56024f4`, n = 1) |
| All three, as shipped now (n = 6) | 382–393 ms (n = 3) | 62 fps, 0–1 dropped (n = 3) | 179–180 / 66 MiB | 339–628 / 159–350 MiB |
| The same, in the dirty count above (n = 3) | — | — | 157 / 47.4–47.8 MiB | 316–344 / 140–143 MiB |

**[verified on Ubuntu 24.04, X11, 2026-12-11, the release build in
measurement mode, started with none of the variables set]**: the next
image after a prefetch took 7–23 ms, two ahead 2–16 ms, a held key's
last image 288–324 ms, and full resolution 135–141 ms. With one image
open, picos and its webview held 157 MiB, within 350 MB, and picos alone
47.4–47.8 MiB (49.7–50.1 MB), at its 50 MB: within it in MiB, one run of
three 0.1 MB over in decimal MB. In the old count picos held 66 MiB:
18.3–18.4 MiB more, clean pages mapped from files, 18.3 MiB of them the
picos binary's own code, which the dirty count leaves out. CPU while
idle was 0.20 to 1.20 % of one core (n = 6). After browsing, the total
stayed within 1,000 MB in every run: 316–344 MiB, 140–143 MiB of it in
picos (n = 3).
In an earlier set of three runs, in the old count, the third was slower
throughout (its last image at 37.1 s instead of 32.4 s, full
resolution's median 160 ms against 127 ms) and held 628 MiB, 350 MiB of
it in picos. The new start costs one more run of the dynamic loader,
3.2–4.2 million cycles, about 1 ms (`LD_DEBUG=statistics`, 4 starts);
the bench measures cold start from the second start's `main`.

At `56024f4` one browse run of five stalled: WebKitWebProcess exited
about 8.6 s in, at image 10 of 51, leaving no log, and the window
stayed frozen on its last frame, picos neither recovering nor exiting;
why the process exited is not known. Now, when WebKit's web process
dies, the main window reloads its page, not twice within 10 s
(`window.rs`, Linux only). **[verified on Ubuntu 24.04, X11,
2026-12-11]**: after `kill -9` of picos's WebKitWebProcess a new one
started and the window showed picos's start page again, with Recent;
the image that was open is not opened again.
By hand, drags, a fling, the wheel, and Ctrl + wheel worked, but no
frame rate on screen could be measured: a screen recording used to
count frames failed its control, showing 30–38 distinct pictures a
second while the page drew 62.

The P0 test release also gives the Linux installers: `.deb` and `.rpm`
are 4.8 MiB, but the AppImage is 79.3 MiB. It bundles WebKitGTK,
JavaScriptCore, and ICU, about 54 MiB compressed on their own, so no
AppImage that bundles WebKitGTK can meet the budget. **Decided:** the
installer budget covers the `.deb`, `.rpm`, `.dmg`, NSIS, and MSI
installers, not the AppImage. The AppImage stays as the download that
runs on any distribution, such as Arch, which neither package serves, at
the cost of its size on every download and update and of running the web
engine it bundles (Ubuntu 22.04's WebKitGTK) rather than the
distribution's. At `56024f4` the AppImage is 88.04 MiB; it runs on Arch
(§10.4).

A Linux data point from a container on the Mac, in software rendering
([p0.md](perf/p0.md)), met the time and idle budgets and the one-image
total (283 MiB private, old count); the picos process held 71 MiB, over
its 50 MB in that count.
It says nothing about frame rates on real GPUs; the reference Linux
machine's are above.

### 8.2 Security

- **Least privilege.** Tauri capabilities grant each window only the commands
  it needs; capture overlays and pin windows cannot touch the file system.
- **Content Security Policy** forbids remote content and `eval`, and
  `connect-src` names no remote origin: the update check and downloads run
  in Rust (§10.4).
- **The `picos://` protocol** serves only resource IDs registered for files
  the user opened, and thumbnail IDs for the files `list_folder` listed next
  to them; it never accepts a path. File actions (copy, reveal, trash) take
  the same IDs. The JavaScript side may open only
  `https://github.com/asingingbird/picos/*` in the browser and, for HEIC on
  Windows (§6.1), the Microsoft Store pages of the HEIF Image and HEVC Video
  Extensions (`ms-windows-store://pdp/?ProductId=9PMMSR1CGPWG` and
  `…=9NMZLZ57R3T7`), exactly those (`opener:allow-open-url`, scoped). A
  scanned code's address is opened by
  Rust (`open_scanned_url`), and only when it is `http` or `https` with a
  host, so a code cannot start another program through a URL scheme.
- **Untrusted input.** Every image file is untrusted. Decoders run with size
  and memory limits to stop decompression bombs. The C libraries behind some
  formats (libheif, the OS's own HEIF decoders) are the main attack surface;
  the decoders in `picos-core` are pure Rust. The workspace forbids
  `unsafe` except in `picos-oscodec`, which calls the OS's HEIF decoders
  (WIC, ImageIO, libheif) through FFI; every `unsafe` block there says why
  it is sound (`clippy::undocumented_unsafe_blocks` denies one that does
  not), and picos parses the HEIF container itself before handing a file
  to them.
- **Failures stay contained.** A panic inside a job becomes an error message;
  it never takes the window down.
- **Signed updates.** Tauri's updater refuses unsigned updates, and losing
  the signing key means installed copies can never be updated again
  **[verified, Tauri docs as quoted by Dawloom]**. The key lives in the
  `release` environment's secrets with an offline backup (§10.3, §10.4).
- **Models** are verified against SHA-256 hashes compiled into the app.

### 8.3 Privacy

- No telemetry or analytics. On Linux, Microsoft's build of ONNX Runtime
  1.31.0, which OCR and AI upscale load (§6.8), kept its telemetry on
  although picos turns it off (`with_telemetry(false)` in
  `crates/picos-ai/src/runtime.rs`), and only `ORT_DISABLE_TELEMETRY=1`
  in the environment as the library started stopped it. So on Linux
  picos sets that variable at launch (§9). At `56024f4`, which did not,
  loading the library from the `.deb` on a fresh Ubuntu 22.04 created
  `~/.cache/Microsoft/DeveloperTools/.onnxruntime/` holding `deviceid`
  and `onnxruntime.db`, and `/tmp/.ses` (twice, the second time after
  they were deleted). On the second run, about 10 s after OCR started, a
  picos thread connected through the HTTP proxy to
  `mobile.events.data.microsoft.com:443`, completed a TLS handshake,
  sent 85, 405, and 725 bytes, and closed, and the queue table was empty
  afterwards, which fits events deleted once uploaded. So events,
  carrying a device ID, the CPU and OS details, and the process's path,
  reached Microsoft's telemetry collector, twice **[verified]**. With
  the variable set by hand at launch, the AppImage on Ubuntu 24.04 ran
  OCR and loaded the same library, and in over 60 s looked up and
  connected to no such host and made neither the folder nor `/tmp/.ses`
  (n = 1). **[verified on Ubuntu 24.04, X11, 2026-12-11, n = 1]**: the
  release build, with the OCR models, ran OCR on a tilted page for about
  75 s under `strace -f` (`connect`, `sendto`, `sendmsg`); its
  environment held `ORT_DISABLE_TELEMETRY=1`, set by picos itself, ONNX
  Runtime loaded, and picos made no connection to the proxy at all,
  nothing went to `mobile.events`, and neither the `.onnxruntime` folder
  nor `/tmp/.ses` appeared. The two runs at `56024f4` that did send are
  the positive control. On macOS and Windows picos sets nothing, and
  neither was checked. A third-party measurement, not verified here
  ([research.strata2signal.com](https://research.strata2signal.com/onnx-runtime-telemetry-on-linux)),
  reports that Microsoft's builds send telemetry by default on Linux and
  macOS since 1.29, that `DisableTelemetryEvents` does not stop the
  uploader, that only `ORT_DISABLE_TELEMETRY=1` in the environment
  before the library initializes does, and that builds made with
  `--no_telemetry`, such as conda-forge's, carry none. An ONNX Runtime
  built that way would cover every OS (not tried).
- Network requests: the update check, and downloads the user confirms
  (models, updates). Nothing else. The update check asks once, on the first
  launch (a card, "Check for updates automatically?"); when allowed, each
  launch fetches the latest release's `latest.json` from GitHub 4 s after
  start (10 s timeout, failures silent) and, if its version is newer, shows
  a toast. Settings → General turns it on or off; ⌘K → "Check for Updates"
  checks at once and says when picos is up to date or GitHub could not be
  reached.
- Logs stay on the local disk; the user can attach them to a GitHub issue.

### 8.4 Reliability

- Atomic writes (temporary file, then rename).
- "Delete" moves files to the OS trash (`trash` crate) after a
  confirmation that names the file; its button starts focused, so Return
  confirms and Escape cancels. A toast names the file afterwards. Nothing
  touches the file before the confirmation. On macOS the `trash` crate
  asks Finder to move it (its default), so Finder's Put Back can restore
  it; the cost is Finder's trash sound and a one-time macOS prompt to let
  picos control Finder (Automation), and if that is refused the move fails
  with a message. `NSFileManager`, the other method, needs no permission
  but loses Put Back on some macOS versions; Finder was chosen.
- Settings carry a schema version and migrate forward on load. Changes are
  saved 300 ms after the last one, and a pending change is saved before the
  window closes.

## 9. Platform support

| OS | Minimum | Architectures | Webview | Notes |
|---|---|---|---|---|
| macOS | macOS 11 (decided, §3); OCR and AI upscale only on macOS 14 or later on Apple Silicon, hidden elsewhere, since Microsoft's ONNX Runtime 1.31 build requires it and has no Intel version (§6.8). Safari 16.6.1 shipped for macOS 11 **[verified, [TidBITS](https://tidbits.com/watchlist/safari-16-6-1)]**, so the UI build targets WebKit 16; a static check of the build passed in P0 ([p0.md](perf/p0.md)), but running it on a macOS 11 machine is **[to verify]** | Apple Silicon and Intel, as separate builds (as in the `tauri-action` example) | WKWebView | Screen Recording permission for screenshots |
| Windows | Windows 10 version 1803 or later (Tauri prerequisites **[verified]**) | x64 first; arm64 later | WebView2 (Chromium) | Installer bootstraps WebView2 if missing |
| Linux | Built on Ubuntu 22.04 so the binaries run on distributions with that glibc or newer | x86_64 first; aarch64 later | WebKitGTK 4.1 (`libwebkit2gtk-4.1` **[verified]**) | X11 and Wayland. Tauri documents NVIDIA workarounds such as `WEBKIT_DISABLE_DMABUF_RENDERER=1`; picos sets that one where NVIDIA's driver is loaded, as part of its launch environment (below) |

**Launch environment (Linux).** A few settings take effect only from the
environment, read once by the library they govern, so the first thing
picos's `main` does on Linux is check four variables (`launch.rs`). When
any is missing, picos replaces itself (`exec`, the same process) with a
copy started with the missing ones set; one already set, by the user
too, is left as it is, and if the new start fails picos runs without
them. Setting them in the running process (`std::env::set_var`) is
`unsafe` in Rust 2024, since another thread may read the environment at
the same time, and the workspace forbids `unsafe`, hence the new start;
it costs one more run of the dynamic loader, about 1 ms (§8.1).

| Variable | Value | When | Why |
|---|---|---|---|
| `ORT_DISABLE_TELEMETRY` | `1` | Always | Microsoft's ONNX Runtime build sent telemetry on Linux whatever picos asked of the library; only this stopped it (§8.3) |
| `MALLOC_ARENA_MAX` | `2` | Always | glibc gives each thread that allocates an arena of its own, and the arenas kept freed decode buffers: picos held about 1 GB after browsing a folder (§8.1) |
| `MALLOC_MMAP_THRESHOLD_` | `131072` | Always | glibc raises the size from which a block gets memory of its own each time such a block is freed, so later decode buffers stayed in the heap; held at glibc's starting value, each one goes back to the system when freed (§8.1) |
| `WEBKIT_DISABLE_DMABUF_RENDERER` | `1` | NVIDIA's driver loaded (`/proc/driver/nvidia/version` exists) | With NVIDIA's driver, WebKitGTK's DMABUF renderer drew zoom and pan at about 31 fps and took three times as long to start; without the renderer, 62 fps (§8.1, R1 in §12) |

GitHub offers `windows-11-arm`, `ubuntu-22.04-arm`, and `ubuntu-24.04-arm`
runners **[verified]**, so arm64 builds need no extra infrastructure when
they are added.

## 10. Build, test, CI, and release

picos is hosted on GitHub. GitHub Actions builds, tests, and releases it.

### 10.1 Toolchain

| Tool | Version | Notes |
|---|---|---|
| Rust | 1.100.1, pinned in `rust-toolchain.toml` | rustup installs it automatically; ≥ 1.94 is required by `tauri-plugin-dialog` 2.9 and ≥ 1.92 by `tauri` 2.13 **[verified, crates.io]** |
| Bun | 1.4.x | Package manager and script runner |
| Tauri CLI / API | 2.13.0 | `@tauri-apps/cli`, `@tauri-apps/api` |
| Svelte / Vite | 5.60.2 / 8.4.1 | With `@sveltejs/vite-plugin-svelte` 7.3.3 |
| TypeScript | 6.0.3 | `svelte-check` 4.7.9 accepts `^5 \|\| ^6` only; move to 7 once it does |
| NASM | 2.x or 3.x on `PATH` for x86_64 builds | `rav1d` (AVIF) assembles its x86 code with it; Arm builds do not need it. CI installs it (apt on Linux, the official zip checked by SHA-256 on Windows, Homebrew for the Intel macOS target). On the Windows development PC it is the portable zip in `%LOCALAPPDATA%\picos-dev\nasm`, put on `PATH` per shell |

Versions are the npm and crates.io releases current on 2026-12-07. Project
scripts:

| Command | Does |
|---|---|
| `bun run dev` | `tauri dev` with hot reload |
| `bun run check` | `cargo fmt --check`, `cargo clippy -D warnings`, `svelte-check`, and `tsc` for the UI, the tools, and the end-to-end suite |
| `bun run test` | `cargo test` and `vitest` |
| `bun run test:e2e` | Builds the e2e binary and runs the WebdriverIO suite (§10.2) |
| `bun run build` | `tauri build` for the current OS |
| `bun run notices` | Regenerates the third-party notices the About sheet shows (§10.5) |
| `bun run check:notices` | Fails if the committed notices differ from a fresh run |

### 10.2 Testing

| Level | Tool | What it covers |
|---|---|---|
| Rust unit | `cargo test` | Every `Op`, geometry, metadata handling, QR round trips |
| Golden images | `cargo test` with reference outputs and a tolerance | Resize, crop, rotate, stitch, annotate rendering, adjustments |
| Benchmarks | The `bench_fixtures` example of `picos-core` (`bun run bench:fixtures`) and the app's bench mode (`docs/perf/`) | Decode, display, memory; run by hand, results recorded in `docs/perf/` |
| Frontend logic | `vitest`, `svelte-check` | State classes, IPC wrappers, types, and the tools' scripts (`tool/**/*.test.ts`) |
| End to end | WebdriverIO 10.2 with `@wdio/tauri-service` 2.0.0-next.1 and the embedded WebDriver plugin `tauri-plugin-wdio-webdriver` 2.0.0-next.1 | Real app on all three OSes, through the embedded provider everywhere: it is what makes macOS work (`tauri-driver` alone supports only Windows and Linux **[verified]**), and it needs no msedgedriver or WebKitWebDriver. The plugin is compiled in only with the `e2e` cargo feature. The pre-releases are needed because plugin 1.5.1 links GTK 0.18 while Tauri 2.13 links 0.19. `e2e/run.ts` builds into `target/e2e` with the identifier `io.github.asingingbird.picos.e2e` (the single-instance lock is keyed on it, so a running picos cannot swallow the test's launch), generates fixtures at run time, and launches the app once per scenario with a fresh `PICOS_PROFILE_DIR`. Specs read expected text from the message catalogs, so they pass in either language. |

### 10.3 GitHub Actions workflows

| Workflow | Trigger | Jobs |
|---|---|---|
| `ci.yml` | Push to `main` and pull requests | Matrix `ubuntu-22.04`, `windows-latest`, `macos-latest`: check, test, debug build. Caches Cargo and Bun. A `cargo-deny` job on `ubuntu-latest` checks advisories, licenses, bans, and sources, a `notices` job regenerates the third-party notices and fails when the committed file differs, and a `lockfile` job fails when `bun.lock` records a download URL (§10.5). |
| `e2e.yml` | Push to `main`, pull requests, nightly (03:17 UTC), manual | WebdriverIO end-to-end tests on the three OSes (Linux under Xvfb); uploads `target/e2e/logs` on failure |
| `release.yml` | Push of a `v*` tag | `tauri-apps/tauri-action@v1` on `macos-latest` (`--target aarch64-apple-darwin` and `--target x86_64-apple-darwin`), `ubuntu-22.04`, `windows-latest`, in the `release` environment, so each run waits for the owner's approval: every bundle plus a signature for each one the updater installs, in a **draft** GitHub Release **[verified, tauri-action README]**. A `manifest` job then writes `latest.json` from the draft's assets (`tool/release/updater-manifest.ts`) and fails if any platform lacks its bundle or signature. A maintainer reviews the draft and publishes it. |

Secrets exist only in the `release` environment (created 2026-12-10), never
as repository secrets. Today they are the updater key and its password,
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and
the macOS signing certificate with its key and password,
`MACOS_CERTIFICATE` (a base64 PKCS#12 file) and
`MACOS_CERTIFICATE_PASSWORD` (§10.4). A job
reads them only if it names `environment: release`, runs for a tag
matching `v*`, and the owner approves it in the run (required reviewer
`asingingbird`, self-review allowed, no admin bypass). A workflow pushed to
a branch with a leaked token, or a pull request from a fork, gets nothing.

### 10.4 Release and update

- **Versioning:** SemVer, one version for the whole app, `CHANGELOG.md` per
  release.
- **Bundles:** macOS `.dmg`; Windows NSIS `.exe` and `.msi`; Linux
  `.AppImage`, `.deb`, and `.rpm`. Package managers (Homebrew, winget,
  Flathub) come after the first stable release.
- **File associations on Windows:** Tauri's NSIS installer makes the app
  the class of every extension it associates (`HKCU\Software\Classes\.jpg`
  = `picos.jpeg`), since `rank: "Alternate"` only reaches macOS, and its
  uninstaller writes back an empty class where there was none, hiding
  Windows' own (`jpegfile`), and leaves `<class>_backup` values. picos only
  asks to be offered in "Open with", so
  `app/src-tauri/windows/installer-hooks.nsh` restores each extension's
  class after installing, lists picos in its `OpenWithProgids` instead,
  and removes everything picos added after uninstalling; the user's
  default apps (`UserChoice`) are never touched. A test keeps the hooks'
  list of extensions equal to `tauri.conf.json`'s. Verified on the
  development PC for install, reinstall, and uninstall
  ([ROADMAP.md](ROADMAP.md), P1).
- **File associations in the MSI:** worse with Tauri's own WiX template.
  The per-machine install made picos the machine-wide class of every
  extension (`HKLM\Software\Classes\.jpg` read `picos.jpg` instead of
  `jpegfile`), and uninstalling deleted each extension's whole key there,
  taking Windows' class, `Content Type`, and other apps' `OpenWithProgids`
  with it **[verified on the development PC, whose keys were restored from
  an export]**. `app/src-tauri/windows/main.wxs` is Tauri 2.13's template
  with the association block replaced: it writes picos's own ProgIDs and
  one `OpenWithProgids` value per extension, so uninstalling removes
  exactly those; it must follow Tauri's template when Tauri is upgraded.
  With it, install and uninstall left all 24 extension keys (HKLM and HKCU)
  byte-identical, and picos was in "Open with" for all 12 extensions
  **[verified]**. Both installers name the publisher "The picos
  contributors"; without it Tauri derived "github" from the identifier,
  which Windows showed as the publisher and used in registry paths.
  Tauri's NSIS uninstaller keeps `HKCU\Software\<publisher>\picos`, the
  install folder, unless the user also deletes the app's data, and a later
  MSI installs into that folder **[verified]**.
- **Linux packages** (2026-12-11, at `56024f4`): on fresh Ubuntu 22.04
  and 24.04, `apt install ./picos_0.1.2_amd64.deb` pulled in `libgbm1`
  (the package declares `libgbm1`, `libwebkit2gtk-4.1-0`, and
  `libgtk-3-0`), and on Fedora 45 `dnf install` pulled in `mesa-libgbm`
  (declared: `libgtk-3.so.0`, `libwebkit2gtk-4.1.so.0`, `mesa-libgbm`);
  on all three `ldd /usr/bin/picos` found the Wayland, GBM, and DRM
  libraries, none missing and no PipeWire, and picos started and showed
  an image **[verified]**. The AppImage ran on Arch with no WebKitGTK
  installed, given the desktop's base libraries it leaves out (X11, XCB,
  fontconfig, FreeType, HarfBuzz, FriBidi, Wayland, Mesa, libdrm,
  libglvnd, fonts): it ran the WebKitGTK it bundles and opened a JPEG and
  a WebP **[verified]**. The published 0.1.1 `.deb` on Ubuntu 24.04 left
  GNOME's default apps as they were (Image Viewer for JPEG, PNG, GIF,
  WebP, BMP, TIFF, AVIF, JPEG XL, and HEIF) and made picos the handler
  only for the RAW types tried (CR3, NEF, ARW), which nothing else there
  registers. `xdg-mime query default` stayed the same for JPEG, PNG, GIF,
  WebP, BMP, and TIFF, but for `image/avif`, which had no explicit
  default, its implicit pick moved from Firefox to picos. picos was
  registered and recommended for all twelve types; Files' Open With
  listed it under Recommended Apps for a `.jxl` and a JPEG, with Image
  Viewer the default and "Always use for this file type" off, and opened
  the `.jxl` at its place in the folder ("3 of 4"). Uninstalling removed
  `/usr/bin/picos`, `picos.desktop`, and picos from `mimeinfo.cache`, and
  put `xdg-mime`'s picks back **[verified]**. Not tried: the `.rpm` on a
  Fedora desktop, the app-menu entry by eye (the `.desktop` file was
  checked instead), and Files' Open With with this build's own `.deb`.
  Without an installed `.desktop` file whose `StartupWMClass` matches
  picos's `WM_CLASS` ("picos", "Picos"), as for a build run from
  `target/` or an AppImage started directly, GNOME Shell 46 shows a
  generic gear in the dock even when the window sets its own icon
  (`_NET_WM_ICON`); with one it shows picos's icon. The `.deb`'s
  `picos.desktop` sets `StartupWMClass=picos`.
- **Updates:** `tauri-plugin-updater` 2.14.1, called from
  `app/src-tauri/src/update.rs` only. It reads
  `https://github.com/asingingbird/picos/releases/latest/download/latest.json`,
  which names, for each system, the bundle that system installed from:
  `darwin-aarch64-app` and `darwin-x86_64-app` the `.app.tar.gz`,
  `linux-x86_64-appimage`, `-deb`, and `-rpm` those packages,
  `windows-x86_64-nsis` the setup `.exe` and `windows-x86_64-msi` the
  `.msi`. `latest` skips drafts and pre-releases, so publishing the draft
  is what offers the update.
  - **The toast** says "picos 0.2.0 is available" with **Update**, which
    opens a sheet: what happens, a warning when an edit is unsaved, the
    download's progress with Cancel, then the install. The bundle is
    checked against the public key in `tauri.conf.json` before anything
    is replaced. On Windows the installer runs (NSIS in passive mode with
    `/UPDATE`, which skips the uninstall-first page and keeps shortcuts;
    the file-association hooks run as on a normal install) and picos
    exits, and the installer opens it again; on macOS and Linux picos
    replaces itself and restarts. A `.deb` or `.rpm` copy, told by the
    bundle type stamped in its binary, is installed by picos itself
    (`package` in `update.rs`) rather than by the plugin: it writes the
    downloaded, signature-checked package into a new folder only the
    user can open (mode 0700) and runs `pkexec dpkg -i` or
    `pkexec rpm -U` once, which asks for the administrator password in
    polkit's dialog, with no zenity, kdialog, or `sudo` after it. When
    `pkexec` exits with 126 (the dialog dismissed) or 127 (not
    authorized), or is missing, picos says "picos isn't allowed to
    replace itself…"; any other failure gives the general message. The
    AppImage, Windows, and macOS go through the plugin as before.
    **[verified on Windows, 2026-12-10]**: a signed 0.1.0 NSIS install on
    the development PC found 0.1.1 through a local `latest.json` (the
    palette and the toast), downloaded it, and the installer replaced it
    and opened 0.1.1; the file associations (`OpenWithProgids`, the
    `picos.*` classes) and the Start-menu shortcut were as before. A
    0.1.2 whose signature belonged to
    another file was refused ("The download didn't match its signature")
    and nothing was installed. Up to date and server down gave their
    messages. Then through GitHub: the published v0.1.1, installed per user
    from its setup `.exe`, found the published v0.1.2 at launch; Update and
    Install Update replaced it, and picos reopened as 0.1.2 (About says
    0.1.2) with the uninstall entry, file associations and Start-menu
    shortcut as before, and then reported itself up to date. **[verified on
    macOS 27.2, 2026-12-10]**: the published v0.1.1 from its DMG found
    v0.1.2 at launch (about 5 s); Install Update downloaded 11.1 MB and
    picos reopened as 0.1.2 within 2 s, with no new Gatekeeper prompt; the
    replaced app is ad hoc signed, passes `codesign --verify --deep
    --strict`, and has no quarantine mark. A copy owned by `root:wheel` (not
    writable by the user) made macOS ask "要允许“picos”作为管理员访问吗？"
    for the user's password; refusing showed "picos isn't allowed to
    replace itself…" and left 0.1.1, and allowing installed 0.1.2, now
    owned by the user who updated (`cb:staff`), no longer by root. That ran
    as an administrator; a standard user was not tried. Check for Updates
    in the updated app said "picos is up to date.", and through an
    unreachable proxy "Couldn't reach GitHub to check for updates."
    Screen Recording did not survive that update: a 0.1.1 allowed to
    capture asked again as 0.1.2, while System Settings still showed picos
    switched on. Turning the switch off and on did not help; removing picos
    from the list and allowing it again did (n = 1, 2026-12-10). macOS
    knows an ad hoc app by its exact code, so releases are now signed with
    one certificate ("Code signing" below), and picos's alert for a missing
    permission says to remove and allow it (§6.5). **[verified on Ubuntu
    24.04, X11, 2026-12-11]**: the published v0.1.1 AppImage in
    `~/Applications` found v0.1.2 through Check for Updates (the automatic
    check's toast had come and gone before it was watched); Install Update
    replaced the file in place with v0.1.2 (the published AppImage's MD5)
    under its old name, `picos_0.1.1_amd64.AppImage`, and 10.5 s later
    0.1.2 was running, whose About said 0.1.2 and whose Check for Updates
    said "picos is up to date.". The published 0.1.1 `.deb`, through the
    plugin, ran `pkexec dpkg -i` on the downloaded package, shown as
    GNOME's Authentication Required dialog; with the password it
    installed 0.1.2 (`dpkg -l`, `/usr/bin/picos` replaced), and picos
    started again said 0.1.2 and up to date. Whether it reopened by itself
    was not observed in this run, because picos ran as a transient
    systemd user service, which ends with its main process. With the
    dialog cancelled, `tauri-plugin-updater` 2.14.1 fell back from
    `pkexec` to a zenity (or kdialog) password box for `sudo -S`, then to
    `sudo` in a terminal, so a second box asked "Enter your password to
    install the update:", and only when that was cancelled too did 0.1.1
    say "The update couldn't be installed. Download it from the release
    page instead.", its own text; hence picos's own install above.
    **[verified on Ubuntu 24.04, X11, 2026-12-11, the install step
    only]**: `pkexec dpkg -i` of a newer `.deb`, run through picos's
    `install_package` in a throwaway test, with GNOME's password dialog
    cancelled, exited with 126, which picos reports as `denied` (the
    kind behind "picos isn't allowed to replace itself…"); no zenity box
    showed and nothing was installed. The whole update with picos's own
    install (download, install, restart) needs a signed newer release
    and was not run, and the `.rpm` was not tried.
  - **A copy not installed from a bundle** (`tauri dev`, `cargo run`, the
    binary of `--no-bundle`) carries no bundle type, so the toast offers
    **View**, which opens the release page, and picos never replaces it.
    On macOS picos requires its binary to be inside a `.app`, since the
    updater replaces the folder above `Contents/MacOS`. **[verified on
    macOS 27.2]**: the v0.1.1 binary run outside its bundle showed "picos
    0.1.2 is available" with View, which opened the v0.1.2 release page.
    Run from a path through a symlink (`/tmp/…` instead of
    `/private/tmp/…`, bundled or not), every check failed (5 of 5) while
    the same files at the real path worked (2 of 2): Tauri refuses an
    executable path with a symlink on macOS. picos said "Couldn't reach
    GitHub to check for updates" for any failure; it now says that only
    when GitHub cannot be reached, and otherwise "picos couldn't check for
    updates from here. The release page has the newest version." with
    View **[verified on macOS 27.2, 2026-12-10]**: through `/tmp` (1 of 1);
    the same build at its real path said it is up to date.
  - **Signing:** the updater signing key was generated on 2026-12-10 with
    `tauri signer generate`, password-protected. The private key and its
    password are the `release` environment's secrets (§10.3) and are kept
    by the owner offline. `release.yml` turns on
    `bundle.createUpdaterArtifacts` for its builds only, so local builds
    need no key.
- **Code signing:** none from Apple or Microsoft (decided 2026-12-09, §13).
  Developer ID signing and notarization need a paid Apple Developer
  membership, and Windows signing a certificate or a signing service.
  Instead:
  - **macOS:** `release.yml` signs the bundle with picos's own
    self-signed certificate (common name `picos`, RSA 3072, valid for 20
    years, made 2026-12-10), the same for every release (decided
    2026-12-10; ad hoc before). A step imports it from the
    `MACOS_CERTIFICATE` and `MACOS_CERTIFICATE_PASSWORD` secrets (§10.3)
    into a keychain of its own, and Tauri signs the whole bundle with
    `APPLE_SIGNING_IDENTITY=picos`; Tauri's own import
    (`APPLE_CERTIFICATE`) finds only certificates Apple issued. A bundle
    that is only linker-signed, as Rust leaves it, is called "damaged"
    when downloaded and cannot be opened; signed ad hoc or with a
    certificate macOS does not trust, macOS says it could not verify the
    app, and Privacy & Security offers Open Anyway (measured with Tauri on
    macOS 26 by [another project](https://github.com/yw0nam/YUI/issues/1691);
    **[verified for picos 0.1.1 on macOS 27.2, 2026-12-10]**: the
    Safari-downloaded DMGs are `Signature=adhoc` with no hardened runtime
    and pass `codesign --verify --deep --strict`; the app copied to
    Applications said "未打开“picos”. Apple 无法验证“picos”是否包含可能危害
    Mac 安全或泄漏隐私的恶意软件。" with Done, then Privacy & Security showed
    "已阻止“picos”以保护 Mac。" with Open Anyway, which asked once more and
    for the password; afterwards picos opened without asking, and
    downloaded ONNX Runtime loaded for OCR). A quarantined copy signed
    with a self-signed certificate got the same first dialog, and `spctl`
    rejects it as it rejects an ad hoc one (n = 1; Open Anyway was not
    repeated). macOS knows an ad hoc app by its exact code (its designated
    requirement is its `cdhash`), so each update was a new app that lost
    Screen Recording (above); a certificate's requirement is
    `identifier "io.github.asingingbird.picos" and certificate root =
    H"…"`, which every release meets. **[verified on macOS 27.2,
    2026-12-10]**: a copy signed with a test certificate and allowed to
    capture, replaced by a build of another `cdhash` signed with the same
    certificate, captured without asking, while the first copy, a new
    identity, had been asked (n = 1 each); `bun tauri build` with
    `APPLE_SIGNING_IDENTITY=picos` signs the bundle with no hardened
    runtime flags, and it passes `codesign --verify --deep --strict`. The
    first update from an ad hoc release to a certificate-signed one still
    asks once. The owner keeps the certificate and its key offline, as the
    updater key: a release signed with another certificate would ask
    again. The hardened runtime is off
    (`bundle.macOS.hardenedRuntime`): its library validation loads only
    libraries signed by Apple or by the app's team, and an app without a
    Team ID has none, so ONNX Runtime, which picos downloads and loads
    (§6.8), would be refused
    ([Apple](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.disable-library-validation)).
    Notarizing later needs the hardened runtime back on with
    `com.apple.security.cs.disable-library-validation`.
  - **Windows:** SmartScreen shows "Windows protected your PC" for the
    unsigned installers until the user chooses More info → Run anyway;
    Windows 11's Smart App Control, when on, blocks them outright
    ([Microsoft](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)).
  - **Linux:** packages and the AppImage need no signature.
  - The README and each release's notes give these first-open steps.

### 10.5 Open-source project files

`LICENSE-MIT` and `LICENSE-APACHE`, `README.md`, `CONTRIBUTING.md`,
`CODE_OF_CONDUCT.md`, `SECURITY.md` (GitHub private vulnerability
reporting), issue and pull request templates, and Dependabot for Cargo,
Bun, and Actions updates.
`cargo-deny` checks licenses and security advisories on every pull request,
and a generated third-party notices file (including the Inter font's OFL
notice) ships inside the app's About window.

- **Community files.** `CONTRIBUTING.md` covers setup on each OS, the
  checks and tests, the conventions, and the commit format.
  `CODE_OF_CONDUCT.md` is the Contributor Covenant 3.0 (CC BY-SA 4.0); it
  has no private contact address yet **[to verify: the owner adds one]**.
  `SECURITY.md` takes reports through private vulnerability reporting and
  names what counts (§8.2). `.github/ISSUE_TEMPLATE` has issue forms for
  bugs and feature requests, and its `config.yml` points security reports
  to `SECURITY.md`; `.github/pull_request_template.md` holds a checklist.
- **Dependabot** (`.github/dependabot.yml`) looks weekly at Cargo, Bun
  (`bun.lock`), and GitHub Actions. Minor and patch updates come as one
  pull request per ecosystem, majors one by one. It leaves `global-hotkey`
  and `xcap` alone (the patched copies in `vendor/`), and TypeScript majors
  (§10.1). It offers only patch releases of `windows`, `moxcms`, and
  `lopdf`, which picos keeps at the versions Tauri and xcap, `image`, and
  `printpdf` use: a newer one alone adds a second copy, and `printpdf`'s
  documents stop matching `lopdf`'s types (2026-12-11, pull requests 1 to
  3). `@types/node` stays on Node 24's major, the version the tooling runs
  on.
- **`bun.lock` names no registry.** Bun writes an empty URL for a package
  from registry.npmjs.org and the full download URL for one from any other
  registry, mirrors included, so a lockfile written through a mirror sends
  every install to that mirror. Tencent's mirror refused Dependabot's
  first Bun run with HTTP 567 (2026-12-10). The `lockfile` job in `ci.yml`
  fails when `bun.lock` records a URL; CONTRIBUTING.md says how to change
  dependencies from behind a mirror, and installs from the lockfile still
  use the mirror set in `~/.npmrc`.
- **cargo-deny** (`deny.toml`, the `cargo-deny` job in `ci.yml`, cargo-deny
  0.22.2 through `EmbarkStudios/cargo-deny-action` v2.1.5) checks the
  graph of the four release targets with all features. Vulnerabilities,
  unsound and yanked crates, and unmaintained direct dependencies fail;
  RUSTSEC-2026-0543 (chrono unmaintained, no vulnerability) is ignored.
  Licenses must be on the permissive list; MPL-2.0 is allowed only for
  `avif-parse` and five crates under Tauri (`cssparser`,
  `cssparser-macros`, `dtoa-short`, `selectors`, `option-ext`).
  `openssl-sys` and `aws-lc-sys` are banned (picos uses rustls on ring),
  and crates come from crates.io only.
- **Third-party notices.** `bun run notices` runs `tool/notices/generate.ts`,
  which writes `app/src/features/about/third-party-notices.json`: on
  2026-12-12, 622 components and 308 distinct license texts (591 KB). It
  takes three sources:
  - *Rust crates:* cargo-about 0.9.3 (MIT OR Apache-2.0) with
    `tool/notices/about.toml`: the crates of the workspace for the four
    release targets (`x86_64-pc-windows-msvc`, `aarch64-apple-darwin`,
    `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`), without build and
    dev dependencies or picos's own crates (`publish = false`), with each
    crate's own license files where it has them and the SPDX text where it
    has none. 603 crates, `vendor/xcap` (Apache-2.0),
    `vendor/global-hotkey` (Apache-2.0 OR MIT), and `ksni` (Unlicense)
    among them. A crate
    offering a choice is noted under MIT, else Apache-2.0, else the other
    permissive licenses in the order `about.toml` gives; with Apache-2.0
    after BSD-3-Clause the file grew from 466 KB to 530 KB of texts. It
    runs offline (`--frozen`) and stops on a crate whose license it cannot
    establish (`--fail`).
  - *npm packages:* a Vite build of the UI in memory, with a plugin that
    records each module with code in the output and the source of each
    asset, so only what reaches the bundle counts and dev-only packages
    never do: 17 packages (Svelte, Bits UI and the packages it pulls in,
    Lucide, the Tauri API and its dialog and opener plugins,
    `@fontsource-variable/inter`, and `vite` for the modulepreload
    polyfill it adds), each with its LICENSE files. Three need help,
    written down in the script: `vite`'s `LICENSE.md` is cut before the
    licenses of what its CLI bundles, the dialog and opener packages ship
    only `LICENSE.spdx` and take the text of their Rust crate, and
    `svelte-toolbelt` declares no license (its LICENSE is MIT).
  - *Bundled files:* Inter 4.001 (OFL-1.1, with
    `crates/picos-core/assets/fonts/Inter-LICENSE.txt`), the TTFs
    picos-core embeds and the annotate stage loads; and Microsoft's
    WebView2 loader, `WebView2LoaderStatic.lib` from WebView2 SDK
    1.0.3800.47, which `webview2-com-sys` 0.39.1 links into Windows builds
    statically (the file is byte-identical to the SDK package's), with
    the SDK's `LICENSE.txt` as `tool/notices/WebView2-LICENSE.txt`
    **[verified]**. The generator stops when the bundle takes a file from
    the repository outside `app/` that has no notice, and when
    `webview2-com-sys` changes version, until the SDK it ships is checked.

  The file stores each text once (LF line ends) and lists one component
  and one text per line, so a change reads as a small diff. `bun run
  check:notices` regenerates it in memory and fails, naming the components
  that changed, when it differs from the committed file; the `notices` job
  in `ci.yml` runs it on Ubuntu after `cargo fetch --locked`, with
  cargo-about 0.9.3 from `taiki-e/install-action`. On the development PC
  the file regenerates byte for byte, also from an empty Cargo home, and
  the check failed on an altered copy **[verified]**. A change to
  `Cargo.lock` or `bun.lock` that touches a shipped dependency therefore
  needs `bun run notices` in the same commit. Not covered: the libraries
  the AppImage carries from the build machine (Tauri's bundler copies
  WebKitGTK's helper processes and runs linuxdeploy's GTK plugin, which
  deploys GTK and the shared libraries picos links); their notices are not
  in the file yet. The AppImage of `56024f4` carries 170 shared libraries
  from 112 Ubuntu 22.04 packages, 241 MiB unpacked, with the packages'
  copyright files under `usr/share/doc` **[verified, 2026-12-11]**: LGPL
  for GTK 3.24.33, WebKitGTK 2.50.4, GLib, GStreamer, libsoup, and
  GnuTLS; GPL-2+ alone for `libjbig0` (through libtiff); parts under
  GPL-3 in `dconf-gsettings-backend`, `libgcrypt20`, ICU (`libicu70`),
  and `libtiff5` (Hylafax); and many X and XCB libraries under MIT.
  `dpkg` matched three `-dev` packages, for the loader modules of
  gdk-pixbuf, Pango, and librsvg. How to list them in the notices is open
  **[to verify]**. The `.deb` and `.rpm` use the distribution's packages
  instead.
- **About sheet** (`app/src/features/about/`). *About picos* is in the ⋯
  menu and the command palette (Window group, no default key). On macOS
  the menu bar is Tauri's default one, whose About item opened the
  standard About panel (name, version, copyright, but no license or
  notices); `menu.rs` replaces that item with one of the same label that
  emits `about-requested`, on which the main window opens the sheet
  (**[verified on macOS 27.2]**, also while the window is minimized: the
  sheet waits in it). Windows and Linux have no menu bar. The sheet
  shows the app icon (`app/icon.svg`), the name, the version Tauri reports
  (`getVersion()`, the workspace `Cargo.toml` version), "Licensed under
  MIT OR Apache-2.0", the copyright line (a test keeps both equal to
  `tauri.conf.json`'s), a button that opens the repository, and, where OCR
  and AI upscale are offered, a note that ONNX Runtime (MIT) and their
  models (Apache-2.0, BSD-3-Clause) download on first use under their own
  licenses (§6.8). *Third-Party Notices* turns the sheet into a search
  field, the components grouped by kind (fonts, native libraries, npm
  packages, Rust crates) in a list box the arrow keys, Home, and End move
  through, and the chosen component's license expression and texts
  beside it, selectable and a tab stop of its own so the keyboard can
  scroll it. The file loads through a dynamic import, as a chunk of its
  own, the first time the notices open; Tauri compresses release assets
  with Brotli at quality 9, at which the chunk is 34.7 KB (577 KB
  uncompressed), what it adds to the binary **[verified on the chunk; not
  measured in an installer]**. **[verified on Ubuntu 24.04, X11,
  2026-12-11]**: in WebKitGTK typing `gtk` filtered the list (gtk,
  gtk-sys, gtk3-macros, webkit2gtk…); Tab put a visible ring on the
  list's row and on the license pane; ↓, ↑, Home, and End moved through
  the list; ↓ and Page Down scrolled the pane; a selected passage copied
  as plain text; both read well at 130 % dark and 90 % light; Source Code
  on GitHub opened the repository in the default browser. The pane wraps
  a line a word too long, leaving one-word lines ("THE"). Native
  Libraries lists only the WebView2 loader on Linux, not the libraries
  the AppImage carries (above).

## 11. Dependencies

Latest stable versions and licenses as published on crates.io and npm on
2026-12-07. Exact versions are pinned when each phase adds the dependency.

| Purpose | Package | Version | License |
|---|---|---|---|
| App shell | `tauri` | 2.13.0 | Apache-2.0 OR MIT |
| Plugins | `tauri-plugin-dialog`, `-clipboard-manager`, `-global-shortcut` (over `global-hotkey`, a copy that tells a chord another app holds on macOS, `vendor/global-hotkey`), `-opener`, `-single-instance`, `-updater` | 2.4.1–2.14.1; `global-hotkey` 0.8.0 | Apache-2.0 OR MIT |
| Decode / encode | `image` | 0.25.10 | MIT OR Apache-2.0 |
| Fast JPEG decode | `zune-jpeg` | 0.5.15 | MIT OR Apache-2.0 OR Zlib |
| Thumbnails of JPEGs at reduced scale | `jpeg-decoder` | 0.3.2 | MIT OR Apache-2.0 |
| Resize | `fast_image_resize` | 6.2.0 | MIT OR Apache-2.0 |
| EXIF read | `kamadak-exif` | 0.6.2 | BSD-2-Clause |
| AVIF decode | `avif-decode` over `rav1d` (a Rust port of dav1d) and `avif-parse` | 3.0.0, 1.1.0, 2.1.0 | BSD-3-Clause, BSD-2-Clause, **MPL-2.0** (file-level copyleft: its source, as published on crates.io, stays available; picos does not modify it) |
| YUV to RGB (via `avif-decode`) | `yuv` | 0.8.21 | BSD-3-Clause OR Apache-2.0 |
| Metadata write / strip | `img-parts` | 0.4.2 | MIT OR Apache-2.0 |
| Color management (the eyedropper and palettes, §6.10; lossy JPEG XL, §6.1; display is the webview's, §6.1) | `moxcms` (feature `extended_range`), the version `image` already depends on | 0.8.1 | BSD-3-Clause OR Apache-2.0 |
| Annotation rendering (§6.4) | `resvg` and `usvg`, over `tiny-skia`, `fontdb`, `harfrust`, and `skrifa` | 0.51.0, 0.51.0, 0.12.0, 0.24.0, 0.16.2, 0.50.0 | Apache-2.0 OR MIT; BSD-3-Clause; MIT; MIT; MIT OR Apache-2.0 |
| Annotation and watermark fonts | Inter SemiBold and Inter Regular TTF (`crates/picos-core/assets/fonts`), embedded in the binary | 4.001 | OFL-1.1 |
| QR decode | `rxing` | 0.9.4 | Apache-2.0 |
| QR encode | `qrcode` | 0.15.0 | MIT OR Apache-2.0 |
| Screen capture | `xcap` (a copy without the Wayland video recorder, `vendor/xcap`) | 0.9.11 | Apache-2.0 |
| macOS settings and displays | `objc2-app-kit` (`NSWorkspace`: Reduce motion, §7.6) and `objc2-core-graphics` (the Screen Recording check, a display's color profile, §6.5, §6.10), both already in Tauri's tree | 0.3.2, 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Linux windows, clipboard, and accessibility | `gtk`, `gdkx11`, and `webkit2gtk` (the clipboard for images too large for one X request, §6.1; the capture overlay's full screen and focus on X11, §6.5; ATK announcements, §7.6; a reload when WebKit's web process dies, §8.1), all already in Tauri's tree | 0.19.0, 0.19.0, 3.1.0 | MIT |
| ML runtime | `ort` | 2.0.0-rc.15 | MIT OR Apache-2.0 |
| OCR models | PP-OCRv6 small, PP-OCRv5 Korean recognizer (PaddleOCR), downloaded from the mirror (§6.8) | `ocr/pp-ocrv6-small/v1` | Apache-2.0 |
| AI upscale models | Real-ESRGAN `realesr-general-x4v3` and `RealESRGAN_x4plus`, converted to ONNX by `tool/upscale/convert.py`, downloaded from the mirror (§6.8) | `upscale/*/v1` | BSD-3-Clause (the conversion script's RRDBNet definition: Apache-2.0) |
| ONNX Runtime | Microsoft's release library, loaded at run time (§6.8) | 1.31.0 | MIT |
| JPEG XL | `jxl-oxide` (features `rayon`, `moxcms`) | 0.12.6 | MIT OR Apache-2.0 |
| HEIC | The OS's decoder (§6.1) through `picos-oscodec`: `windows` (WIC; features `Win32_Foundation`, `Win32_Graphics_Imaging`, `Win32_System_Com`), `objc2-image-io` with `objc2-core-graphics` and `objc2-core-foundation` (ImageIO), `libloading` (libheif, loaded at run time, never linked) | 0.62.2, 0.3.2, 0.3.2, 0.3.2, 0.9.1 | MIT OR Apache-2.0; Zlib OR Apache-2.0 OR MIT (the three objc2 crates); ISC |
| RAW | The embedded preview, read by picos (§6.1) | — | — |
| PDF (§6.10) | `printpdf` (no default features), `lopdf`, `flate2` | 0.13.1, 0.47.0, 1.1.11 | MIT AND BSD-3-Clause; MIT; MIT OR Apache-2.0 |
| Trash | `trash` | 5.4.0 | MIT |
| Local dates (screenshot names, batch `{date}`) | `chrono` (`clock` and `std` only) | 0.4.45 | MIT OR Apache-2.0 |
| Parallelism / cache / hashing | `rayon`, `lru`, `blake3` | 1.12.0, 0.19.2, 1.8.9 | MIT OR Apache-2.0; MIT; CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception |
| UI framework | `svelte` | 5.60.2 | MIT |
| Headless components | `bits-ui` | 2.24.0 | MIT |
| Icons | `@lucide/svelte` | 1.88.0 | ISC |
| Font | `@fontsource-variable/inter` | 5.3.1 | OFL-1.1 |
| Tests | `vitest` | 5.1.2 | MIT |
| End-to-end tests (dev only) | `webdriverio` and `@wdio/*`, `@wdio/tauri-service`, `tauri-plugin-wdio-webdriver` | 10.2.0, 2.0.0-next.1, 2.0.0-next.1 | MIT |
| Third-party notices (dev only, §10.5) | `cargo-about` | 0.9.3 | MIT OR Apache-2.0 |

## 12. Risks

| # | Risk | Evidence | Mitigation | Phase |
|---|---|---|---|---|
| R1 | Slow or broken rendering in WebKitGTK on Linux, especially with NVIDIA drivers | Tauri's [Linux graphics page](https://tauri.app/develop/debug/linux-graphics) lists blank windows, flicker, and silent WebGL slow paths; the [Orrery](https://hankanman.github.io/Orrery/rendering-performance) app left Tauri over it. **Measured 2026-12-11** on the NVIDIA reference machine (§8.1, [p1.md](perf/p1.md#linux-2026-12-11)): at `56024f4` zoom and pan ran at 31–32 fps with most frames dropped, so the gate failed, and with WebKitGTK's DMABUF renderer off (`WEBKIT_DISABLE_DMABUF_RENDERER=1`) at 62 fps with at most one frame dropped (n = 3 each). picos now turns that renderer off at launch where NVIDIA's driver is loaded (§9), and as shipped zoom and pan ran at 62 fps, one zoom frame dropped in one run of three: the gate passes on that machine (n = 3) | No WebGL, no blur; test on NVIDIA in P0; on Linux the DMABUF renderer off where NVIDIA's driver is loaded (§9). **Gate:** if zoom and pan are not smooth there, revisit the UI framework (GPUI was the runner-up) before P1 | P0 |
| R2 | The three webviews differ in codecs, color management, and CSS details | Tauri renders through WebView2, WKWebView, and WebKitGTK, whose version varies by distribution | Rust decodes every format not supported everywhere; visual tests on all three OSes | P0–P1 |
| R3 | Moving pixels through IPC freezes the UI | Benchmark in §5.4 | `picos://` protocol only, enforced in code review | All |
| R4 | Screen capture differs per OS | macOS needs Screen Recording permission; Wayland restricts capture and window placement | Permission onboarding on macOS; desktop portal path on Wayland | P4 |
| R5 | Annotation preview and export differ | Two SVG renderers (the webview, and `resvg` in Rust) draw one SVG; fonts and antialiasing can differ | One SVG the UI makes (§6.4); the bundled Inter in both; the `annotate` end-to-end test compares the preview with the export per shape on every OS | P3 |
| R6 | ONNX Runtime acceleration or size disappoints | **Measured 2026-12-09** ([p5.md](perf/p5.md)): the runtime adds 17.6 MB (Windows) to 45.2 MB (macOS) to the first download, outside the installer. Microsoft's Windows library has no DirectML and its DirectML package stops at 1.24, so AI upscale runs on the CPU there: on a Core i9-13900K, Fast took 2.8 s for a 512 px image and 20–38 s for 1 to 4 MP, Quality 42 s, 90–125 s for 1 MP, and 6.4 minutes for 4 MP, with up to 1.05 GB of memory. Core ML on Apple Silicon is **[to verify]** | `load-dynamic`; CPU fallback; Fast as the default, Quality offered behind a progress bar; Cancel within milliseconds | P5 |
| R7 | HEIC and RAW bring LGPL code and HEVC patent exposure | `rawler` is LGPL-2.1 on crates.io; libheif is LGPL | **Resolved 2026-12-09:** HEIC through the OS's decoder and RAW through its embedded preview, so neither LGPL code nor an HEVC decoder ships in picos | P5 |
| R8 | `tauri-specta` or TypeScript 7 does not work with the current tooling | **Resolved in P0:** `tauri-specta` stable targets Tauri 1; `svelte-check` rejects TypeScript 7 | Hand-written IPC types; TypeScript pinned to 6.0 | P0 |
| R9 | Losing the updater signing key | Tauri docs: updates cannot be published to existing installs without it | Offline backup; documented recovery procedure | P6 |
| R10 | Scope creep toward a full editor | — | The non-goals in §2 | Ongoing |
| R11 | The end-to-end harness depends on pre-releases | `tauri-plugin-wdio-webdriver` 1.5.1 cannot link with Tauri 2.13 (GTK 0.18 against 0.19), so the suite pins 2.0.0-next.1 of the plugin and the service | Test builds only, behind the `e2e` feature; move to the stable 2.x releases when they ship | P1 |
| R12 | AVIF makes every x86_64 build need NASM and adds 3.6 MB to the binary | `rav1d`'s default `asm` feature, which `avif-decode` enables on x86; [p1.md](perf/p1.md) | NASM installed in every workflow; the installer is 4.2 MiB against the 15 MB budget | P1 |

## 13. Open decisions

| Decision | Options | Proposal or decision |
|---|---|---|
| License | MIT OR Apache-2.0 / MPL-2.0 / GPL-3.0 | **Decided:** MIT OR Apache-2.0 |
| App identifier | Reverse-DNS name | **Decided:** `io.github.asingingbird.picos` (the repository is `asingingbird/picos`) |
| Minimum macOS version | 10.15 / 11 / 12 | **Decided:** macOS 11 |
| arm64 builds at launch | Yes / later | Later, once x64 releases are stable |
| Code signing at launch | None / macOS only / both | **Decided (2026-12-09):** none from Apple or Microsoft; the macOS bundle is signed with picos's own self-signed certificate (decided 2026-12-10, ad hoc before), so Gatekeeper offers Open Anyway and Screen Recording survives updates (§10.4) |
| HEIC and RAW support | Built in / optional download / skip | **Decided (2026-12-09):** HEIC through the OS's decoder (ImageIO, WIC, libheif where installed); RAW through the full-size JPEG preview the camera embeds |
| Languages at launch | English / English + Simplified Chinese / more | **Decided:** English and Simplified Chinese |
| Update checks | On by default / ask on first run | **Decided:** ask on first run (§8.3) |
| AVIF transport | The webview where it decodes AVIF / Rust everywhere | **Decided:** Rust everywhere (§6.1). Linux's WebKitGTK cannot decode AVIF, and thumbnails need Rust anyway |
| Two-finger trackpad scroll and the mouse wheel | Zoom / pan, as in Preview | **Decided:** both pan; Ctrl or ⌘ + wheel and pinch zoom (§6.1, item 5) |
| macOS trash method | Ask Finder / `NSFileManager` | **Decided:** Finder, so Put Back works (§8.4) |
| AppImage and the installer budget | Exempt / drop the AppImage | **Decided:** keep it, exempt from the 15 MB budget (§8.1) |
