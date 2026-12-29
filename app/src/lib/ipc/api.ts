/**
 * Typed wrappers for the Rust commands (app/src-tauri/src/commands.rs and
 * the modules it delegates to). Commands carry small JSON only; image bytes
 * use `./protocol.ts`.
 */
import { invoke, type Channel } from '@tauri-apps/api/core';

/** Camera RAW formats, which picos shows through the preview the camera embeds. */
export type RawFormat = 'dng' | 'cr2' | 'cr3' | 'nef' | 'arw' | 'orf' | 'rw2' | 'pef' | 'srw' | 'raf';

/** Video container formats played natively by the webview. */
export type VideoFormat = 'mp4' | 'mov' | 'webm';

export type ImageFormat =
  | 'jpeg'
  | 'png'
  | 'gif'
  | 'webp'
  | 'bmp'
  | 'ico'
  | 'tiff'
  | 'avif'
  | 'jxl'
  | 'heif'
  | RawFormat
  | VideoFormat;

/** Kind of motion video attached to a still photo (`picos_core::MotionKind`). */
export type MotionKind = 'livePhoto' | 'motionPhoto';

/** Container metadata for standalone video files (`picos_core::VideoInfo`). */
export interface VideoInfo {
  durationSecs: number;
  fps: number;
  frameCount: number;
  videoCodec?: string;
  audioCodec?: string;
  hasAudio: boolean;
  editable: boolean;
  keyframes: number[];
}

/** Lossless container-only edit plan for MP4/MOV (`picos_core::VideoEditPlan`). */
export interface VideoEditPlan {
  trimStartSecs?: number;
  trimEndSecs?: number;
  rotateQuarters: number;
  mirrorHorizontal: boolean;
  muteAudio: boolean;
}

/** Outcome of writing an edited video container (`picos_core::VideoEditResult`). */
export interface VideoEditResult {
  durationSecs: number;
  actualStartSecs: number;
  actualEndSecs: number;
  width: number;
  height: number;
  hasAudio: boolean;
}

export interface ImageInfo {
  format: ImageFormat;
  /** Displayed width in pixels, after EXIF orientation. */
  width: number;
  /** Displayed height in pixels, after EXIF orientation. */
  height: number;
  orientation: number;
  fileSize: number;
  /** A GIF or WebP with more than one frame; the webview plays the original. */
  animated: boolean;
  /** The file embeds an ICC profile for its RGB pixels; renditions keep it. */
  iccProfile: boolean;
  /** Apple Live Photo (companion `.mov`) or Android Motion Photo (embedded MP4). */
  motion?: MotionKind;
  /** Container metadata when `format` is a standalone video. */
  video?: VideoInfo;
}

export interface OpenedImage {
  id: number;
  path: string;
  name: string;
  info: ImageInfo;
  /**
   * The webview shows the original file as it should look; otherwise Rust
   * serves renditions and tiles (`ImageInfo::webview_native` in picos-core).
   */
  webviewNative: boolean;
}

export interface FolderEntry {
  path: string;
  name: string;
  /** Opaque ID of the entry's thumbnail for `thumbUrl`. */
  thumb: number;
  /** Whether this entry is a standalone video file. */
  video?: boolean;
}

export interface FolderListing {
  entries: FolderEntry[];
  index: number | null;
}

/** GPS position from EXIF, in decimal degrees (south and west are negative). */
export interface GpsPosition {
  latitude: number;
  longitude: number;
  /** Meters above sea level. */
  altitude?: number;
}

/** The EXIF fields the info panel shows; each is omitted when absent. */
export interface ExifSummary {
  make?: string;
  model?: string;
  lens?: string;
  /** `DateTimeOriginal` as `YYYY-MM-DDTHH:MM:SS`, plus `±HH:MM` when the file records its offset. */
  dateTaken?: string;
  /** Seconds, e.g. 0.004 for 1/250 s. */
  exposureTime?: number;
  fNumber?: number;
  iso?: number;
  /** Millimeters. */
  focalLength?: number;
  /** Millimeters, 35 mm equivalent. */
  focalLength35?: number;
  /** Exposure value steps, e.g. -0.7. */
  exposureBias?: number;
  flashFired?: boolean;
  software?: string;
  artist?: string;
  copyright?: string;
  gps?: GpsPosition;
}

export interface ImageMetadata {
  /** File modification time, milliseconds since the Unix epoch. */
  modifiedMs: number | null;
  /** Channels as stored: `gray`, `grayAlpha`, `rgb`, `rgba`, or `cmyk`. */
  colorType: 'gray' | 'grayAlpha' | 'rgb' | 'rgba' | 'cmyk';
  /** Bits per channel. */
  bitDepth: number;
  /** Description of the embedded ICC profile, e.g. `Display P3`. */
  colorProfile: string | null;
  /** Frames in an animated GIF or WebP; 1 for still images. */
  frames: number;
  exif: ExifSummary | null;
}

/** The interface language: `system` follows the system's preferred languages. */
export type Language = 'system' | 'en' | 'zh-CN';
export type Theme = 'system' | 'light' | 'dark';
export type Accent = 'blue' | 'purple' | 'pink' | 'red' | 'orange' | 'yellow' | 'green' | 'graphite';
/** Behind the image: `auto` follows the theme. */
export type CanvasColor = 'auto' | 'black' | 'dark' | 'light' | 'checkerboard';

