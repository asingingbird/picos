/**
 * What the capture overlay selects (DESIGN.md §6.5), in pixels of the
 * monitor's frozen frame: a dragged region, the window under a click, or
 * the whole monitor.
 */
import type { CaptureWindow, Point, Rect } from '../../lib/ipc/api';

/** A drag shorter than this, in frame pixels, is a click. */
export const CLICK_SLOP = 4;

/** The frontmost window whose area holds `point`; `windows` come front to back. */
export function windowAt(windows: readonly CaptureWindow[], point: Point): CaptureWindow | null {
  return (
    windows.find(
      ({ x, y, width, height }) => point.x >= x && point.x < x + width && point.y >= y && point.y < y + height,
    ) ?? null
  );
}

/** The whole pixels a drag from `start` to `end` covers, inside a frame of `width` × `height`. */
export function region(start: Point, end: Point, width: number, height: number): Rect {
  const clamp = (value: number, limit: number) => Math.min(Math.max(value, 0), limit);
  const left = Math.floor(clamp(Math.min(start.x, end.x), width));
  const top = Math.floor(clamp(Math.min(start.y, end.y), height));
  const right = Math.ceil(clamp(Math.max(start.x, end.x), width));
  const bottom = Math.ceil(clamp(Math.max(start.y, end.y), height));
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/** Whether a drag from `start` to `end` is a click rather than a region. */
export function isClick(start: Point, end: Point): boolean {
  return Math.abs(end.x - start.x) < CLICK_SLOP && Math.abs(end.y - start.y) < CLICK_SLOP;
}
