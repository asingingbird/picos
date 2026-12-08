import { describe, expect, it } from 'vitest';

import { MAX_SIDE, matchingSide, resizeTarget, type ResizeInput } from './resize';

const photo = { width: 4000, height: 3000 };
const input = (changes: Partial<ResizeInput>): ResizeInput => ({
  width: 4000,
  height: 3000,
  percent: 100,
  longEdge: 4000,
  ...changes,
});

describe('matchingSide', () => {
  it('keeps the proportions, rounded and never 0', () => {
    expect(matchingSide(photo, 1000, 'width')).toBe(750);
    expect(matchingSide(photo, 1000, 'height')).toBe(1333);
    expect(matchingSide({ width: 10_000, height: 1 }, 100, 'width')).toBe(1);
  });
});

describe('resizeTarget', () => {
  it('takes exact pixels as given', () => {
    expect(resizeTarget(photo, 'pixels', input({ width: 640, height: 640 }))).toEqual({ width: 640, height: 640 });
  });

  it('scales by a percentage or to a long edge', () => {
    expect(resizeTarget(photo, 'percent', input({ percent: 50 }))).toEqual({ width: 2000, height: 1500 });
    expect(resizeTarget(photo, 'percent', input({ percent: 12.5 }))).toEqual({ width: 500, height: 375 });
    expect(resizeTarget(photo, 'longEdge', input({ longEdge: 1600 }))).toEqual({ width: 1600, height: 1200 });
    // The long edge of a portrait image is its height.
    expect(resizeTarget({ width: 3000, height: 4000 }, 'longEdge', input({ longEdge: 1600 }))).toEqual({
      width: 1200,
      height: 1600,
    });
  });

  it('refuses what Rust would refuse, or what is not a number', () => {
    for (const [mode, changes] of [
      ['pixels', { width: 0 }],
      ['pixels', { width: 12.5 }],
      ['pixels', { height: Number.NaN }],
      ['pixels', { width: MAX_SIDE + 1 }],
      // Each side fits, but not the pixels in all.
      ['pixels', { width: MAX_SIDE, height: MAX_SIDE }],
      ['percent', { percent: 0 }],
      ['percent', { percent: Number.NaN }],
      ['percent', { percent: 10_000 }],
      ['longEdge', { longEdge: 0 }],
    ] as const) {
      expect(resizeTarget(photo, mode, input(changes)), `${mode} ${JSON.stringify(changes)}`).toBeNull();
    }
  });
});
