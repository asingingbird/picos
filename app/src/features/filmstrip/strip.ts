/**
 * Geometry of the filmstrip: a row of square cells that scrolls
 * horizontally. Only the cells in view, plus a few on each side, are
 * mounted, so a folder of 10,000 images costs as much as one of 30.
 */

/** Sizes in CSS pixels, read from the element so they follow the UI scale. */
export interface StripLayout {
  /** Visible width of the scrolling area. */
  width: number;
  /** Side of a square cell. */
  cell: number;
  /** Space between neighboring cells. */
  gap: number;
  /** Space before the first cell, after the last, and above and below each. */
  padding: number;
}

/** Cells `start` up to, but not including, `end`. */
export interface CellRange {
  start: number;
  end: number;
}

/** Cells mounted beyond each edge of the view, so a short scroll shows no gap. */
export const OVERSCAN = 4;

/** `deltaMode` values of `WheelEvent`. */
const DOM_DELTA_LINE = 1;
const DOM_DELTA_PAGE = 2;

/** Total scrollable width of `count` cells. */
export function contentWidth(count: number, layout: StripLayout): number {
  if (count === 0) return 0;
  return 2 * layout.padding + count * layout.cell + (count - 1) * layout.gap;
}

/** Distance from the start of the strip to the left edge of cell `index`. */
export function cellLeft(index: number, layout: StripLayout): number {
  return layout.padding + index * (layout.cell + layout.gap);
}

/** The cells at least partly inside the view at `scrollLeft`, widened by `overscan` on each side. */
export function visibleRange(
  scrollLeft: number,
  count: number,
  layout: StripLayout,
  overscan = OVERSCAN,
): CellRange {
  if (count === 0 || layout.width <= 0) return { start: 0, end: 0 };
  const stride = layout.cell + layout.gap;
  // The first cell whose right edge is past the left edge of the view, and
  // the first whose left edge is at or past its right edge.
  const first = Math.floor((scrollLeft - layout.padding - layout.cell) / stride) + 1;
  const after = Math.ceil((scrollLeft + layout.width - layout.padding) / stride);
  const start = Math.min(count, Math.max(0, first - overscan));
  const end = Math.max(start, Math.min(count, after + overscan));
  return { start, end };
}

/** The scroll position that centers cell `index`, as far as the ends of the strip allow. */
export function centerScroll(index: number, count: number, layout: StripLayout): number {
  const max = Math.max(0, contentWidth(count, layout) - layout.width);
  const centered = cellLeft(index, layout) + layout.cell / 2 - layout.width / 2;
  return Math.min(max, Math.max(0, centered));
}

/**
 * Pixels to scroll sideways for a wheel turn that is mostly vertical, so a
 * mouse wheel moves the strip; 0 when the wheel already moves sideways
 * (a trackpad swipe), which the browser scrolls by itself.
 */
export function wheelToHorizontal(
  deltaX: number,
  deltaY: number,
  deltaMode: number,
  layout: StripLayout,
): number {
  if (Math.abs(deltaY) <= Math.abs(deltaX)) return 0;
  if (deltaMode === DOM_DELTA_LINE) return deltaY * (layout.cell + layout.gap);
  if (deltaMode === DOM_DELTA_PAGE) return deltaY * layout.width;
  return deltaY;
}
