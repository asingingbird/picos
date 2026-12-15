/**
 * Rotating and flipping the view. Only the view changes, never the file;
 * every image opens upright (as its EXIF orientation says, which Rust has
 * already applied). Pure functions, so the geometry is unit-tested.
 *
 * An orientation is a number of clockwise quarter turns followed, when
 * `mirrored`, by a horizontal flip of the turned image. That pair covers all
 * eight orientations, so a vertical flip is a mirror plus a half turn.
 */
import type { Point, Size, View } from './zoom';

export interface Orientation {
  /** Clockwise quarter turns, 0 to 3. */
  turns: number;
  /** Flipped left to right after turning. */
  mirrored: boolean;
}

export const UPRIGHT: Orientation = { turns: 0, mirrored: false };

/** The CSS `matrix(a, b, c, d, e, f)`: x' = a·x + c·y + e, y' = b·x + d·y + f. */
export interface Matrix {
  a: number;
  b: number;
  c: number;
  d: number;
  e: number;
  f: number;
}

function quarter(turns: number): number {
  return ((turns % 4) + 4) % 4;
}

/** Turns the view a quarter clockwise (`direction` 1) or counterclockwise (-1). */
export function rotate(orientation: Orientation, direction: 1 | -1): Orientation {
  // Turning a mirrored image clockwise turns the unmirrored one counterclockwise.
  const turns = orientation.turns + (orientation.mirrored ? -direction : direction);
  return { turns: quarter(turns), mirrored: orientation.mirrored };
}

export function flipHorizontal(orientation: Orientation): Orientation {
  return { turns: orientation.turns, mirrored: !orientation.mirrored };
}

export function flipVertical(orientation: Orientation): Orientation {
  return { turns: quarter(orientation.turns + 2), mirrored: !orientation.mirrored };
}

export function isUpright(orientation: Orientation): boolean {
  return orientation.turns === 0 && !orientation.mirrored;
}

/** The size the image takes on screen: width and height swap on a quarter turn. */
export function orientedSize(image: Size, orientation: Orientation): Size {
  return orientation.turns % 2 === 1 ? { width: image.height, height: image.width } : image;
}

/**
 * Maps image pixels onto the oriented image, whose top-left corner is the
 * origin, so it can follow the view's translate and scale in one transform.
 */
export function orientationMatrix(orientation: Orientation, image: Size): Matrix {
  const { width: w, height: h } = image;
  let matrix: Matrix;
  switch (quarter(orientation.turns)) {
    case 1:
      matrix = { a: 0, b: 1, c: -1, d: 0, e: h, f: 0 };
      break;
    case 2:
      matrix = { a: -1, b: 0, c: 0, d: -1, e: w, f: h };
      break;
    case 3:
      matrix = { a: 0, b: -1, c: 1, d: 0, e: 0, f: w };
      break;
    default:
      matrix = { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 };
  }
  if (!orientation.mirrored) return matrix;
  const shown = orientedSize(image, orientation);
  return { ...matrix, a: -matrix.a, c: -matrix.c, e: shown.width - matrix.e };
}

export function transformPoint(matrix: Matrix, point: Point): Point {
  return {
    x: matrix.a * point.x + matrix.c * point.y + matrix.e,
    y: matrix.b * point.x + matrix.d * point.y + matrix.f,
  };
}

export function invert(matrix: Matrix): Matrix {
  const { a, b, c, d, e, f } = matrix;
  const det = a * d - b * c;
  return {
    a: d / det,
    b: -b / det,
    c: -c / det,
    d: a / det,
    e: (c * f - d * e) / det,
    f: (b * e - a * f) / det,
  };
}

export function cssMatrix(matrix: Matrix): string {
  const { a, b, c, d, e, f } = matrix;
  return `matrix(${a}, ${b}, ${c}, ${d}, ${e}, ${f})`;
}

/** An axis-aligned rectangle. */
export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** The image pixels under `rect` of the oriented image. */
export function toImageRect(rect: Rect, orientation: Orientation, image: Size): Rect {
  const back = invert(orientationMatrix(orientation, image));
  const a = transformPoint(back, { x: rect.left, y: rect.top });
  const b = transformPoint(back, { x: rect.right, y: rect.bottom });
  return {
    left: Math.min(a.x, b.x),
    top: Math.min(a.y, b.y),
    right: Math.max(a.x, b.x),
    bottom: Math.max(a.y, b.y),
  };
}

/**
 * The view after the orientation changes from `from` to `to`: same scale,
 * with the image point that was under `anchor` (the viewport center) still
 * under it.
 */
export function reorientView(
  view: View,
  from: Orientation,
  to: Orientation,
  image: Size,
  anchor: Point,
): View {
  if (view.scale <= 0 || !Number.isFinite(view.scale)) return view;
  const under = { x: (anchor.x - view.x) / view.scale, y: (anchor.y - view.y) / view.scale };
  const pixel = transformPoint(invert(orientationMatrix(from, image)), under);
  const moved = transformPoint(orientationMatrix(to, image), pixel);
  return { scale: view.scale, x: anchor.x - moved.x * view.scale, y: anchor.y - moved.y * view.scale };
}
