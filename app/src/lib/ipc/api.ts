/**
 * Typed wrappers for the Rust commands (app/src-tauri/src/commands.rs).
 * Commands carry small JSON only; image bytes use `./protocol.ts`.
 */
import { invoke } from '@tauri-apps/api/core';

export type ImageFormat = 'jpeg' | 'png' | 'gif' | 'webp' | 'bmp' | 'ico' | 'tiff';

export interface ImageInfo {
  format: ImageFormat;
  /** Displayed width in pixels, after EXIF orientation. */
  width: number;
  /** Displayed height in pixels, after EXIF orientation. */
  height: number;
  orientation: number;
  fileSize: number;
}

export interface OpenedImage {
  id: number;
  path: string;
  name: string;
  info: ImageInfo;
  webviewNative: boolean;
}

export interface FolderEntry {
  path: string;
  name: string;
}

export interface FolderListing {
  entries: FolderEntry[];
  index: number | null;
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
};
