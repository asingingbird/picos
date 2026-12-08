import { describe, expect, it } from 'vitest';

import type { OcrDocument, OcrLine } from '../../lib/ipc/api';
import { allText, blockBounds, copiedText, drawOrder, groupPieces, lineBox } from './text-layer';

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

describe('blockBounds', () => {
  it('covers every corner of the block’s lines, tilted ones included', () => {
    const doc: OcrDocument = {
      width: 400,
      height: 400,
      lines: [
        level('a', 10, 10),
        line('tilted', [
          [5, 60],
          [100, 40],
          [104, 60],
          [9, 80],
        ]),
      ],
      blocks: [{ lines: [0, 1] }, { lines: [] }],
    };
    expect(blockBounds(doc, 0)).toEqual({ x: 5, y: 10, width: 105, height: 70 });
    expect(blockBounds(doc, 1)).toEqual({ x: 0, y: 0, width: 0, height: 0 });
  });
});
