import { describe, expect, it } from 'vitest';

import { anchoredPosition, clampScale, MAX_SCALE, MIN_SIDE, sizeAt, wheelOpacity, wheelScale } from './pin';

describe('anchoredPosition', () => {
  it('keeps the point under the pointer in place', () => {
    const position = { x: 100, y: 200 };
    const anchor = { x: 40, y: 10 };
    const next = anchoredPosition(position, anchor, 1, 2);
    // The pointer's screen point: before, position + anchor; after, next + anchor × 2.
    expect(next.x + anchor.x * 2).toBe(position.x + anchor.x);
    expect(next.y + anchor.y * 2).toBe(position.y + anchor.y);
  });

  it('does not move the window when the anchor is its corner', () => {
    expect(anchoredPosition({ x: 5, y: 7 }, { x: 0, y: 0 }, 1, 3)).toEqual({ x: 5, y: 7 });
  });
});

describe('clampScale', () => {
  it('keeps the shorter side large enough to grab', () => {
    const scale = clampScale(0.001, 1000, 400);
    expect(Math.min(...Object.values(sizeAt(1000, 400, scale)))).toBe(MIN_SIDE);
  });

  it('stops at the largest zoom', () => {
    expect(clampScale(100, 10, 10)).toBe(MAX_SCALE);
  });
});

describe('wheel steps', () => {
  it('zooms in for a scroll up and out for a scroll down, symmetrically', () => {
    expect(wheelScale(1, -100)).toBeGreaterThan(1);
    expect(wheelScale(wheelScale(1, -100), 100)).toBeCloseTo(1);
  });

  it('fades in 10 % steps, never below 20 % or above 100 %', () => {
    expect(wheelOpacity(1, 100)).toBe(0.9);
    expect(wheelOpacity(0.2, 100)).toBe(0.2);
    expect(wheelOpacity(1, -100)).toBe(1);
    expect(wheelOpacity(0.7, 0)).toBe(0.7);
  });
});
