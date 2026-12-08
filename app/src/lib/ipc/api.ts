/**
 * Typed wrappers for the Rust commands (app/src-tauri/src/commands.rs and
 * the modules it delegates to). Commands carry small JSON only; image bytes
 * use `./protocol.ts`.
 */
import { invoke } from '@tauri-apps/api/core';

export type ImageFormat = 'jpeg' | 'png' | 'gif' | 'webp' | 'bmp' | 'ico' | 'tiff' | 'avif';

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

export type Theme = 'system' | 'light' | 'dark';
export type Accent = 'blue' | 'purple' | 'pink' | 'red' | 'orange' | 'yellow' | 'green' | 'graphite';
/** Behind the image: `auto` follows the theme. */
export type CanvasColor = 'auto' | 'black' | 'dark' | 'light' | 'checkerboard';

/** Stored by Rust as JSON with a schema version (DESIGN.md §5.7). */
export interface Settings {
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
}

export interface RecentFile {
  path: string;
  name: string;
}

export type CommandErrorKind = 'unsupportedFormat' | 'io' | 'decode' | 'internal';

export interface CommandError {
  kind: CommandErrorKind;
  message: string;
}

export function errorKind(error: unknown): CommandErrorKind {
  if (typeof error === 'object' && error !== null && 'kind' in error) {
    const kind = (error as CommandError).kind;
    if (kind === 'unsupportedFormat' || kind === 'io' || kind === 'decode') return kind;
  }
  return 'internal';
}

/** Event from `open.rs`: an open request is waiting for `takePendingOpen`. */
export const OPEN_REQUESTED = 'open-requested';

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
  copyPath: (id: number) => invoke<void>('copy_path', { id }),
  revealInFolder: (id: number) => invoke<void>('reveal_in_folder', { id }),
  /** Moves the file to the OS trash (Recycle Bin on Windows). */
  moveToTrash: (id: number) => invoke<void>('move_to_trash', { id }),
};