/** Stored by Rust as JSON with a schema version (DESIGN.md §5.7). */
export interface Settings {
  language: Language;
  theme: Theme;
  accent: Accent;
  canvas: CanvasColor;
  /** Size of the chrome (not the image): 0.9 to 1.3 in steps of 0.1. */
  uiScale: number;
  /** Automatic update checks; null until the user has been asked. */
  updateChecks: boolean | null;
  /** Seconds each image stays on screen in a slideshow, 2 to 60. */
  slideshowSeconds: number;
  /** Whether the filmstrip is shown. */
  filmstrip: boolean;
  /** Whether the info panel is shown. */
  inspector: boolean;
  /** Shortcut overrides by action ID: one chord, or null for none (`lib/shortcuts.ts`). */
  shortcuts: Record<string, string | null>;
  /** The title bar's buttons by action ID on each side of the title, in order; null shows the default ones (`lib/title-bar.ts`). */
  titleBar: { leading: string[]; trailing: string[] } | null;
  /** Whether picos shows its icon in the menu bar, notification area, or tray while it runs (`tray.rs`). */
  trayIcon: boolean;
  /** Last folder used by an open dialog, remembered separately from saves. */
  lastOpenDir: string | null;
  /** Last folder used by a save dialog, remembered separately from opens. */
  lastSaveDir: string | null;
}

export interface RecentFile {
  path: string;
  name: string;
}

/** How a resize resamples (`picos_core::edit::Filter`). */
export type ResizeFilter = 'lanczos3' | 'catmullRom' | 'bilinear' | 'nearest';

/** A point in pixels of the image an annotation is drawn on (`picos_core::annotate::Point`). */
export interface Point {
  x: number;
  y: number;
}

/** A rectangle in pixels (`picos_core::annotate::Rect`). */
export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type RedactMode = 'solid' | 'pixelate' | 'blur';

/** One annotation (`picos_core::annotate::Shape`, DESIGN.md §6.4); colors are `#rrggbb`, widths pixels. */
export type Shape =
  | { kind: 'line' | 'arrow'; from: Point; to: Point; color: string; stroke: number }
  | { kind: 'rect' | 'ellipse'; rect: Rect; color: string; stroke: number; fill: boolean }
  | { kind: 'pen' | 'highlighter'; points: Point[]; color: string; stroke: number }
  | { kind: 'text'; at: Point; text: string; color: string; size: number; font?: string; italic?: boolean }
  | { kind: 'badge'; center: Point; number: number; color: string; radius: number }
  | { kind: 'redact'; rect: Rect; mode: RedactMode; cell: number }
  | { kind: 'magnifier'; source: Point; target: Point; radius: number; zoom: number; color: string; stroke: number };

/**
 * Light adjustments (`picos_core::adjust::Adjustments`, DESIGN.md §6.10): whole numbers, 0 changes
 * nothing. Exposure is in hundredths of a stop, −200 to 200; the others go from −100 to 100.
 */
export interface Adjustments {
  exposure: number;
  contrast: number;
  /** −100 leaves gray. */
  saturation: number;
  /** Positive is warmer (redder), negative cooler (bluer). */
  temperature: number;
  /** Positive is more magenta, negative greener. */
  tint: number;
}

export type WatermarkCorner = 'topLeft' | 'topRight' | 'bottomLeft' | 'bottomRight';

/**
 * A watermark (`picos_core::watermark::Watermark`, DESIGN.md §6.10): its size in thousandths of
 * the image's width (20 to 1,000), its opacity in percent (1 to 100). A margin and the spacing of
 * tiles are thousandths of the image's shorter side (0 to 200, 0 to 500); the angle of tiles is in
 * degrees counterclockwise, −45 to 45. A mark dragged on the image (`free`) is centered `x`
 * thousandths of the image's width from its left and `y` of its height from its top (0 to 1,000);
 * dragged tiles move `offsetX` thousandths of its width right and `offsetY` of its height down
 * from its center (−1,000 to 1,000).
 */
export interface Watermark {
  mark:
    | {
        kind: 'text';
        text: string;
        weight: 'regular' | 'bold';
        color: string;
        shadow: boolean;
        font?: string;
        italic?: boolean;
      }
    /** An image kept in memory by `watermarkImage`; `name` is its file's. */
    | { kind: 'image'; key: string; name: string };
  placement:
    | { kind: 'corner'; corner: WatermarkCorner; margin: number }
    | { kind: 'center' }
    | { kind: 'free'; x: number; y: number }
    | { kind: 'tiled'; angle: number; spacing: number; offsetX: number; offsetY: number };
  size: number;
  opacity: number;
}

/** An image read to use as a watermark: the key the operation names it by, and its file's name. */
export interface WatermarkImage {
  key: string;
  name: string;
}

/** Pre-rendered transparent PNG stamp of a watermark mark for smooth 60 fps dragging. */
export interface WatermarkStamp {
  dataUrl: string;
  inkWidth: number;
  inkHeight: number;
  padLeft: number;
  padTop: number;
  padRight: number;
  padBottom: number;
}

/** One editing step (`picos_core::edit::Op`), applied to what the steps before it produce. */
export type EditOp =
  /** Quarter turns clockwise, 1 to 3. */
  | { kind: 'rotate90'; turns: 1 | 2 | 3 }
  /** Mirrors left to right when `horizontal`, else top to bottom. */
  | { kind: 'flip'; horizontal: boolean }
  | { kind: 'crop'; x: number; y: number; width: number; height: number }
  /** Tenths of a degree clockwise, −450 to 450; keeps the largest part with the same proportions. */
  | { kind: 'straighten'; tenths: number }
  | { kind: 'resize'; width: number; height: number; filter: ResizeFilter }
  /** Shapes drawn over the image, and the SVG of all but the redactions and magnifier discs. */
  | { kind: 'annotate'; shapes: Shape[]; svg: string }
  /** Light and color; at least one setting is not 0. */
  | ({ kind: 'adjust' } & Adjustments)
  /** A line of text or an image drawn over the image. */
  | ({ kind: 'watermark' } & Watermark);

