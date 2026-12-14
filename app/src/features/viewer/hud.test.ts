import { describe, expect, it } from 'vitest';

import { clampHudPlace, pointInRect, recenterOffset } from './hud';

describe('clampHudPlace', () => {
  const bar = { width: 280, height: 40 };
  const frame = { width: 800, height: 600 };

  it('keeps coordinates already inside the viewer frame', () => {
    expect(clampHudPlace({ x: 120, y: 80 }, bar, frame)).toEqual({ x: 120, y: 80 });
  });

  it('clamps past every edge back inside the frame', () => {
    expect(clampHudPlace({ x: -30, y: -12 }, bar, frame)).toEqual({ x: 0, y: 0 });
    expect(clampHudPlace({ x: 700, y: 590 }, bar, frame)).toEqual({ x: 520, y: 560 });
  });

  it('clamps to the origin when the bar is larger than the frame', () => {
    expect(clampHudPlace({ x: 50, y: 50 }, bar, { width: 200, height: 30 })).toEqual({ x: 0, y: 0 });
  });
});

describe('pointInRect', () => {
  const rect = { left: 100, top: 200, right: 300, bottom: 240 };

  it('checks inclusive membership', () => {
    expect(pointInRect(100, 200, rect)).toBe(true);
    expect(pointInRect(200, 220, rect)).toBe(true);
    expect(pointInRect(300, 240, rect)).toBe(true);
    expect(pointInRect(99, 220, rect)).toBe(false);
    expect(pointInRect(200, 241, rect)).toBe(false);
  });
});

describe('recenterOffset', () => {
  it('returns the straight-line delta from target center back to current center', () => {
    const before = { left: 60, top: 80, width: 280, height: 40 };
    const after = { left: 420, top: 640, width: 280, height: 40 };
    expect(recenterOffset(before, after)).toEqual({ x: -360, y: -560 });
  });
});
