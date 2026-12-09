import { describe, expect, it } from 'vitest';

import type { Point } from '../../lib/ipc/api';
import { orientationMatrix, transformPoint, UPRIGHT, type Orientation } from '../viewer/orientation';
import type { Size, View } from '../viewer/zoom';
import {
  framePixel,
  LOUPE_CELL,
  LOUPE_GAP,
  LOUPE_SIZE,
  loupePlace,
  loupeTiles,
  loupeTransform,
  pixelAt,
  startPixel,
  stepPixel,
  toScreen,
} from './pick';

const image: Size = { width: 100, height: 50 };
const view: View = { scale: 2, x: 10, y: 20 };

const ALL: Orientation[] = [0, 1, 2, 3].flatMap((turns) => [
  { turns, mirrored: false },
  { turns, mirrored: true },
]);

const matrix = (orientation: Orientation) => orientationMatrix(orientation, image);

describe('the pixel under the pointer', () => {
  it('follows the zoom and pan, and is null off the image', () => {
    const upright = matrix(UPRIGHT);
    expect(pixelAt({ x: 10, y: 20 }, view, upright, image)).toEqual({ x: 0, y: 0 });
    expect(pixelAt({ x: 11.9, y: 21.9 }, view, upright, image)).toEqual({ x: 0, y: 0 });
    expect(pixelAt({ x: 12, y: 22 }, view, upright, image)).toEqual({ x: 1, y: 1 });
    // The last pixel ends at 10 + 2 × 100 across and 20 + 2 × 50 down.
    expect(pixelAt({ x: 209.9, y: 119.9 }, view, upright, image)).toEqual({ x: 99, y: 49 });
    expect(pixelAt({ x: 210, y: 50 }, view, upright, image)).toBeNull();
    expect(pixelAt({ x: 9.9, y: 50 }, view, upright, image)).toBeNull();
    expect(pixelAt({ x: 50, y: 19.9 }, view, upright, image)).toBeNull();
  });

  it('follows a turn and a flip', () => {
    // Turned clockwise, the image's top-left pixel is at the top right.
    const turned = matrix({ turns: 1, mirrored: false });
    const scale1: View = { scale: 1, x: 0, y: 0 };
    expect(toScreen({ x: 0, y: 0 }, scale1, turned)).toEqual({ x: 49.5, y: 0.5 });
    expect(pixelAt({ x: 49.5, y: 0.5 }, scale1, turned, image)).toEqual({ x: 0, y: 0 });
    // Mirrored, the top-left pixel is at the top right.
    const mirrored = matrix({ turns: 0, mirrored: true });
    expect(pixelAt({ x: 99.5, y: 0.5 }, scale1, mirrored, image)).toEqual({ x: 0, y: 0 });

    for (const orientation of ALL) {
      for (const pixel of [
        { x: 0, y: 0 },
        { x: 99, y: 0 },
        { x: 37, y: 21 },
        { x: 99, y: 49 },
      ]) {
        const screen = toScreen(pixel, view, matrix(orientation));
        expect(pixelAt(screen, view, matrix(orientation), image), JSON.stringify(orientation)).toEqual(pixel);
      }
    }
  });

  it('starts at the canvas center, or the image center when that is off the image', () => {
    const upright = matrix(UPRIGHT);
    expect(startPixel({ width: 220, height: 140 }, view, upright, image)).toEqual({ x: 50, y: 25 });
    const away: View = { scale: 1, x: 1000, y: 1000 };
    expect(startPixel({ width: 200, height: 100 }, away, upright, image)).toEqual({ x: 50, y: 25 });
  });
});

describe('arrow keys', () => {
  it('move the pick point one pixel, or ten, held inside the image', () => {
    const upright = matrix(UPRIGHT);
    expect(stepPixel({ x: 10, y: 10 }, 'ArrowRight', 1, upright, image)).toEqual({ x: 11, y: 10 });
    expect(stepPixel({ x: 10, y: 10 }, 'ArrowUp', 10, upright, image)).toEqual({ x: 10, y: 0 });
    expect(stepPixel({ x: 0, y: 0 }, 'ArrowLeft', 1, upright, image)).toEqual({ x: 0, y: 0 });
    expect(stepPixel({ x: 95, y: 45 }, 'ArrowRight', 10, upright, image)).toEqual({ x: 99, y: 45 });
    expect(stepPixel({ x: 95, y: 45 }, 'ArrowDown', 10, upright, image)).toEqual({ x: 95, y: 49 });
    expect(stepPixel({ x: 10, y: 10 }, 'Enter', 1, upright, image)).toBeNull();
  });

  it('move the way they point on screen, however the view is turned', () => {
    // Turned clockwise, right on screen is up in the image.
    const turned = matrix({ turns: 1, mirrored: false });
    expect(stepPixel({ x: 10, y: 10 }, 'ArrowRight', 1, turned, image)).toEqual({ x: 10, y: 9 });
    expect(stepPixel({ x: 10, y: 10 }, 'ArrowDown', 1, turned, image)).toEqual({ x: 11, y: 10 });

    const steps: [string, Point][] = [
      ['ArrowRight', { x: 2, y: 0 }],
      ['ArrowLeft', { x: -2, y: 0 }],
      ['ArrowDown', { x: 0, y: 2 }],
      ['ArrowUp', { x: 0, y: -2 }],
    ];
    for (const orientation of ALL) {
      const shown = matrix(orientation);
      const from = { x: 40, y: 20 };
      const before = toScreen(from, view, shown);
      for (const [key, moved] of steps) {
        const after = toScreen(stepPixel(from, key, 1, shown, image)!, view, shown);
        expect({ x: after.x - before.x, y: after.y - before.y }, `${key} ${JSON.stringify(orientation)}`).toEqual(
          moved,
        );
      }
    }
  });
});

