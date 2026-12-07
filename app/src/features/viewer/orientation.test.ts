import { describe, expect, it } from 'vitest';

import {
  flipHorizontal,
  flipVertical,
  invert,
  orientationMatrix,
  orientedSize,
  reorientView,
  rotate,
  toImageRect,
  transformPoint,
  UPRIGHT,
  type Orientation,
} from './orientation';
import type { Point, Size } from './zoom';

const image: Size = { width: 600, height: 400 };

const ALL: Orientation[] = [0, 1, 2, 3].flatMap((turns) => [
  { turns, mirrored: false },
  { turns, mirrored: true },
]);

function shownAt(orientation: Orientation, point: Point): Point {
  return transformPoint(orientationMatrix(orientation, image), point);
}

function expectPoint(actual: Point, expected: Point): void {
  expect(actual.x).toBeCloseTo(expected.x);
  expect(actual.y).toBeCloseTo(expected.y);
}

describe('orientationMatrix', () => {
  it('maps the image exactly onto its oriented box', () => {
    for (const orientation of ALL) {
      const box = orientedSize(image, orientation);
      const corners = [
        { x: 0, y: 0 },
        { x: image.width, y: 0 },
        { x: 0, y: image.height },
        { x: image.width, y: image.height },
      ].map((corner) => shownAt(orientation, corner));
      const xs = corners.map((corner) => Math.round(corner.x)).sort((a, b) => a - b);
      const ys = corners.map((corner) => Math.round(corner.y)).sort((a, b) => a - b);
      expect(xs).toEqual([0, 0, box.width, box.width]);
      expect(ys).toEqual([0, 0, box.height, box.height]);
    }
  });

  it('turns a quarter clockwise', () => {
    // The top-left pixel ends up at the top right.
    expectPoint(shownAt({ turns: 1, mirrored: false }, { x: 0, y: 0 }), { x: 400, y: 0 });
  });
});

describe('rotate and flip', () => {
  it('turn and mirror the image as it looks on screen, whatever came before', () => {
    const point = { x: 120, y: 75 };
    for (const orientation of ALL) {
      const before = shownAt(orientation, point);
      const box = orientedSize(image, orientation);
      expectPoint(shownAt(rotate(orientation, 1), point), { x: box.height - before.y, y: before.x });
      expectPoint(shownAt(rotate(orientation, -1), point), { x: before.y, y: box.width - before.x });
      expectPoint(shownAt(flipHorizontal(orientation), point), { x: box.width - before.x, y: before.y });
      expectPoint(shownAt(flipVertical(orientation), point), { x: before.x, y: box.height - before.y });
    }
  });

  it('comes back upright after four turns or two flips', () => {
    let orientation = UPRIGHT;
    for (let i = 0; i < 4; i++) orientation = rotate(orientation, 1);
    expect(orientation).toEqual(UPRIGHT);
    expect(flipVertical(flipVertical(UPRIGHT))).toEqual(UPRIGHT);
    expect(rotate(rotate(flipHorizontal(UPRIGHT), 1), -1)).toEqual(flipHorizontal(UPRIGHT));
  });

  it('swaps width and height on a quarter turn only', () => {
    expect(orientedSize(image, rotate(UPRIGHT, 1))).toEqual({ width: 400, height: 600 });
    expect(orientedSize(image, flipVertical(UPRIGHT))).toEqual(image);
  });
});

describe('invert', () => {
  it('undoes every orientation', () => {
    const point = { x: 33, y: 250 };
    for (const orientation of ALL) {
      const matrix = orientationMatrix(orientation, image);
      expectPoint(transformPoint(invert(matrix), transformPoint(matrix, point)), point);
    }
  });
});

describe('toImageRect', () => {
  it('finds the image pixels under a region of the turned image', () => {
    // The left 100 columns of the clockwise-turned image are the bottom
    // 100 rows of the image.
    const rect = toImageRect({ left: 0, top: 0, right: 100, bottom: 600 }, rotate(UPRIGHT, 1), image);
    expect(rect).toEqual({ left: 0, top: 300, right: 600, bottom: 400 });
  });
});

describe('reorientView', () => {
  it('keeps the image pixel under the anchor in place', () => {
    const view = { scale: 0.5, x: -40, y: 10 };
    const anchor = { x: 200, y: 150 };
    const from = UPRIGHT;
    const to = rotate(UPRIGHT, 1);
    const next = reorientView(view, from, to, image, anchor);
    const pixelBefore = transformPoint(invert(orientationMatrix(from, image)), {
      x: (anchor.x - view.x) / view.scale,
      y: (anchor.y - view.y) / view.scale,
    });
    const pixelAfter = transformPoint(invert(orientationMatrix(to, image)), {
      x: (anchor.x - next.x) / next.scale,
      y: (anchor.y - next.y) / next.scale,
    });
    expectPoint(pixelAfter, pixelBefore);
    expect(next.scale).toBe(view.scale);
  });
});
