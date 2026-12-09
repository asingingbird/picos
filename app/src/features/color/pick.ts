/**
 * The eyedropper's geometry (DESIGN.md §6.10, "Eyedropper and palette"):
 * which image pixel is under the pointer through the viewer's zoom, pan,
 * turn, and flip; where the arrow keys move the pick point; where the loupe
 * goes and how it places the pixels it magnifies; and which full-resolution
 * tiles it draws. Pure functions, so the geometry is unit-tested.
 */
import type { Point } from '../../lib/ipc/api';
import { invert, transformPoint, type Matrix } from '../viewer/orientation';
import { TILE_SIZE, type Tile } from '../viewer/tiles';
import type { Size, View } from '../viewer/zoom';

/** Image pixels the loupe shows across: odd, so one is in the middle. */
export const LOUPE_PIXELS = 15;

/** CSS pixels each image pixel takes in the loupe. */
export const LOUPE_CELL = 8;

/** The loupe's diameter in CSS pixels. */
export const LOUPE_SIZE = LOUPE_PIXELS * LOUPE_CELL;

/** Space between the pick point and the loupe, so the pointer never covers it. */
export const LOUPE_GAP = 20;

/** A press that moves less than this, in CSS pixels, before it is released is a click. */
export const CLICK_SLOP = 4;

/** One picture in the loupe, placed in source pixels: a tile, or a whole image. */
export interface LoupeLayer {
  key: string;
  url: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The image point under `screen` (canvas CSS pixels), in fractional image pixels. */
export function toImage(screen: Point, view: View, matrix: Matrix): Point {
  const oriented = { x: (screen.x - view.x) / view.scale, y: (screen.y - view.y) / view.scale };
  return transformPoint(invert(matrix), oriented);
}

/** The middle of image pixel `pixel` on screen, in canvas CSS pixels. */
export function toScreen(pixel: Point, view: View, matrix: Matrix): Point {
  const oriented = transformPoint(matrix, { x: pixel.x + 0.5, y: pixel.y + 0.5 });
  return { x: view.x + oriented.x * view.scale, y: view.y + oriented.y * view.scale };
}

/** Whether `pixel` is one of the image's. */
export function inside(pixel: Point, image: Size): boolean {
  return pixel.x >= 0 && pixel.y >= 0 && pixel.x < image.width && pixel.y < image.height;
}

/** The image pixel under `screen`, or null off the image. */
export function pixelAt(screen: Point, view: View, matrix: Matrix, image: Size): Point | null {
  const point = toImage(screen, view, matrix);
  const pixel = { x: Math.floor(point.x), y: Math.floor(point.y) };
  return inside(pixel, image) ? pixel : null;
}

/** Where picking starts without a pointer: the pixel at the canvas's center, else the image's. */
export function startPixel(viewport: Size, view: View, matrix: Matrix, image: Size): Point {
  const center = { x: viewport.width / 2, y: viewport.height / 2 };
  return (
    pixelAt(center, view, matrix, image) ?? {
      x: Math.floor(image.width / 2),
      y: Math.floor(image.height / 2),
    }
  );
}

/**
 * The pixel of a monitor's frozen frame under `client`, a point in the
 * overlay's CSS pixels, kept inside the frame: `scale` is frame pixels per
 * CSS pixel (the frame's width over the overlay's), so on a HiDPI monitor
 * each physical pixel can be picked.
 */
export function framePixel(client: Point, scale: number, frame: Size): Point {
  const clamp = (value: number, last: number) => Math.min(Math.max(Math.floor(value), 0), last);
  return { x: clamp(client.x * scale, frame.width - 1), y: clamp(client.y * scale, frame.height - 1) };
}

/** The direction each arrow key moves the pick point on screen. */
const ARROWS: Readonly<Record<string, Point>> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
};

/**
 * The pixel `distance` image pixels from `pixel` the way the arrow `key`
 * points on screen, so a turned or flipped view moves it as it looks; kept
 * inside the image. Null for any other key.
 */
export function stepPixel(pixel: Point, key: string, distance: number, matrix: Matrix, image: Size): Point | null {
  const step = ARROWS[key];
  if (!step) return null;
  // Only the turn and flip of the way back: a step has no position.
  const back = invert(matrix);
  const dx = Math.round(back.a * step.x + back.c * step.y);
  const dy = Math.round(back.b * step.x + back.d * step.y);
  const clamp = (value: number, last: number) => Math.min(Math.max(value, 0), last);
  return {
    x: clamp(pixel.x + dx * distance, image.width - 1),
    y: clamp(pixel.y + dy * distance, image.height - 1),
  };
}

/**
 * The loupe's top-left corner for a pick point at `at`, inside `area`
 * (both in CSS pixels): above and to the right of the point, or across it
 * where that side would leave the area.
 */
export function loupePlace(at: Point, area: Size, size = LOUPE_SIZE): Point {
  let x = at.x + LOUPE_GAP;
  if (x + size > area.width) x = at.x - LOUPE_GAP - size;
  let y = at.y - LOUPE_GAP - size;
  if (y < 0) y = at.y + LOUPE_GAP;
  const clamp = (value: number, room: number) => Math.min(Math.max(value, 0), Math.max(0, room));
  return { x: clamp(x, area.width - size), y: clamp(y, area.height - size) };
}

/**
 * The CSS transform that draws source pixels in the loupe: `pixel`'s middle
 * at the loupe's center, each pixel `LOUPE_CELL` wide, turned and flipped
 * by `matrix` as the view is. Layers inside are placed in source pixels.
 */
export function loupeTransform(pixel: Point, matrix: Matrix): string {
  const middle = transformPoint(matrix, { x: pixel.x + 0.5, y: pixel.y + 0.5 });
  const x = LOUPE_SIZE / 2 - middle.x * LOUPE_CELL;
  const y = LOUPE_SIZE / 2 - middle.y * LOUPE_CELL;
  const { a, b, c, d, e, f } = matrix;
  return `translate(${x}px, ${y}px) scale(${LOUPE_CELL}) matrix(${a}, ${b}, ${c}, ${d}, ${e}, ${f})`;
}

/**
 * The full-resolution tiles (level 0) holding the pixels the loupe shows
 * around `pixel`: one, or up to four where it nears a tile's edge.
 */
export function loupeTiles(pixel: Point, image: Size): Tile[] {
  const reach = (LOUPE_PIXELS - 1) / 2;
  const column = (x: number) => Math.floor(Math.min(Math.max(x, 0), image.width - 1) / TILE_SIZE);
  const row = (y: number) => Math.floor(Math.min(Math.max(y, 0), image.height - 1) / TILE_SIZE);
  const tiles: Tile[] = [];
  for (let y = row(pixel.y - reach); y <= row(pixel.y + reach); y++) {
    for (let x = column(pixel.x - reach); x <= column(pixel.x + reach); x++) {
      tiles.push({
        key: `0/${x}/${y}`,
        level: 0,
        x,
        y,
        left: x * TILE_SIZE,
        top: y * TILE_SIZE,
        width: Math.min(TILE_SIZE, image.width - x * TILE_SIZE),
        height: Math.min(TILE_SIZE, image.height - y * TILE_SIZE),
      });
    }
  }
  return tiles;
}
