/**
 * Which full-resolution tiles to draw over the display rendition when the
 * viewer is zoomed past it (app/src-tauri/src/protocol.rs, `tile` route).
 * Pure functions, so the geometry can be tested without a webview.
 */
import type { Size, View } from './zoom';

/** Side of a tile in pixels of its level (`picos_core::tiles::TILE_SIZE`). */
export const TILE_SIZE = 512;

/** Deepest level Rust serves (`picos_core::tiles::MAX_LEVEL`). */
export const MAX_LEVEL = 16;

/** One tile, placed in image pixels of the full-resolution image. */
export interface Tile {
  key: string;
  level: number;
  x: number;
  y: number;
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * The most halved level that still has at least one pixel per device pixel
 * at `zoom` (device pixels per image pixel).
 */
export function tileLevel(zoom: number): number {
  if (zoom >= 1) return 0;
  return Math.min(MAX_LEVEL, Math.floor(Math.log2(1 / zoom)));
}

/**
 * The tiles of `level` that cover the visible part of the image, plus
 * `margin` tiles around it so panning rarely uncovers a gap.
 */
export function visibleTiles(
  image: Size,
  view: View,
  viewport: Size,
  level: number,
  margin = 1,
): Tile[] {
  const left = Math.max(0, -view.x / view.scale);
  const right = Math.min(image.width, (viewport.width - view.x) / view.scale);
  const top = Math.max(0, -view.y / view.scale);
  const bottom = Math.min(image.height, (viewport.height - view.y) / view.scale);
  if (right <= left || bottom <= top) return [];

  const span = TILE_SIZE * 2 ** level;
  const lastColumn = Math.ceil(image.width / span) - 1;
  const lastRow = Math.ceil(image.height / span) - 1;
  const firstX = Math.max(0, Math.floor(left / span) - margin);
  const lastX = Math.min(lastColumn, Math.ceil(right / span) - 1 + margin);
  const firstY = Math.max(0, Math.floor(top / span) - margin);
  const lastY = Math.min(lastRow, Math.ceil(bottom / span) - 1 + margin);

  const tiles: Tile[] = [];
  for (let y = firstY; y <= lastY; y++) {
    for (let x = firstX; x <= lastX; x++) {
      tiles.push({
        key: `${level}/${x}/${y}`,
        level,
        x,
        y,
        left: x * span,
        top: y * span,
        width: Math.min(span, image.width - x * span),
        height: Math.min(span, image.height - y * span),
      });
    }
  }
  return tiles;
}
