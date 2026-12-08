/**
 * Geometry and steps of a pin window (DESIGN.md §6.5). Sizes and positions
 * are in physical (screen) pixels, as the window is moved and sized.
 */

/** A pin is never larger than this many screen pixels per image pixel. */
export const MAX_SCALE = 8;

/** Nor is its shorter side smaller than this, so it can still be grabbed. */
export const MIN_SIDE = 24;

/** Opacities the right-click menu offers; the scroll wheel steps between them by 10 %. */
export const OPACITIES = [1, 0.8, 0.6, 0.4, 0.2] as const;

const MIN_OPACITY = 0.2;

/** `scale` kept between the smallest pin that can be grabbed and `MAX_SCALE`. */
export function clampScale(scale: number, width: number, height: number): number {
  const smallest = MIN_SIDE / Math.max(1, Math.min(width, height));
  return Math.min(MAX_SCALE, Math.max(smallest, scale));
}

/** The scale one wheel event leads to: each 100 units of `deltaY` (a mouse notch) zoom by about 15 %. */
export function wheelScale(scale: number, deltaY: number): number {
  return scale * Math.pow(1.0015, -deltaY);
}

/** The opacity one wheel event leads to: 10 % a step, up for a scroll up. */
export function wheelOpacity(opacity: number, deltaY: number): number {
  if (deltaY === 0) return opacity;
  const next = opacity + (deltaY < 0 ? 0.1 : -0.1);
  return Math.round(Math.min(1, Math.max(MIN_OPACITY, next)) * 10) / 10;
}

export interface Point {
  x: number;
  y: number;
}

/**
 * Where the window goes when it is scaled from `from` to `to` around
 * `anchor` (a point inside it, from its top-left corner), so the image
 * point under `anchor` stays put on screen.
 */
export function anchoredPosition(position: Point, anchor: Point, from: number, to: number): Point {
  const ratio = to / from;
  return {
    x: Math.round(position.x + anchor.x - anchor.x * ratio),
    y: Math.round(position.y + anchor.y - anchor.y * ratio),
  };
}

/** The window's size at `scale`, in whole screen pixels. */
export function sizeAt(width: number, height: number, scale: number): { width: number; height: number } {
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}
