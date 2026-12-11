import { describe, expect, it } from 'vitest';

import {
  MAX_ZOOM,
  anchorAt,
  carryView,
  clampView,
  fillScale,
  fitScale,
  fitView,
  modeView,
  stepScale,
  wheelAction,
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

describe('anchorAt', () => {
  it('moves the image point under one finger midpoint to the next', () => {
    const view = { scale: 0.5, x: -100, y: -50 };
    const from = { x: 400, y: 300 };
    const to = { x: 460, y: 280 };
    const imagePoint = { x: (from.x - view.x) / view.scale, y: (from.y - view.y) / view.scale };

    const pinched = anchorAt(view, 1.25, from, to);
    expect(pinched.scale).toBe(1.25);
    expect(pinched.x + imagePoint.x * pinched.scale).toBeCloseTo(to.x);
    expect(pinched.y + imagePoint.y * pinched.scale).toBeCloseTo(to.y);
  });
});

describe('fill', () => {
  it('covers the viewport and centers the cropped side', () => {
    const filled = modeView('fill', { width: 6000, height: 4000 }, viewport, 1);
    // 800 / 4000 beats 1000 / 6000, so the height fills and the width overflows.
    expect(filled.scale).toBeCloseTo(0.2);
    expect(filled.x).toBeCloseTo((1000 - 1200) / 2);
    expect(filled.y).toBeCloseTo(0);
  });

  it('enlarges a small image, unlike fit, but not past the maximum zoom', () => {
    expect(fillScale({ width: 200, height: 100 }, viewport, 1)).toBeCloseTo(8);
    expect(modeView('fit', { width: 200, height: 100 }, viewport, 1).scale).toBe(1);
    expect(fillScale({ width: 1, height: 1 }, viewport, 2)).toBe(MAX_ZOOM / 2);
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

describe('carryView', () => {
  it('keeps a zoomed view on screen across a screen-sized copy of the image and back', () => {
    // 6000 × 4000 fitted inside 2560 × 2560 rounds to 2560 × 1707.
    const view = { scale: 0.5, x: -1200, y: -700 };
    const copy = carryView(view, { width: 6000, height: 4000 }, { width: 2560, height: 1707 })!;
    expect(copy.scale * 2560).toBeCloseTo(0.5 * 6000);
    expect(copy).toMatchObject({ x: -1200, y: -700 });
    expect(carryView(copy, { width: 2560, height: 1707 }, { width: 6000, height: 4000 })!.scale).toBeCloseTo(0.5);
  });

  it('leaves an image of other proportions to fit', () => {
    const other = carryView({ scale: 0.5, x: 0, y: 0 }, { width: 6000, height: 4000 }, { width: 2560, height: 1600 });
    expect(other).toBeNull();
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

describe('wheelAction', () => {
  const wheel = (deltaY: number, rest: Partial<WheelEvent> = {}) => ({
    deltaX: 0,
    deltaY,
    deltaMode: 0,
    ctrlKey: false,
    metaKey: false,
    ...rest,
  });

  const panOf = (action: ReturnType<typeof wheelAction>) => ('pan' in action ? action.pan : null);
  const zoomOf = (action: ReturnType<typeof wheelAction>) => ('zoom' in action ? action.zoom : NaN);

  it('pans like a scrolled page, mouse wheel and two-finger scroll alike', () => {
    expect(panOf(wheelAction(wheel(100), 800))?.y).toBe(-100);
    expect(panOf(wheelAction(wheel(-2.5, { deltaX: 7.5 }), 800))).toEqual({ x: -7.5, y: 2.5 });
    expect(panOf(wheelAction(wheel(3, { deltaMode: 1 }), 800))?.y).toBe(-48);
    expect(panOf(wheelAction(wheel(1, { deltaMode: 2 }), 800))?.y).toBe(-800);
  });

  it('zooms with Ctrl or ⌘, one mouse notch a step of about 20 %', () => {
    expect(zoomOf(wheelAction(wheel(100, { ctrlKey: true }), 800))).toBeCloseTo(Math.exp(-0.2));
    expect(zoomOf(wheelAction(wheel(-100, { metaKey: true }), 800))).toBeCloseTo(Math.exp(0.2));
    // A pinch's small deltas pass unchanged.
    expect(zoomOf(wheelAction(wheel(-4, { ctrlKey: true }), 800))).toBeCloseTo(Math.exp(0.04));
  });
});
