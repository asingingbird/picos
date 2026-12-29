/**
 * URLs for the `picos://` image protocol (app/src-tauri/src/protocol.rs).
 * Every image byte the UI shows is loaded through these URLs.
 */
import { convertFileSrc } from '@tauri-apps/api/core';

/** Forces a rendition encoding; used by the P0 measurements. */
export type Encoding = 'jpeg' | 'png' | 'raw';

/** `picos://localhost/` on macOS and Linux, `http://picos.localhost/` on Windows. */
const base = convertFileSrc('', 'picos');

/** Largest display rendition side the protocol accepts. */
const MAX_SIDE = 16_384;

/** Rendition sizes are rounded up to this step so small resizes reuse the cache. */
const SIZE_STEP = 256;

/** Rounds a device-pixel size up to the shared rendition step. */
export function renditionSide(devicePixels: number): number {
  const stepped = Math.ceil(Math.max(1, devicePixels) / SIZE_STEP) * SIZE_STEP;
  return Math.min(MAX_SIDE, stepped);
}

/** The image fitted inside `maxWidth` × `maxHeight` device pixels. */
export function displayUrl(
  id: number,
  maxWidth: number,
  maxHeight: number,
  encoding?: Encoding,
): string {
  const w = renditionSide(maxWidth);
  const h = renditionSide(maxHeight);
  return `${base}img/${id}/display?w=${w}&h=${h}${encoding ? `&enc=${encoding}` : ''}`;
}

/** The image at full resolution; used by the measurement mode. */
export function fullUrl(id: number, encoding?: Encoding): string {
  return `${base}img/${id}/full${encoding ? `?enc=${encoding}` : ''}`;
}

/** The paired Live Photo `.mov` or embedded Motion Photo MP4 stream (supports HTTP Range). */
export function motionUrl(id: number): string {
  return `${base}img/${id}/motion`;
}

/** A standalone video stream (MP4, MOV, or WebM) supporting HTTP Range requests. */
export function videoUrl(id: number): string {
  return `${base}img/${id}/video`;
}

/** Column `x`, row `y` of `level`, where level 0 is full resolution and each level halves it. */
export function tileUrl(id: number, level: number, x: number, y: number, encoding?: Encoding): string {
  return `${base}img/${id}/tile?l=${level}&x=${x}&y=${y}${encoding ? `&enc=${encoding}` : ''}`;
}

/** Longest side of a thumbnail in pixels; Rust serves this one size. */
export const THUMB_SIDE = 256;

/** The thumbnail of a folder entry (`FolderEntry.thumb`), from the disk cache. */
export function thumbUrl(thumb: number): string {
  return `${base}thumb/${thumb}`;
}

/** Loads and decodes `url` off the main thread; resolves once it can paint. */
export async function decodeImage(url: string): Promise<HTMLImageElement> {
  const image = new Image();
  image.src = url;
  await image.decode();
  return image;
}
