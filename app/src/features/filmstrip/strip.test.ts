import { describe, expect, it } from 'vitest';

import {
  cellLeft,
  centerScroll,
  contentWidth,
  OVERSCAN,
  visibleRange,
  wheelToHorizontal,
  type StripLayout,
} from './strip';

/** 56 px cells 4 px apart: one cell every 60 px, starting 8 px in. */
const layout: StripLayout = { width: 400, cell: 56, gap: 4, padding: 8 };

describe('contentWidth and cellLeft', () => {
  it('places cells one stride apart between the paddings', () => {
    expect(contentWidth(0, layout)).toBe(0);
    expect(contentWidth(1, layout)).toBe(72);
    expect(contentWidth(3, layout)).toBe(192);
    expect(contentWidth(10_000, layout)).toBe(600_012);
    expect(cellLeft(0, layout)).toBe(8);
    expect(cellLeft(2, layout)).toBe(128);
  });
});

describe('visibleRange', () => {
  it('includes cells that are only partly in view', () => {
    // Cell 6 spans 368–424 and is cut by the right edge at 400.
    expect(visibleRange(0, 10_000, layout, 0)).toEqual({ start: 0, end: 7 });
    // View 1000–1400: cell 16 ends at 1024, cell 23 starts at 1388.
    expect(visibleRange(1000, 10_000, layout, 0)).toEqual({ start: 16, end: 24 });
  });

  it('leaves out cells that only touch the edges of the view', () => {
    // Cell 0 ends exactly at 64; cell 7 starts exactly at 64 + 400 - 36 = 428.
    expect(visibleRange(64, 10_000, layout, 0).start).toBe(1);
    expect(visibleRange(28, 10_000, layout, 0).end).toBe(7);
  });

  it('adds the overscan on both sides, within the folder', () => {
    expect(visibleRange(0, 10_000, layout)).toEqual({ start: 0, end: 7 + OVERSCAN });
    expect(visibleRange(1000, 10_000, layout)).toEqual({
      start: 16 - OVERSCAN,
      end: 24 + OVERSCAN,
    });
    const max = contentWidth(10_000, layout) - layout.width;
    expect(visibleRange(max, 10_000, layout)).toEqual({ start: 9993 - OVERSCAN, end: 10_000 });
  });

  it('mounts a bounded number of cells anywhere in a folder of 10,000', () => {
    const max = contentWidth(10_000, layout) - layout.width;
    const limit = Math.ceil(layout.width / (layout.cell + layout.gap)) + 1 + 2 * OVERSCAN;
    for (let scrollLeft = 0; scrollLeft <= max; scrollLeft += 37) {
      const { start, end } = visibleRange(scrollLeft, 10_000, layout);
      expect(end - start).toBeGreaterThan(0);
      expect(end - start).toBeLessThanOrEqual(limit);
    }
  });

  it('stays inside the folder when scrolled past either end', () => {
    // A rubber-band overscroll at the start shows 350 px of cells: 0 to 5.
    expect(visibleRange(-50, 100, layout)).toEqual({ start: 0, end: 6 + OVERSCAN });
    expect(visibleRange(-50, 5, layout)).toEqual({ start: 0, end: 5 });
    expect(visibleRange(10_000, 10, layout)).toEqual({ start: 10, end: 10 });
  });

  it('mounts nothing for an empty folder or an unmeasured strip', () => {
    expect(visibleRange(0, 0, layout)).toEqual({ start: 0, end: 0 });
    expect(visibleRange(0, 100, { ...layout, width: 0 })).toEqual({ start: 0, end: 0 });
  });
});

describe('centerScroll', () => {
  it('centers a cell in the middle of the folder', () => {
    // Cell 5000 starts at 300,008; its center sits 200 px into the view.
    expect(centerScroll(5000, 10_000, layout)).toBe(300_008 + 28 - 200);
  });

  it('stops at the ends of the strip', () => {
    expect(centerScroll(0, 10_000, layout)).toBe(0);
    expect(centerScroll(2, 10_000, layout)).toBe(0);
    expect(centerScroll(9999, 10_000, layout)).toBe(600_012 - 400);
  });

  it('does not scroll a strip whose cells all fit', () => {
    expect(centerScroll(2, 3, layout)).toBe(0);
  });
});

describe('wheelToHorizontal', () => {
  it('turns a vertical wheel into horizontal pixels', () => {
    expect(wheelToHorizontal(0, 100, 0, layout)).toBe(100);
    expect(wheelToHorizontal(0, -3, 1, layout)).toBe(-180);
    expect(wheelToHorizontal(0, 1, 2, layout)).toBe(400);
  });

  it('leaves sideways scrolling to the browser', () => {
    expect(wheelToHorizontal(30, 10, 0, layout)).toBe(0);
    expect(wheelToHorizontal(0, 0, 0, layout)).toBe(0);
  });
});
