import { describe, expect, it } from 'vitest';

import type { OcrDocument, OcrLine } from '../../lib/ipc/api';
import {
  allText,
  blockText,
  copiedText,
  documentText,
  drawOrder,
  freeSpace,
  groupPieces,
  joinLines,
  keepsLines,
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
    expect(groupPieces(order, ['end of a', 'b', 'c', 'd', 'e'])).toEqual([
      { block: 0, lines: ['end of a', 'b'] },
      { block: 1, lines: ['c'] },
      { block: -1, lines: ['d'] },
      { block: -1, lines: ['e'] },
    ]);
  });

  it('leaves out lines with nothing selected', () => {
    expect(groupPieces(order, [null, 'b', 'start of c', null, null])).toEqual([
      { block: 0, lines: ['b'] },
      { block: 1, lines: ['start of c'] },
    ]);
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
    expect(allText(doc)).toEqual([
      { block: 0, lines: ['Title'] },
      { block: 1, lines: ['第一行', '第二行'] },
    ]);
  });
});

describe('joinLines', () => {
  it('joins Latin and Hangul wraps with a space, CJK without, and undoes soft hyphenation', () => {
    expect(joinLines(['Hello', 'world'])).toBe('Hello world');
    expect(joinLines(['날씨가', '좋습니다'])).toBe('날씨가 좋습니다');
    expect(joinLines(['一起去公园', '散步吧。'])).toBe('一起去公园散步吧。');
    expect(joinLines(['日本語の', '文章です。'])).toBe('日本語の文章です。');
    expect(joinLines(['transla-', 'tion works'])).toBe('translation works');
    expect(joinLines(['soft\u00ad', 'hyphen'])).toBe('softhyphen');
    expect(joinLines(['well-', 'Known'])).toBe('well- Known');
  });
});

describe('copiedText & documentText', () => {
  it('joins paragraphs and separates blocks by a blank line', () => {
    const groups = [
      { block: 0, lines: ['Hello', 'world'] },
      { block: 1, lines: ['一起去公园', '散步吧。'] },
      { block: 2, lines: ['Order #2026'] },
    ];
    expect(copiedText(groups)).toBe('Hello world\n\n一起去公园散步吧。\n\nOrder #2026');
  });

  it('keeps separate lines for blocks flagged by kept', () => {
    const groups = [
      { block: 0, lines: ['General', 'Appearance', 'Notifications', 'Privacy and security'] },
      { block: 1, lines: ['Next'] },
    ];
    expect(copiedText(groups, new Set([0]))).toBe('General\nAppearance\nNotifications\nPrivacy and security\n\nNext');
    expect(blockText([' a ', '  ', 'b'], true)).toBe('a\nb');
  });

  it('leaves out blank lines and empty blocks', () => {
    expect(
      copiedText([
        { block: 0, lines: [' a ', '  '] },
        { block: 1, lines: [] },
        { block: 2, lines: ['b'] },
      ]),
    ).toBe('a\n\nb');
  });

  it('keeps a sidebar’s short labels on separate lines while joining wrapped paragraphs', () => {
    const sidebar: OcrDocument = {
      width: 1000,
      height: 1000,
      lines: [
        level('General', 100, 100, 80),
        level('Appearance', 100, 130, 130),
        level('Notifications', 100, 160, 150),
        level('Privacy and security', 100, 190, 220),
        level('A paragraph that', 100, 300, 600),
        level('wraps over a few', 100, 330, 580),
        level('lines of text and', 100, 360, 610),
        level('ends', 100, 390, 100),
      ],
      blocks: [{ lines: [0, 1, 2, 3] }, { lines: [4, 5, 6, 7] }],
    };
    expect(documentText(sidebar)).toBe(
      'General\nAppearance\nNotifications\nPrivacy and security\n\n' +
        'A paragraph that wraps over a few lines of text and ends',
    );
  });

  it('measures vertical columns along their reading length for keepsLines', () => {
    const column = (text: string, top: number, length: number): OcrLine =>
      line(text, [
        [530, top],
        [530, top + length],
        [500, top + length],
        [500, top],
      ]);
    const boxes = [
      column('目录', 100, 60),
      column('设置与隐私', 100, 150),
      column('帮助', 100, 60),
      column('关于本应用的说明', 100, 240),
    ].map(lineBox);
    expect(keepsLines(boxes)).toBe(true);
    expect(keepsLines([lineBox(level('A line', 0, 0, 600)), lineBox(level('and', 0, 30, 100))])).toBe(false);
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
