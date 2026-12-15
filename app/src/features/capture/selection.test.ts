import { describe, expect, it } from 'vitest';

import { CLICK_SLOP, isClick, region, windowAt } from './selection';

describe('capture selection helpers', () => {
  const windows = [
    { title: 'Front', app: 'Editor', x: 100, y: 100, width: 200, height: 150 },
    { title: 'Back', app: 'Browser', x: 50, y: 50, width: 400, height: 300 },
  ];

  it('returns the frontmost window covering a point using half-open bounds', () => {
    expect(windowAt(windows, { x: 150, y: 150 })?.title).toBe('Front');
    expect(windowAt(windows, { x: 100, y: 100 })?.title).toBe('Front');
    // Right/bottom edge of Front belongs to Back behind it.
    expect(windowAt(windows, { x: 300, y: 150 })?.title).toBe('Back');
    expect(windowAt(windows, { x: 150, y: 250 })?.title).toBe('Back');
    expect(windowAt(windows, { x: 10, y: 10 })).toBeNull();
  });

  it('normalizes drag direction, rounds outward to whole pixels, and clamps to frame bounds', () => {
    expect(region({ x: 80.2, y: 60.8 }, { x: 20.7, y: 10.1 }, 100, 100)).toEqual({
      x: 20,
      y: 10,
      width: 61,
      height: 51,
    });
    expect(region({ x: -50, y: -20 }, { x: 250, y: 180 }, 100, 80)).toEqual({
      x: 0,
      y: 0,
      width: 100,
      height: 80,
    });
  });

  it('distinguishes clicks from drags using CLICK_SLOP', () => {
    expect(isClick({ x: 10, y: 10 }, { x: 10 + CLICK_SLOP - 1, y: 10 })).toBe(true);
    expect(isClick({ x: 10, y: 10 }, { x: 10 + CLICK_SLOP, y: 10 })).toBe(false);
    expect(isClick({ x: 10, y: 10 }, { x: 10, y: 10 - CLICK_SLOP })).toBe(false);
  });
});
