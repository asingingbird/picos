import { describe, expect, it } from 'vitest';

import type { OcrDocument, OcrLine } from '../../lib/ipc/api';
import {
  allText,
  copiedText,
  drawOrder,
  freeSpace,
  groupPieces,
  lineBox,
  outlineCorners,
  revealDelay,
  roundedPath,
} from './text-layer';

function line(text: string, corners: OcrLine['corners']): OcrLine {
  return { text, confidence: 1, corners, angle: 0 };
}

/** A level line `x` to `x + width`, `y` to `y + 20`. */
function level(text: string, x: number, y: number, width = 100): OcrLine {
  return line(text, [
    [x, y],
    [x + width, y],
    [x + width, y + 20],
    [x, y + 20],
  ]);
}

describe('lineBox', () => {
  it('runs a column read top to bottom down the image', () => {
    // Its first corner is the top right: the top-left as the column reads.
    const box = lineBox(
      line('竖排', [
        [40, 10],
        [40, 110],
        [10, 110],
        [10, 10],
      ]),
    );
    expect(box).toMatchObject({ x: 40, y: 10, length: 100, height: 30 });
    expect(box.degrees).toBeCloseTo(90);
  });

  it('turns a line read upside down half a turn', () => {
    const box = lineBox(
      line('upside down', [
        [110, 30],
        [10, 30],
        [10, 10],
        [110, 10],
      ]),
    );
    expect(box).toMatchObject({ x: 110, y: 30, length: 100, height: 20 });
    expect(Math.abs(box.degrees)).toBeCloseTo(180);
  });
});

describe('drawOrder', () => {
  it('draws block by block, then the lines no block holds, each once', () => {
    const doc: OcrDocument = {
      width: 400,
      height: 400,
      lines: [level('a', 0, 0), level('b', 0, 30), level('c', 200, 0), level('d', 0, 300)],
      blocks: [{ lines: [2] }, { lines: [0, 1, 2] }],
    };
    expect(drawOrder(doc)).toEqual([
      { line: 2, block: 0 },
      { line: 0, block: 1 },
      { line: 1, block: 1 },
      { line: 3, block: -1 },
    ]);
  });
});

describe('groupPieces', () => {
  const order = [
    { line: 0, block: 0 },
    { line: 1, block: 0 },
    { line: 2, block: 1 },
    { line: 3, block: -1 },
    { line: 4, block: -1 },
  ];

  it('keeps a block’s selected lines together and the rest apart', () => {
    expect(groupPieces(order, ['end of a', 'b', 'c', 'd', 'e'])).toEqual([['end of a', 'b'], ['c'], ['d'], ['e']]);
  });

  it('leaves out lines with nothing selected', () => {
    expect(groupPieces(order, [null, 'b', 'start of c', null, null])).toEqual([['b'], ['start of c']]);
    expect(groupPieces(order, [null, '', null, null, null])).toEqual([]);
  });
});

describe('allText', () => {
  it('copies every line, grouped by block', () => {
    const doc: OcrDocument = {
      width: 400,
      height: 400,
      lines: [level('第一行', 0, 0), level('第二行', 0, 30), level('Title', 0, 100)],
      blocks: [{ lines: [2] }, { lines: [0, 1] }],
    };
    expect(allText(doc)).toEqual([['Title'], ['第一行', '第二行']]);
  });
});

describe('copiedText', () => {
  it('keeps each line on its own, and blocks a blank line apart', () => {
    const groups = [['Crop, resize, and scan QR codes.', '轻量、优雅的图片查看器。'], ['Order #2026']];
    expect(copiedText(groups)).toBe('Crop, resize, and scan QR codes.\n轻量、优雅的图片查看器。\n\nOrder #2026');
  });

  it('leaves out blank lines and empty blocks', () => {
    expect(copiedText([[' a ', '  '], [], ['b']])).toBe('a\n\nb');
  });
});