/** A rectangle as fractions of an image's width and height (`picos_core::edit::Area`). */
export interface Area {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** An image's edit document as the edit mode shows it (`edits.rs`). */
export interface EditState {
  /** The file itself while nothing is in effect, else an edited version with an ID of its own. */
  image: OpenedImage;
  /** The operations in effect, oldest first. */
  ops: EditOp[];
  canUndo: boolean;
  canRedo: boolean;
}

/** Formats picos writes (`picos_core::export::ExportFormat`); WebP is lossless. */
export type ExportFormat = 'jpeg' | 'png' | 'webp' | 'tiff';

export interface ExportOptions {
  format: ExportFormat;
  /** JPEG quality, 1 to 100. */
  quality: number;
  /** Carry EXIF and XMP over; the color profile always goes in. */
  keepMetadata: boolean;
}

/**
 * `denied`: picos may not read or write the file (read-only, or on Windows held open by another app).
 * `capture`: the OS gave no screen to capture (macOS without the Screen Recording permission).
 * `offline`: neither model mirror site could be reached, or for an update GitHub could not.
 * `damaged`: a download arrived with the wrong bytes (for an update: not matching its signature).
 * `diskFull`: no room for the download. `cancelled`: the user stopped it.
 * `ocr`: ONNX Runtime or an OCR model would not load or run. `upscale`: the same for an AI upscale model.
 * `update`: the release has no bundle for this system, or it would not install.
 * `noPreview`: a RAW file without a preview picos can show (picos does not decode sensor data).
 * `codecMissing`: an HEIC file this system has no decoder for; `hint` says what to install.
 */
export type CommandErrorKind =
  | 'unsupportedFormat'
  | 'io'
  | 'denied'
  | 'decode'
  | 'capture'
  | 'offline'
  | 'damaged'
  | 'diskFull'
  | 'cancelled'
  | 'ocr'
  | 'upscale'
  | 'noPreview'
  | 'codecMissing'
  | 'update'
  | 'internal';

const KINDS: ReadonlySet<string> = new Set<CommandErrorKind>([
  'unsupportedFormat',
  'io',
  'denied',
  'decode',
  'capture',
  'offline',
  'damaged',
  'diskFull',
  'cancelled',
  'ocr',
  'upscale',
  'noPreview',
  'codecMissing',
  'update',
]);

/**
 * What the user can install so that the system decodes an HEIC file: on Windows Microsoft's
 * HEIF Image or HEVC Video Extensions, on Linux libheif or its HEVC decoder.
 */
export type CodecHint = 'heifImageExtensions' | 'hevcVideoExtensions' | 'libheif' | 'libheifHevc' | 'noDecoder';

const HINTS: ReadonlySet<string> = new Set<CodecHint>([
  'heifImageExtensions',
  'hevcVideoExtensions',
  'libheif',
  'libheifHevc',
  'noDecoder',
]);

export interface CommandError {
  kind: CommandErrorKind;
  message: string;
  /** With `codecMissing` only. */
  hint?: CodecHint;
}

export function errorKind(error: unknown): CommandErrorKind {
  if (typeof error === 'object' && error !== null && 'kind' in error) {
    const kind = (error as CommandError).kind;
    if (KINDS.has(kind)) return kind;
  }
  return 'internal';
}

/** What a `codecMissing` error says to install; `noDecoder` when it names nothing picos knows. */
export function codecHint(error: unknown): CodecHint {
  if (typeof error === 'object' && error !== null && 'hint' in error) {
    const hint = (error as CommandError).hint;
    if (hint !== undefined && HINTS.has(hint)) return hint;
  }
  return 'noDecoder';
}

/** Event from `open.rs`: an open request is waiting for `takePendingOpen`. */
export const OPEN_REQUESTED = 'open-requested';

/** Event from `menu.rs` (macOS): the menu bar's About item was chosen. */
export const ABOUT_REQUESTED = 'about-requested';

/**
 * Event from `motion.rs` (macOS) to every window, with whether the user now
 * asks for reduced motion.
 */
export const REDUCE_MOTION_CHANGED = 'reduce-motion-changed';

/** A file-type filter for native Open and Save dialogs (`grants.rs`). */
export interface DialogFilter {
  name: string;
  extensions: readonly string[];
}

export const api = {
  openImage: (path: string) => invoke<OpenedImage>('open_image', { path }),
  listFolder: (path: string) => invoke<FolderListing>('list_folder', { path }),
  supportedExtensions: () => invoke<string[]>('supported_extensions'),
  /** The file picos was asked to open from outside, if one is waiting. */
  takePendingOpen: () => invoke<string | null>('take_pending_open'),
  /** `path` itself, or the first image of a folder; null when it has none. */
  resolveOpen: (path: string) => invoke<string | null>('resolve_open', { path }),
  /** Lets Rust drop the decoded image behind an image's tiles. */
  releaseTiles: (id: number) => invoke<void>('release_tiles', { id }),
  imageMetadata: (id: number) => invoke<ImageMetadata>('image_metadata', { id }),
  getSettings: () => invoke<Settings>('get_settings'),
  /** Replaces the stored settings; Rust clamps out-of-range values. */
  setSettings: (settings: Settings) => invoke<void>('set_settings', { settings }),
  /** Recently opened files that still exist, newest first. */
  recentFiles: () => invoke<RecentFile[]>('recent_files'),
  addRecent: (path: string) => invoke<void>('add_recent', { path }),
  clearRecent: () => invoke<void>('clear_recent'),
  /** Puts the decoded image on the clipboard; Rust reads the file itself. */
  copyImage: (id: number) => invoke<void>('copy_image', { id }),
  /** Puts a captured PNG video frame on the clipboard via raw binary IPC. */
  copyVideoFrame: (bytes: Uint8Array) => invoke<void>('copy_video_frame', bytes),
  copyPath: (id: number) => invoke<void>('copy_path', { id }),
  revealInFolder: (id: number) => invoke<void>('reveal_in_folder', { id }),
  /** Moves the file to the OS trash (Recycle Bin on Windows). */
  moveToTrash: (id: number) => invoke<void>('move_to_trash', { id }),
  /** Native Open File dialog; Rust grants read access (and parent folder listing) for the picked file(s). */
  dialogOpenFiles: (options: {
    multiple?: boolean;
    defaultPath?: string;
    filters?: readonly DialogFilter[];
    title?: string;
  }) =>
    invoke<string[]>('dialog_open_files', {
      multiple: options.multiple ?? false,
      defaultPath: options.defaultPath ?? null,
      filters: options.filters ?? [],
      title: options.title ?? null,
    }),
  /** Native macOS Photos picker sheet; returns staged file paths in selection order. */
  dialogOpenPhotos: () => invoke<string[]>('dialog_open_photos'),
  /** Native Open Folder dialog; Rust grants read (and optional write) access for the picked folder. */
  dialogOpenFolder: (options: { defaultPath?: string; title?: string; forWrite?: boolean } = {}) =>
    invoke<string | null>('dialog_open_folder', {
      defaultPath: options.defaultPath ?? null,
      title: options.title ?? null,
      forWrite: options.forWrite ?? false,
    }),
  /** Native Save File dialog; Rust grants a single-use write authorization for the picked path. */
  dialogSaveFile: (options: {
    defaultPath?: string;
    filters?: readonly DialogFilter[];
    title?: string;
  }) =>
    invoke<string | null>('dialog_save_file', {
      defaultPath: options.defaultPath ?? null,
      filters: options.filters ?? [],
      title: options.title ?? null,
    }),
  /** The edit document of the file behind `id` (the file's ID or an edited version's). */
  editState: (id: number) => invoke<EditState>('edit_state', { id }),
  /** Adds `op` after the operations in effect, dropping undone ones. */
  editPush: (id: number, op: EditOp) => invoke<EditState>('edit_push', { id, op }),
  /**
   * What `op` would do to the image `id`, shown on a copy fitted inside `maxSide` × `maxSide`
   * device pixels (DESIGN.md §6.10): an image of its own for `picos://`. Send one at a time.
   */
  editPreview: (id: number, op: EditOp, maxSide: number) =>
    invoke<OpenedImage>('edit_preview', { id, op, maxSide }),
  /**
   * Reads the image at `path` once to use as a watermark and keeps it in memory, so the preview
   * and the export draw the same pixels whatever happens to the file.
   */
  watermarkImage: (path: string) => invoke<WatermarkImage>('watermark_image', { path }),
  /**
   * Where `watermark` draws its mark on a `width` × `height` image, as fractions of it, as Rust
   * lays out its text; null when tiled.
   */
  watermarkArea: (watermark: Watermark, width: number, height: number) =>
    invoke<Area | null>('watermark_area', { watermark, width, height }),
  /** Pre-renders just the watermark mark into a compact transparent PNG for smooth 60 fps dragging. */
  watermarkStamp: (watermark: Watermark, width: number, height: number) =>
    invoke<WatermarkStamp>('watermark_stamp', { watermark, width, height }),
  /** Lists Inter plus readable installed system font families. */
  listFonts: () => invoke<string[]>('list_fonts'),
  /**
   * The crop tool's result: straightens by `tenths`, then keeps `area` of the straightened
   * image, held to `aspect` (width, height) when one is chosen. Steps that change nothing are left out.
   */
  editCrop: (id: number, tenths: number, area: Area, aspect: readonly [number, number] | null) =>
    invoke<EditState>('edit_crop', { id, tenths, area, aspect }),
  editUndo: (id: number) => invoke<EditState>('edit_undo', { id }),
  editRedo: (id: number) => invoke<EditState>('edit_redo', { id }),
  /** Drops every operation. */
  editRevert: (id: number) => invoke<EditState>('edit_revert', { id }),
  /** Writes the image `id` (a file or an edited version) to `path`, replacing what is there. */
  exportImage: (id: number, path: string, options: ExportOptions) =>
    invoke<void>('export_image', { id, path, options }),
  /** Writes the edited version `id` over its file, in the file's format; `unsupportedFormat` when picos does not write it. */
  saveImage: (id: number) => invoke<void>('save_image', { id }),
  /** Streams a Live Photo or Motion Photo's video clip to `path`. */
  exportMotionVideo: (id: number, path: string) => invoke<void>('export_motion_video', { id, path }),
  /** Applies lossless container edits to video `id` and writes a copy to `path`. */
  exportVideo: (id: number, path: string, plan: VideoEditPlan) =>
    invoke<VideoEditResult>('export_video', { id, path, plan }),
  /** Applies lossless container edits to video `id` and replaces the original file. */
  saveVideo: (id: number, plan: VideoEditPlan) =>
    invoke<VideoEditResult>('save_video', { id, plan }),
  /** Writes a captured PNG or JPEG video frame to `path` via raw binary IPC. */
  saveVideoFrame: (path: string, bytes: Uint8Array) =>
    invoke<void>('save_video_frame', bytes, {
      headers: { 'x-picos-path': encodeURIComponent(path) },
    }),
  /**
   * Captures every monitor, picos included, and covers each with an overlay window (DESIGN.md §6.5), to save a
   * screenshot, scan for codes, or pick a color.
   */
  startCapture: (purpose: CapturePurpose) => invoke<void>('start_capture', { purpose }),
  /** What the transparent overlay window calling it covers: monitor pixel size and windows. */
  captureOverlay: () => invoke<CaptureOverlay>('capture_overlay'),
  /** Samples a live 15×15 sRGB pixel patch around `(x, y)` for Pick Color's loupe (`capture::capture_loupe`). */
  captureLoupe: (x: number, y: number) => invoke<CaptureLoupePatch>('capture_loupe', { x, y }),
  /** Shows the transparent overlay window calling it. */
  showOverlay: () => invoke<void>('show_overlay'),
  /** Ends the capture with `selection` of the calling overlay's frame; `CAPTURE_SAVED`, `CAPTURE_SCANNED`, or `CAPTURE_PICKED` follows. */
  finishCapture: (selection: Rect) => invoke<void>('finish_capture', { selection }),
  /** Ends the capture without a screenshot. */
  cancelCapture: () => invoke<void>('cancel_capture'),
  /** Shows the tray icon with a menu of `labels`, or removes it for null (`tray.rs`). */
  setTray: (labels: TrayLabels | null) => invoke<void>('set_tray', { labels }),
  /** The color of pixel `x`, `y` of the image `id` as it shows, in sRGB as the viewer shows it (DESIGN.md §6.10); null outside it. */
  colorSample: (id: number, x: number, y: number) => invoke<PickedColor | null>('color_sample', { id, x, y }),
  /** The image `id` as it shows reduced to `count` colors (5 to 12) by median cut, most-covering first; fewer when it has fewer. */
  colorPalette: (id: number, count: number) => invoke<PaletteSwatch[]>('color_palette', { id, count }),
  /** Writes `colors` side by side as a PNG strip to `path`, 120 pixels each. */
  colorExportStrip: (colors: [number, number, number][], path: string) =>
    invoke<void>('color_export_strip', { colors, path }),
  /** Where each image goes and the size of the whole, from the sizes alone (DESIGN.md §6.7). */
  stitchPlan: (paths: string[], options: StitchOptions) => invoke<StitchPlan>('stitch_plan', { paths, options }),
  /** Joins the images at `paths` and writes the result to `path`. */
  stitchExport: (paths: string[], options: StitchOptions, path: string, format: ExportOptions) =>
    invoke<void>('stitch_export', { paths, options, path, format }),
  /** Each image's page, from the files' headers alone (DESIGN.md §6.10). */
  pdfPlan: (paths: string[], options: PdfOptions) => invoke<PdfPage[]>('pdf_plan', { paths, options }),
  /** Makes a PDF of the images at `paths`, one per page, and writes it to `path`. */
  pdfExport: (paths: string[], options: PdfOptions, path: string) =>
    invoke<void>('pdf_export', { paths, options, path }),
  /** Shows the PDF made last in the file manager. */
  pdfReveal: () => invoke<void>('pdf_reveal'),
  /** Each file's result name and size, from the headers alone (DESIGN.md §6.10); `folder` null puts them in `picos-batch` beside the files. */
  batchPlan: (paths: string[], options: BatchOptions, folder: string | null) =>
    invoke<BatchPlan>('batch_plan', { paths, options, folder }),
  /** Runs the batch `batchPlan` gives for the same arguments, or with `dryRun` checks it without writing. */
  batchRun: (
    paths: string[],
    options: BatchOptions,
    folder: string | null,
    conflict: BatchConflict,
    dryRun: boolean,
    onProgress: Channel<BatchEvent>,
  ) => invoke<BatchSummary>('batch_run', { paths, options, folder, conflict, dryRun, onProgress }),
  /** Stops the running batch before it writes another file. */
  batchCancel: () => invoke<void>('batch_cancel'),
  /** Shows the last run's results in the file manager. */
  batchReveal: () => invoke<void>('batch_reveal'),
  /** What the file behind image `id` holds besides its pixels (DESIGN.md §6.10). */
  scrubReport: (id: number) => invoke<ScrubReport>('scrub_report', { id }),
  /** Writes the file behind image `id` without its metadata to `path`; `unsupportedFormat` for formats picos cannot rewrite. */
  scrubCopy: (id: number, path: string, options: ScrubOptions) => invoke<void>('scrub_copy', { id, path, options }),
  /** Replaces the file behind image `id` with itself without its metadata. */
  scrubOriginal: (id: number, options: ScrubOptions) => invoke<void>('scrub_original', { id, options }),
  /** Every code in the image `id` as it shows (DESIGN.md §6.6). */
  qrScan: (id: number) => invoke<QrFound[]>('qr_scan', { id }),
  /** Every code in the image on the clipboard; none when it holds no image. */
  qrScanClipboard: () => invoke<QrFound[]>('qr_scan_clipboard'),
  qrPreview: (content: QrContent, options: QrOptions, logo: QrLogo | null) =>
    invoke<QrPreview>('qr_preview', { content, options, logo }),
  /** Writes the code to `path`: SVG for a `.svg` path, PNG otherwise. */
  qrExport: (content: QrContent, options: QrOptions, logo: QrLogo | null, path: string) =>
    invoke<void>('qr_export', { content, options, logo, path }),
  copyText: (text: string) => invoke<void>('copy_text', { text }),
  /** Opens an `http` or `https` address in the browser; anything else is refused. */
  openScannedUrl: (url: string) => invoke<void>('open_scanned_url', { url }),
  /**
   * Has the screen reader say `text`. On Linux this is an AT-SPI announcement, since WebKitGTK reports no change
   * to a live region; elsewhere it does nothing, and the page's live regions speak.
   */
  announce: (text: string) => invoke<void>('announce', { text }),
  /** Pins the image `id` as shown above every other window (DESIGN.md §6.5). */
  pinImage: (id: number) => invoke<void>('pin_image', { id }),
  /** What the pin window calling it shows. */
  pinInfo: () => invoke<PinInfo>('pin_info'),
  /** Shows the pin window calling it, once its image is on screen. */
  showPin: () => invoke<void>('show_pin'),
  /** Lets clicks through the calling pin window, or stops; `PINS_CHANGED` follows. */
  setPinClickThrough: (on: boolean) => invoke<void>('set_pin_click_through', { on }),
  /** Makes every pin take clicks again; each gets `PIN_RELEASED`. */
  releasePins: () => invoke<void>('release_pins'),
  closePins: () => invoke<void>('close_pins'),
  pinsState: () => invoke<PinsState>('pins_state'),
  /** What is on disk of everything OCR needs (DESIGN.md §6.8). */
  ocrStatus: () => invoke<OcrStatus>('ocr_status'),
  /** Downloads what OCR needs from the model mirror, resuming a download left before. */
  ocrDownload: (onProgress: Channel<DownloadProgress>) => invoke<void>('ocr_download', { onProgress }),
  /** Stops the download; it fails with `cancelled` and resumes next time. */
  ocrCancelDownload: () => invoke<void>('ocr_cancel_download'),
  /** The text in the image `id` as it shows (DESIGN.md §6.9); a newer call cancels this one. */
  ocrRecognize: (id: number) => invoke<OcrDocument>('ocr_recognize', { id }),
  ocrCancel: () => invoke<void>('ocr_cancel'),
  /** Deletes what OCR downloaded. */
  ocrDelete: () => invoke<void>('ocr_delete'),
  /** What is on disk of each AI upscale model and ONNX Runtime (DESIGN.md §6.8). */
  upscaleStatus: () => invoke<UpscaleModelStatus[]>('upscale_status'),
  /** Downloads `model` and ONNX Runtime from the model mirror, resuming a download left before. */
  upscaleDownload: (model: UpscaleModel, onProgress: Channel<DownloadProgress>) =>
    invoke<void>('upscale_download', { model, onProgress }),
  /** Stops the download; it fails with `cancelled` and resumes next time. */
  upscaleCancelDownload: () => invoke<void>('upscale_cancel_download'),
  /** Deletes `model`, and ONNX Runtime once nothing else uses it. */
  upscaleDelete: (model: UpscaleModel) => invoke<void>('upscale_delete', { model }),
  /**
   * Upscales the image `id` as it shows by `scale` with `model` and writes it to `path` as PNG;
   * `onProgress` hears the tiles done. A newer call or `upscaleCancel` stops it with `cancelled`, writing nothing.
   */
  upscaleRun: (id: number, model: UpscaleModel, scale: UpscaleScale, path: string, onProgress: Channel<UpscaleProgress>) =>
    invoke<void>('upscale_run', { id, model, scale, path, onProgress }),
  upscaleCancel: () => invoke<void>('upscale_cancel'),
  /** The newest release if it is newer than this picos (DESIGN.md §10.4); null when it is not. */
  updateCheck: () => invoke<AvailableUpdate | null>('update_check'),
  /**
   * Downloads the newest release, checks its signature, and installs it. On Windows the installer
   * takes over and picos exits; elsewhere picos restarts, so this never resolves when it succeeds.
   */
  updateInstall: (onProgress: Channel<DownloadProgress>) => invoke<void>('update_install', { onProgress }),
  /** Stops the download; it fails with `cancelled`. Once the install starts it cannot be stopped. */
  updateCancel: () => invoke<void>('update_cancel'),
};

/** `ai::OcrStatus`: bytes on disk of everything OCR needs. */
export interface OcrStatus {
  installed: boolean;
  bytes: number;
  total: number;
}

/** How far a download is in bytes: a model's over every file, bytes already on disk counting as done; an update's. */
export interface DownloadProgress {
  done: number;
  /** 0 while an update's size is unknown. */
  total: number;
  /** True once an update download finished and the non-cancellable install phase began. */
  installing?: boolean;
}

/** `update::Available`: a release newer than this picos. */
export interface AvailableUpdate {
  /** Without the tag's `v`, e.g. `0.2.0`. */
  version: string;
  /** Whether picos can install it: only a copy installed from a release bundle can. */
  installable: boolean;
}

/** `picos_ai::upscale::UpscaleModel`: `realesr-general-x4v3` and `RealESRGAN_x4plus`. */
export type UpscaleModel = 'fast' | 'quality';

/** `picos_ai::upscale::Scale`: how much AI upscale enlarges; 8× is the 2× result enlarged 4× again. */
export type UpscaleScale = 2 | 4 | 8;

/** `upscale::UpscaleModelStatus`. */
export interface UpscaleModelStatus {
  model: UpscaleModel;
  /** The model and ONNX Runtime are downloaded and verified. */
  installed: boolean;
  /** The model's own size in bytes. */
  size: number;
  /** Bytes a download still fetches, ONNX Runtime included when it is missing. */
  remaining: number;
}

/** `picos_ai::upscale::Progress`: tiles done of all. */
export interface UpscaleProgress {
  done: number;
  total: number;
}

/** What OCR read (`picos_ai::ocr::OcrDocument`), in pixels of the image as it shows. */
export interface OcrDocument {
  width: number;
  height: number;
  /** In reading order. */
  lines: OcrLine[];
  /** In reading order; each lists its lines' indices, in reading order. */
  blocks: OcrBlock[];
}

export interface OcrLine {
  text: string;
  /** 0 to 1. */
  confidence: number;
  /** Clockwise from the top left as the line reads: `[x, y]` each. */
  corners: [[number, number], [number, number], [number, number], [number, number]];
  /** Degrees clockwise that turn the line upright. */
  angle: number;
}

export interface OcrBlock {
  lines: number[];
}

/** What a code holds (`picos_core::qr::Content`). */
export type QrContent =
  | { kind: 'text'; text: string }
  | { kind: 'url'; url: string }
  | { kind: 'wifi'; ssid: string; password: string; security: 'open' | 'wep' | 'wpa'; hidden: boolean }
  | {
      kind: 'vcard';
      name: string;
      phone: string | null;
      email: string | null;
      organization: string | null;
      url: string | null;
    }
  | { kind: 'email'; address: string; subject: string | null; body: string | null }
  | { kind: 'phone'; number: string };

/** A code found in an image (`picos_core::qr::Found`); corners clockwise from the top left, in image pixels. */
export interface QrFound {
  text: string;
  content: QrContent;
  /** The barcode format, as rxing names it (`qrcode`, `datamatrix`, …). */
  format: string;
  corners: Point[];
}

/** `picos_core::qr::EncodeOptions`. */
export interface QrOptions {
  ecc: 'L' | 'M' | 'Q' | 'H';
  /** `#rrggbb`. */
  dark: string;
  /** `#rrggbb`, or `transparent`. */
  light: string;
  /** Modules of margin, 0 to 16. */
  quietZone: number;
  /** Pixels per module, 1 to 64. */
  module: number;
}

/** The open image as a logo, covering `area` (a share, up to 0.2) of the code. */
export interface QrLogo {
  image: number;
  area: number;
}

export interface QrPreview {
  svg: string;
  width: number;
  modules: number;
  logoArea: number | null;
  /** The logo covers enough that some readers may fail. */
  warn: boolean;
}

/** How stitched images are laid out (`picos_core::stitch::Layout`). */
export type StitchLayout = { kind: 'horizontal' } | { kind: 'vertical' } | { kind: 'grid'; columns: number };

export type StitchAlign = 'start' | 'center' | 'end';

/** `picos_core::stitch::StitchOptions`. */
export interface StitchOptions {
  layout: StitchLayout;
  /** Pixels between images, and around them. */
  spacing: number;
  padding: number;
  /** `#rrggbb`, or `transparent`. */
  background: string;
  align: StitchAlign;
  /** Scale every image to the smallest height (horizontal) or width (vertical, grid). */
  match: boolean;
  filter: ResizeFilter;
}

export interface StitchPlacement {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface StitchPlan {
  width: number;
  height: number;
  placements: StitchPlacement[];
}

/** `picos_core::pdf::PageSize`: paper, or `image` for the image's own size. */
export type PdfPageSize = 'a4' | 'letter' | 'legal' | 'a3' | 'a5' | 'image';

export type PdfOrientation = 'portrait' | 'landscape' | 'auto';

export type PdfMargin = 'none' | 'small' | 'medium' | 'large';

/** `picos_core::pdf::PdfOptions`. */
export interface PdfOptions {
  pageSize: PdfPageSize;
  orientation: PdfOrientation;
  margin: PdfMargin;
}

/** One page (`picos_core::pdf::Page`), in points from its top left corner. */
export interface PdfPage {
  width: number;
  height: number;
  margin: number;
  image: { x: number; y: number; width: number; height: number };
}

/** How batch results are resized (`picos_core::batch::Resize`). */
export type BatchResize =
  | { kind: 'none' }
  | { kind: 'longEdge'; pixels: number }
  | { kind: 'percent'; percent: number }
  | { kind: 'fit'; width: number; height: number };

/** `picos_core::batch::BatchOptions`. */
export interface BatchOptions {
  /** null keeps each file's format (PNG for formats picos does not write). */
  format: ExportFormat | null;
  /** JPEG quality, 1 to 100. */
  quality: number;
  keepMetadata: boolean;
  resize: BatchResize;
  dontEnlarge: boolean;
  /** `{name}`, `{ext}`, `{n}`, `{n:3}`, `{date}`, `{width}`, `{height}`; `{{` and `}}` for braces. */
  pattern: string;
  /** The first value of `{n}`. */
  start: number;
}

/** Why the options name or size nothing (`picos_core::batch::PlanError`). */
export type BatchPlanError =
  | { kind: 'emptyPattern' | 'unclosed' | 'strayBrace' | 'badSize' }
  | { kind: 'unknownToken' | 'badPadding'; token: string }
  | { kind: 'refusedCharacter'; character: string };

/** Why one result cannot be written as planned (`picos_core::batch::Issue`). */
export type BatchIssue =
  | { kind: 'unreadable'; message: string }
  | { kind: 'refusedCharacter'; character: string }
  | { kind: 'emptyName' | 'reservedName' | 'tooLong' | 'duplicate' | 'replacesSource' | 'tooLarge' };

/** One file of a batch and its result (`picos_core::batch::PlanItem`). */
export interface BatchItem {
  source: string;
  /** 0 when the header could not be read. */
  sourceWidth: number;
  sourceHeight: number;
  /** The result's file name with its extension; null when the source could not be read. */
  name: string | null;
  width: number;
  height: number;
  format: ExportFormat | null;
  /** A file of that name is in the folder: Run asks before replacing it. */
  exists: boolean;
  /** The result keeps the first frame only. */
  animated: boolean;
  issue: BatchIssue | null;
}

export interface BatchPlan {
  /** Where results go; null without files. */
  folder: string | null;
  error: BatchPlanError | null;
  items: BatchItem[];
}

/** What a run does with a name already in the folder. */
export type BatchConflict = 'skip' | 'replace' | 'keepBoth';

/** Why one file failed; `message` is the error in English. */
export interface BatchFailure {
  kind: 'unsupportedFormat' | 'decode' | 'denied' | 'diskFull' | 'io' | 'plan' | 'other';
  message: string;
}

export type BatchOutcome =
  | { kind: 'done'; path: string; replaced: boolean }
  | { kind: 'checked'; path: string; exists: boolean }
  | { kind: 'skipped'; path: string }
  | { kind: 'failed'; reason: BatchFailure }
  | { kind: 'cancelled' };

export type BatchEvent =
  | { kind: 'started'; index: number }
  | { kind: 'finished'; index: number; outcome: BatchOutcome };

export interface BatchSummary {
  folder: string | null;
  /** Each file's outcome in order; null for files a cancel left unstarted. */
  outcomes: (BatchOutcome | null)[];
  cancelled: boolean;
}

/** What a copy without metadata keeps (`picos_core::scrub::ScrubOptions`). */
export interface ScrubOptions {
  keepColorProfile: boolean;
  /** Only the EXIF orientation, when it turns or mirrors the image. */
  keepOrientation: boolean;
}

/** A JPEG comment or a PNG text chunk. */
export interface ScrubComment {
  /** The PNG keyword, such as `Description`; null for a JPEG comment. */
  keyword: string | null;
  /** At most 200 characters; null when empty or compressed. */
  text: string | null;
}

/** What a file holds besides its pixels (`picos_core::scrub::ScrubReport`). */
export interface ScrubReport {
  /** Whether picos can remove metadata from this format (JPEG, PNG, WebP); the rest is empty otherwise. */
  supported: boolean;
  /** EXIF data, unless it holds only the orientation `orientation` reports; its fields may all be absent. */
  exif: ExifSummary | null;
  xmp: boolean;
  iptc: boolean;
  comments: ScrubComment[];
  /** Further images or other data after the image. */
  trailer: boolean;
  /** Other blocks picos does not name. */
  other: number;
  colorProfile: { description: string | null } | null;
  /** The EXIF orientation, 2 to 8, when it turns or mirrors the image. */
  orientation: number | null;
}

/** A window on a captured monitor, in pixels of its frame (`capture.rs`). */
export interface CaptureWindow {
  title: string;
  app: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** What one transparent capture overlay covers: its monitor's pixel size and windows, front to back. */
export interface CaptureOverlay {
  width: number;
  height: number;
  windows: CaptureWindow[];
  purpose: CapturePurpose;
}

/** Live 15×15 sRGB pixel patch around the pointer for Pick Color's loupe (`capture::LoupePatch`). */
export interface CaptureLoupePatch {
  size: number;
  pixels: number[];
  hex: string;
}

/** What a capture is for: a screenshot (window, area, or fullscreen), a screen QR scan, or a color pick (`capture::Purpose`). */
export type CapturePurpose = 'screenshotWindow' | 'screenshotArea' | 'screenshotFullscreen' | 'scanQr' | 'pickColor';

/** Event from `capture.rs`, with the saved screenshot's path. */
export const CAPTURE_SAVED = 'capture-saved';

/** Event from `capture.rs`, with the codes a screen-area scan found (`QrFound[]`). */
export const CAPTURE_SCANNED = 'capture-scanned';

/** Event from `capture.rs`, with the color of the screen pixel picked (`PickedColor`). */
export const CAPTURE_PICKED = 'capture-picked';

/** The tray menu's labels, in the language picos shows (`tray::Labels`). */
export interface TrayLabels {
  screenshot: string;
  screenshotWindow: string;
  screenshotArea: string;
  screenshotFullscreen: string;
  scanQr: string;
  scanQrImage: string;
  scanQrScreen: string;
  scanQrClipboard: string;
  hasImage: boolean;
  pickScreenColor: string;
  show: string;
  open: string;
  settings: string;
  quit: string;
}

/** Event from `tray.rs`, with the action ID of what was chosen in the tray menu for the main window to run. */
export const TRAY_ACTION = 'tray-action';

/** Event from `capture.rs`, with why a capture the system-wide shortcut or the tray asked for failed (`CommandError`). */
export const CAPTURE_FAILED = 'capture-failed';

/**
 * Event from `hotkey.rs`: the system-wide screenshot shortcut was pressed while the main window had the keyboard,
 * which the OS gave to the shortcut instead of the page.
 */

/** A picked color (`color::PickedColor`) in the forms the color card copies. */
export interface PickedColor {
  /** 8-bit sRGB with straight alpha. */
  rgba: [number, number, number, number];
  /** `#RRGGBB`, or `#RRGGBBAA` when not opaque. */
  hex: string;
  /** `rgb(r, g, b)`, or `rgba(r, g, b, a)`. */
  rgb: string;
  /** `hsl(h, s%, l%)`, or `hsla(h, s%, l%, a)`. */
  hsl: string;
}

/** One color of a palette (`color::PaletteSwatch`). */
export interface PaletteSwatch {
  rgb: [number, number, number];
  /** `#RRGGBB`. */
  hex: string;
  /** The share of the image's pixels it stands for, 0 to 1, fully transparent ones left out. */
  share: number;
}

/** What a pin window shows (`pin.rs`). */
export interface PinInfo {
  /** The image's registry ID. */
  image: number;
  /** Its size as shown, in its pixels. */
  width: number;
  height: number;
  /** Screen pixels per image pixel the window opened at. */
  scale: number;
}

/** The open pins (`pin.rs`). */
export interface PinsState {
  count: number;
  clickThrough: number;
}

/** Event from `pin.rs` to the main window, with a `PinsState`. */
export const PINS_CHANGED = 'pins-changed';

/** Event from `pin.rs` to a pin whose clicks no longer go through. */
export const PIN_RELEASED = 'pin-released';