describe('the screen pick', () => {
  it('maps the pointer to the frozen frame’s physical pixels at any monitor scale', () => {
    // A 3360 × 1890 monitor at 175 %, its overlay 1920 × 1080 CSS pixels.
    const frame: Size = { width: 3360, height: 1890 };
    const scale = 3360 / 1920;
    expect(framePixel({ x: 100.3, y: 50 }, scale, frame)).toEqual({ x: 175, y: 87 });
    expect(framePixel({ x: 0, y: 0 }, scale, frame)).toEqual({ x: 0, y: 0 });
    // The last CSS pixel's far edge is still the last physical pixel.
    expect(framePixel({ x: 1920, y: 1080 }, scale, frame)).toEqual({ x: 3359, y: 1889 });
    expect(framePixel({ x: -3, y: 2000 }, scale, frame)).toEqual({ x: 0, y: 1889 });
    // A Retina screen: two physical pixels per CSS pixel, each reachable.
    const retina: Size = { width: 2880, height: 1800 };
    expect(framePixel({ x: 10, y: 0.25 }, 2, retina)).toEqual({ x: 20, y: 0 });
    expect(framePixel({ x: 10.5, y: 0.5 }, 2, retina)).toEqual({ x: 21, y: 1 });
  });
});

describe('the loupe', () => {
  const area: Size = { width: 1000, height: 800 };

  it('sits above and to the right of the point, or across it near an edge', () => {
    expect(loupePlace({ x: 500, y: 500 }, area)).toEqual({ x: 500 + LOUPE_GAP, y: 500 - LOUPE_GAP - LOUPE_SIZE });
    expect(loupePlace({ x: 990, y: 500 }, area).x).toBe(990 - LOUPE_GAP - LOUPE_SIZE);
    expect(loupePlace({ x: 500, y: 50 }, area).y).toBe(50 + LOUPE_GAP);
    // A canvas smaller than the loupe keeps its corner in view.
    expect(loupePlace({ x: 50, y: 50 }, { width: 100, height: 100 })).toEqual({ x: 0, y: 0 });
  });

  it('puts the pick point in its middle, turned as the view is', () => {
    expect(loupeTransform({ x: 10, y: 20 }, matrix(UPRIGHT))).toBe(
      'translate(-24px, -104px) scale(8) matrix(1, 0, 0, 1, 0, 0)',
    );
    for (const orientation of ALL) {
      const shown = matrix(orientation);
      const pixel = { x: 37, y: 21 };
      const [, x, y] = /translate\((-?[\d.]+)px, (-?[\d.]+)px\)/.exec(loupeTransform(pixel, shown))!.map(Number);
      // The pixel's middle, and its right neighbor one cell along the way the view shows it.
      const at = (point: Point) => {
        const turned = transformPoint(shown, point);
        return { x: x! + turned.x * LOUPE_CELL, y: y! + turned.y * LOUPE_CELL };
      };
      expect(at({ x: 37.5, y: 21.5 })).toEqual({ x: LOUPE_SIZE / 2, y: LOUPE_SIZE / 2 });
      const neighbor = stepPixel(pixel, 'ArrowRight', 1, shown, image)!;
      expect(at({ x: neighbor.x + 0.5, y: neighbor.y + 0.5 })).toEqual({
        x: LOUPE_SIZE / 2 + LOUPE_CELL,
        y: LOUPE_SIZE / 2,
      });
    }
  });

  it('draws the full-resolution tiles around the point', () => {
    const large: Size = { width: 1000, height: 2000 };
    expect(loupeTiles({ x: 100, y: 100 }, large).map((tile) => tile.key)).toEqual(['0/0/0']);
    expect(loupeTiles({ x: 3, y: 3 }, large).map((tile) => tile.key)).toEqual(['0/0/0']);
    expect(loupeTiles({ x: 510, y: 100 }, large).map((tile) => tile.key)).toEqual(['0/0/0', '0/1/0']);
    expect(loupeTiles({ x: 510, y: 1020 }, large).map((tile) => tile.key)).toEqual([
      '0/0/1',
      '0/1/1',
      '0/0/2',
      '0/1/2',
    ]);
    // The last column is narrower; nothing past the image is asked for.
    const [last] = loupeTiles({ x: 999, y: 10 }, large);
    expect(last).toMatchObject({ x: 1, left: 512, width: 488, height: 512 });
    expect(loupeTiles({ x: 999, y: 1999 }, large).map((tile) => tile.key)).toEqual(['0/1/3']);
  });
});
