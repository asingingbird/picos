/**
 * Geometry of the crop tool (DESIGN.md §6.2). Rectangles are in pixels of
 * the image being cropped; straightening keeps the same proportions, so a
 * rectangle means the same part of the straightened image. Rust rounds the
 * result to whole pixels (`picos_core::edit::Area::crop`).
 */

import type { EditOp } from '../../lib/ipc/api';

export interface Size {
  width: number;
  height: number;
}

export interface Rect extends Size {
  x: number;
  y: number;
}

/** What a drag holds: the whole rectangle, an edge, or a corner. */
export type Handle = 'move' | 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';

export const HANDLES: readonly Exclude<Handle, 'move'>[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];

/** Largest straightening either way, in degrees (`picos_core::edit::MAX_STRAIGHTEN`). */
export const MAX_DEGREES = 45;

export type PresetId = 'free' | 'original' | 'square' | '16:9' | '4:3' | '3:2' | '5:4';

export const PRESETS: readonly PresetId[] = ['free', 'original', 'square', '16:9', '4:3', '3:2', '5:4'];

/**
 * The width and height a preset holds the crop to, in that order, or null
 * when it holds nothing. `portrait` stands the ratio up; a square has none.
 */
export function presetAspect(preset: PresetId, image: Size, portrait: boolean): [number, number] | null {
  let pair: [number, number];
  switch (preset) {
    case 'free':
      return null;
    case 'square':
      return [1, 1];
    case 'original':
      pair = image.width >= image.height ? [image.width, image.height] : [image.height, image.width];
      break;
    default: {
      const [width, height] = preset.split(':').map(Number);
      pair = [width!, height!];
    }
  }
  return portrait ? [pair[1], pair[0]] : pair;
}

/**
 * How much of an image straightening by `degrees` keeps: the scale of the
 * largest centered rectangle with its proportions inside the turned image.
 * The same formula as `straightened_size` in Rust.
 */
export function straightenScale(image: Size, degrees: number): number {
  const angle = (Math.abs(degrees) * Math.PI) / 180;
  const [sin, cos] = [Math.sin(angle), Math.cos(angle)];
  const { width: w, height: h } = image;
  return Math.min(w / (w * cos + h * sin), h / (w * sin + h * cos));
}

/** The whole pixels `straightened_size` in Rust keeps of `image` straightened by `tenths`. */
export function straightenedSize(image: Size, tenths: number): Size {
  const scale = straightenScale(image, tenths / 10);
  return {
    width: Math.max(1, Math.floor(image.width * scale)),
    height: Math.max(1, Math.floor(image.height * scale)),
  };
}

/** What the crop tool added last, which opening it again takes back to show (`trailingCropSteps`). */
export interface CropSteps {
  /** How many of the last operations are the crop tool's: none, a straightening or a crop, or both. */
  count: 0 | 1 | 2;
  tenths: number;
  crop: Extract<EditOp, { kind: 'crop' }> | null;
}

export const NO_CROP_STEPS: CropSteps = { count: 0, tenths: 0, crop: null };

/**
 * The crop tool's steps at the end of `ops`, so opening it again edits them
 * instead of straightening and cropping what they made (which would resample
 * the image twice).
 */
export function trailingCropSteps(ops: readonly EditOp[]): CropSteps {
  const last = ops.at(-1);
  const before = ops.at(-2);
  if (last?.kind === 'crop') {
    return before?.kind === 'straighten'
      ? { count: 2, tenths: before.tenths, crop: last }
      : { count: 1, tenths: 0, crop: last };
  }
  if (last?.kind === 'straighten') return { count: 1, tenths: last.tenths, crop: null };
  return NO_CROP_STEPS;
}

/** The largest rectangle of `aspect` (width ÷ height) inside `bounds`, centered. */
export function fitAspect(bounds: Size, aspect: number): Rect {
  const width = Math.min(bounds.width, bounds.height * aspect);
  const height = width / aspect;
  return { x: (bounds.width - width) / 2, y: (bounds.height - height) / 2, width, height };
}

const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high);

/**
 * `start` after dragging `handle` by `dx`, `dy`, kept inside `bounds` and at
 * least `min` on each side. With an `aspect` (width ÷ height), the corner or
 * edge opposite the handle stays put (an edge handle keeps the center of the
 * other axis), and the rectangle keeps its proportions.
 */
export function dragRect(
  start: Rect,
  handle: Handle,
  dx: number,
  dy: number,
  bounds: Size,
  aspect: number | null,
  min: number,
): Rect {
  if (handle === 'move') {
    return {
      ...start,
      x: clamp(start.x + dx, 0, bounds.width - start.width),
      y: clamp(start.y + dy, 0, bounds.height - start.height),
    };
  }
  const west = handle.includes('w');
  const east = handle.includes('e');
  const north = handle.includes('n');
  const south = handle.includes('s');
  const left = start.x;
  const top = start.y;
  const right = start.x + start.width;
  const bottom = start.y + start.height;

  if (aspect === null) {
    const x0 = west ? clamp(left + dx, 0, right - min) : left;
    const x1 = east ? clamp(right + dx, left + min, bounds.width) : right;
    const y0 = north ? clamp(top + dy, 0, bottom - min) : top;
    const y1 = south ? clamp(bottom + dy, top + min, bounds.height) : bottom;
    return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
  }

  const horizontal = west || east;
  const vertical = north || south;
  const centerX = start.x + start.width / 2;
  const centerY = start.y + start.height / 2;
  const dragged = {
    width: start.width + (east ? dx : -dx),
    height: start.height + (south ? dy : -dy),
  };
  // A corner follows whichever side the pointer pulls further.
  let width =
    horizontal && vertical
      ? Math.max(dragged.width, dragged.height * aspect)
      : horizontal
        ? dragged.width
        : dragged.height * aspect;
  const roomX = horizontal ? (east ? bounds.width - left : right) : 2 * Math.min(centerX, bounds.width - centerX);
  const roomY = vertical ? (south ? bounds.height - top : bottom) : 2 * Math.min(centerY, bounds.height - centerY);
  width = clamp(width, Math.max(min, min * aspect), Math.min(roomX, roomY * aspect));
  const height = width / aspect;
  return {
    x: horizontal ? (east ? left : right - width) : centerX - width / 2,
    y: vertical ? (south ? top : bottom - height) : centerY - height / 2,
    width,
    height,
  };
}