describe('outlineCorners', () => {
  it('stands off a level line on every side', () => {
    const corners = [
      { x: 10, y: 20 },
      { x: 110, y: 20 },
      { x: 110, y: 40 },
      { x: 10, y: 40 },
    ];
    expect(outlineCorners(corners, 3)).toEqual([
      { x: 7, y: 17 },
      { x: 113, y: 17 },
      { x: 113, y: 43 },
      { x: 7, y: 43 },
    ]);
  });

  it('stands off a tilted line along its slant, not as an upright box', () => {
    // A line 100 long and 20 high turned 30° clockwise, from (0, 0).
    const [c, s] = [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6)];
    const corners = [
      { x: 0, y: 0 },
      { x: 100 * c, y: 100 * s },
      { x: 100 * c - 20 * s, y: 100 * s + 20 * c },
      { x: -20 * s, y: 20 * c },
    ];
    const out = outlineCorners(corners, 3)!;
    // Still a rectangle along the slant: sides 106 and 26, at 30°.
    const side = (a: { x: number; y: number }, b: { x: number; y: number }) => Math.hypot(b.x - a.x, b.y - a.y);
    expect(side(out[0]!, out[1]!)).toBeCloseTo(106);
    expect(side(out[1]!, out[2]!)).toBeCloseTo(26);
    expect(Math.atan2(out[1]!.y - out[0]!.y, out[1]!.x - out[0]!.x)).toBeCloseTo(Math.PI / 6);
    // Its first corner sits 3 back along the line and 3 up across it.
    expect(out[0]!.x).toBeCloseTo(-3 * c + 3 * s);
    expect(out[0]!.y).toBeCloseTo(-3 * s - 3 * c);
  });

  it('draws no outline for a box with no height', () => {
    const flat = [
      { x: 0, y: 0 },
      { x: 10, y: 0 },
      { x: 10, y: 0 },
      { x: 0, y: 0 },
    ];
    expect(outlineCorners(flat, 3)).toBeNull();
  });
});

describe('freeSpace', () => {
  it('measures the room to the lines stacked above and below, not to those beside', () => {
    const lines = [
      level('first', 0, 0), // 0 to 20 high
      level('second', 0, 30), // 10 below the first
      level('beside the second', 300, 30), // to its right: not stacked
      level('third', 50, 70), // 20 below the second, overlapping it along
    ];
    expect(freeSpace(lines)).toEqual([
      { above: Infinity, below: 10 },
      { above: 10, below: 20 },
      { above: Infinity, below: Infinity },
      { above: 20, below: Infinity },
    ]);
  });

  it('measures tilted lines across their own slant', () => {
    // Two lines 100 long and 20 high at 30°, the second 30 further across.
    const [c, s] = [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6)];
    const tilted = (offset: number): OcrLine =>
      line('tilted', [
        [-offset * s, offset * c],
        [100 * c - offset * s, 100 * s + offset * c],
        [100 * c - (offset + 20) * s, 100 * s + (offset + 20) * c],
        [-(offset + 20) * s, (offset + 20) * c],
      ]);
    const [first, second] = freeSpace([tilted(0), tilted(30)]);
    expect(first!.below).toBeCloseTo(10);
    expect(second!.above).toBeCloseTo(10);
  });
});

describe('roundedPath', () => {
  const square = [
    { x: 0, y: 0 },
    { x: 100, y: 0 },
    { x: 100, y: 20 },
    { x: 0, y: 20 },
  ];

  it('rounds each corner the way the outline turns, mirrored views included', () => {
    expect(roundedPath(square, 4)).toBe(
      'M0.00 4.00A4.00 4.00 0 0 1 4.00 0.00L96.00 0.00A4.00 4.00 0 0 1 100.00 4.00' +
        'L100.00 16.00A4.00 4.00 0 0 1 96.00 20.00L4.00 20.00A4.00 4.00 0 0 1 0.00 16.00Z',
    );
    const mirrored = [...square].reverse();
    expect(roundedPath(mirrored, 4)).toContain(' 0 0 0 ');
    expect(roundedPath(mirrored, 4)).not.toContain(' 0 0 1 ');
  });

  it('keeps the radius within half the shortest side', () => {
    const thin = [
      { x: 0, y: 0 },
      { x: 100, y: 0 },
      { x: 100, y: 4 },
      { x: 0, y: 4 },
    ];
    expect(roundedPath(thin, 4)).toContain('A2.00 2.00');
  });
});

describe('revealDelay', () => {
  it('brings lines in from the top over 600 ms', () => {
    expect(revealDelay(level('top', 0, 0), 400)).toBe(0);
    expect(revealDelay(level('middle', 0, 200), 400)).toBe(300);
    expect(revealDelay(level('past the end', 0, 900), 400)).toBe(600);
  });
});
