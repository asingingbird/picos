import { describe, expect, it } from 'vitest';

import type { EditOp, OpenedImage } from '../../lib/ipc/api';
import { CropTool } from './crop-tool.svelte';
import { dragRect, fitAspect, presetAspect, straightenScale, trailingCropSteps, type Rect } from './crop';

const bounds = { width: 400, height: 300 };
const start: Rect = { x: 100, y: 100, width: 200, height: 100 };

describe('presetAspect', () => {
  it('holds a preset to its ratio, stood up for portrait', () => {
    expect(presetAspect('free', bounds, false)).toBeNull();
    expect(presetAspect('square', bounds, true)).toEqual([1, 1]);
    expect(presetAspect('16:9', bounds, false)).toEqual([16, 9]);
    expect(presetAspect('16:9', bounds, true)).toEqual([9, 16]);
    expect(presetAspect('original', bounds, false)).toEqual([400, 300]);
    // A portrait image is portrait to begin with.
    expect(presetAspect('original', { width: 300, height: 400 }, true)).toEqual([300, 400]);
  });
});

describe('straightenScale', () => {
  it('matches the size Rust keeps', () => {
    // `straightening_keeps_the_largest_part_with_the_same_proportions` in edit.rs.
    expect(Math.floor(1000 * straightenScale({ width: 1000, height: 1000 }, 45))).toBe(707);
    const scale = straightenScale({ width: 4000, height: 3000 }, -5);
    expect([Math.floor(4000 * scale), Math.floor(3000 * scale)]).toEqual([3595, 2696]);
    expect(straightenScale(bounds, 0)).toBe(1);
  });
});

describe('fitAspect', () => {
  it('centers the largest rectangle of the ratio', () => {
    expect(fitAspect(bounds, 1)).toEqual({ x: 50, y: 0, width: 300, height: 300 });
    expect(fitAspect(bounds, 2)).toEqual({ x: 0, y: 50, width: 400, height: 200 });
  });
});

describe('dragRect', () => {
  it('moves the whole rectangle, but not out of the image', () => {
    expect(dragRect(start, 'move', 30, -20, bounds, null, 10)).toEqual({ ...start, x: 130, y: 80 });
    expect(dragRect(start, 'move', 500, -500, bounds, null, 10)).toEqual({ ...start, x: 200, y: 0 });
  });

  it('moves only the edges a free handle holds', () => {
    expect(dragRect(start, 'e', 50, 40, bounds, null, 10)).toEqual({ x: 100, y: 100, width: 250, height: 100 });
    expect(dragRect(start, 'nw', -50, -40, bounds, null, 10)).toEqual({ x: 50, y: 60, width: 250, height: 140 });
    // Past the image edge, and past the other edge.
    expect(dragRect(start, 'sw', -500, 500, bounds, null, 10)).toEqual({ x: 0, y: 100, width: 300, height: 200 });
    expect(dragRect(start, 'n', 0, 500, bounds, null, 10)).toEqual({ x: 100, y: 190, width: 200, height: 10 });
  });

  it('keeps the proportions and the opposite corner with an aspect', () => {
    // 2:1 like the start; the corner follows the larger pull.
    expect(dragRect(start, 'se', 40, 0, bounds, 2, 10)).toEqual({ x: 100, y: 100, width: 240, height: 120 });
    expect(dragRect(start, 'se', 0, 40, bounds, 2, 10)).toEqual({ x: 100, y: 100, width: 280, height: 140 });
    // Out of room below: the height limits the width.
    expect(dragRect(start, 'se', 500, 500, bounds, 2, 10)).toEqual({ x: 100, y: 100, width: 300, height: 150 });
    // Up and left from the bottom-right corner.
    expect(dragRect(start, 'nw', -100, 0, bounds, 2, 10)).toEqual({ x: 0, y: 50, width: 300, height: 150 });
  });

  it('keeps the center of the other axis for an edge with an aspect', () => {
    expect(dragRect(start, 'e', 40, 0, bounds, 2, 10)).toEqual({ x: 100, y: 90, width: 240, height: 120 });
    // It grows only as far as the image allows on both sides of that center.
    expect(dragRect(start, 's', 0, 500, bounds, 2, 10)).toEqual({ x: 0, y: 100, width: 400, height: 200 });
  });
});

describe('trailingCropSteps', () => {
  const turn: EditOp = { kind: 'rotate90', turns: 1 };
  const straighten: EditOp = { kind: 'straighten', tenths: -35 };
  const crop = { kind: 'crop', x: 10, y: 20, width: 300, height: 200 } as const;

  it('takes the straightening and the crop the tool added together', () => {
    expect(trailingCropSteps([turn, straighten, crop])).toEqual({ count: 2, tenths: -35, crop });
    expect(trailingCropSteps([straighten, turn, crop])).toEqual({ count: 1, tenths: 0, crop });
    expect(trailingCropSteps([turn, straighten])).toEqual({ count: 1, tenths: -35, crop: null });
  });

  it('takes nothing when something else came last', () => {
    expect(trailingCropSteps([])).toEqual({ count: 0, tenths: 0, crop: null });
    expect(trailingCropSteps([straighten, crop, turn]).count).toBe(0);
  });
});

describe('CropTool', () => {
  const image = (width: number, height: number): OpenedImage => ({
    id: 1,
    path: 'photo.jpg',
    name: 'photo.jpg',
    info: { format: 'jpeg', width, height, orientation: 1, fileSize: 1, animated: false, iccProfile: false },
    webviewNative: true,
  });

  it('opens again on the crop it made, coming out at the same size', () => {
    for (const tenths of [0, 35, -120]) {
      const crop = { kind: 'crop', x: 103, y: 41, width: 1601, height: 997 } as const;
      const tool = new CropTool(image(4000, 3000), { count: tenths ? 2 : 1, tenths, crop });
      expect(tool.tenths).toBe(tenths);
      expect(tool.reopened).toBe(tenths ? 2 : 1);
      expect(tool.outputSize).toEqual({ width: 1601, height: 997 });
      expect(tool.changed).toBe(true);
    }
  });

  it('starts on the whole image when there is nothing to reopen', () => {
    const tool = new CropTool(image(400, 300));
    expect([tool.reopened, tool.tenths, tool.changed]).toEqual([0, 0, false]);
    expect(tool.rect).toEqual({ x: 0, y: 0, width: 400, height: 300 });
  });
});
