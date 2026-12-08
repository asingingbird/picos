/**
 * Sizes for the resize tool (DESIGN.md §6.3): exact pixels, a percentage,
 * or a long edge, all checked against the limits Rust enforces
 * (`picos_core::edit::MAX_SIDE` and `MAX_PIXELS`).
 */
import type { Size } from './crop';

export const MAX_SIDE = 65_535;
export const MAX_PIXELS = 2 ** 28;

export type ResizeMode = 'pixels' | 'percent' | 'longEdge';

export const RESIZE_MODES: readonly ResizeMode[] = ['pixels', 'percent', 'longEdge'];

export interface ResizeInput {
  width: number;
  height: number;
  percent: number;
  longEdge: number;
}

/** `source` scaled by `scale`, each side rounded and at least 1. */
export function scaledSize(source: Size, scale: number): Size {
  return {
    width: Math.max(1, Math.round(source.width * scale)),
    height: Math.max(1, Math.round(source.height * scale)),
  };
}

/** The other side for `side` pixels on one side, keeping `source`'s proportions. */
export function matchingSide(source: Size, side: number, given: 'width' | 'height'): number {
  const ratio = given === 'width' ? source.height / source.width : source.width / source.height;
  return Math.max(1, Math.round(side * ratio));
}

/** The size `input` asks for in `mode`, or null when it is not a size Rust accepts. */
export function resizeTarget(source: Size, mode: ResizeMode, input: ResizeInput): Size | null {
  let size: Size;
  switch (mode) {
    case 'pixels':
      size = { width: input.width, height: input.height };
      break;
    case 'percent':
      if (!(input.percent > 0)) return null;
      size = scaledSize(source, input.percent / 100);
      break;
    case 'longEdge':
      if (!(input.longEdge >= 1)) return null;
      size = scaledSize(source, input.longEdge / Math.max(source.width, source.height));
      break;
  }
  const side = (length: number) => Number.isInteger(length) && length >= 1 && length <= MAX_SIDE;
  return side(size.width) && side(size.height) && size.width * size.height <= MAX_PIXELS ? size : null;
}
