import { describe, expect, it } from 'vitest';

import {
  MAX_ZOOM,
  clampView,
  fitScale,
  fitView,
  stepScale,
  zoomAround,
  zoomPercent,
} from './zoom';

const viewport = { width: 1000, height: 800 };

describe('fitScale', () => {
  it('shrinks large images to fit the tighter axis', () => {
    expect(fitScale({ width: 6000, height: 4000 }, viewport, 1)).toBeCloseTo(1000 / 6000);
    expect(fitScale({ width: 4000, height: 6000 }, viewport, 1)).toBeCloseTo(800 / 6000);
  });

  it('never enlarges small images past one image pixel per device pixel', () => {
    expect(zoomPercent(fitScale({ width: 200, height: 100 }, viewport, 1), 1)).toBe(100);
    expect(zoomPercent(fitScale({ width: 200, height: 100 }, viewport, 2), 2)).toBe(100);
  });
});

describe('zoomAround', () => {
  it('keeps the image point under the cursor fixed', () => {
    const view = fitView({ width: 6000, height: 4000 }, viewport, 1);
    const cursor = { x: 730, y: 210 };
    const imagePoint = { x: (cursor.x - view.x) / view.scale, y: (cursor.y - view.y) / view.scale };

    const zoomed = zoomAround(view, 1, cursor);
    expect(zoomed.x + imagePoint.x * zoomed.scale).toBeCloseTo(cursor.x);
    expect(zoomed.y + imagePoint.y * zoomed.scale).toBeCloseTo(cursor.y);
  });
});

describe('clampView', () => {
  const image = { width: 6000, height: 4000 };

  it('centers an axis that is smaller than the viewport', () => {
    const clamped = clampView({ scale: 0.1, x: -500, y: 9999 }, image, viewport);
    expect(clamped.x).toBeCloseTo((1000 - 600) / 2);
    expect(clamped.y).toBeCloseTo((800 - 400) / 2);
  });

  it('stops a larger image from leaving a gap at either edge', () => {
    expect(clampView({ scale: 1, x: 50, y: 30 }, image, viewport)).toEqual({ scale: 1, x: 0, y: 0 });
    expect(clampView({ scale: 1, x: -9000, y: -9000 }, image, viewport)).toEqual({
      scale: 1,
      x: 1000 - 6000,
      y: 800 - 4000,
    });
  });
});

describe('stepScale', () => {
  it('moves to the neighboring zoom step in device pixels', () => {
    expect(stepScale(1, 1, 1)).toBe(1.5);
    expect(stepScale(1, -1, 1)).toBe(0.75);
    expect(stepScale(0.4, 1, 1)).toBe(0.5);
    // On a 2× display, 100 % is a CSS scale of 0.5.
    expect(stepScale(0.5, 1, 2)).toBe(0.75);
  });

  it('stops at the ends of the range', () => {
    expect(stepScale(MAX_ZOOM, 1, 1)).toBe(MAX_ZOOM);
  });
});
