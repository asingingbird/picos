import { describe, expect, it } from 'vitest';

import type { EditOp, OpenedImage, Shape } from '../../lib/ipc/api';
import {
  arrowHead,
  dragHandle,
  estimateText,
  hitTest,
  layerSvg,
  lineWidthOf,
  lineWidths,
  redactCell,
  restyle,
  shapeFromDrag,
  strokeWidth,
  textSizeOf,
  type Style,
} from './annotate';
import { AnnotateTool, trailingAnnotation } from './annotate-tool.svelte';

const size = { width: 1200, height: 800 };
const style: Style = { color: '#ff3b30', width: 4, textSize: 20, zoom: 2, fill: false, redactMode: 'solid' };

const image = (width: number, height: number): OpenedImage => ({
  id: 1,
  path: 'shot.png',
  name: 'shot.png',
  info: { format: 'png', width, height, orientation: 1, fileSize: 1, animated: false, iccProfile: false },
  webviewNative: true,
});

const line: Shape = { kind: 'line', from: { x: 10, y: 10 }, to: { x: 110, y: 10 }, color: '#000000', stroke: 4 };

describe('layerSvg', () => {
  it('is an SVG the size of the image, escaping any text it carries', () => {
    const svg = layerSvg(
      [{ kind: 'text', at: { x: 5, y: 5 }, text: '<script>alert("1")</script> & \'x\'', color: '#000000', size: 20 }],
      size,
    );
    expect(svg).toMatch(/^<svg xmlns="http:\/\/www.w3.org\/2000\/svg" width="1200" height="800" viewBox="0 0 1200 800">/);
    expect(svg).not.toContain('<script');
    expect(svg).toContain('&#60;script&#62;alert(&#34;1&#34;)&#60;/script&#62; &#38; &#39;x&#39;');
  });

  it('leaves redactions and magnifier discs to Rust, but draws the rings and the line between them', () => {
    const shapes: Shape[] = [
      { kind: 'redact', rect: { x: 0, y: 0, width: 50, height: 50 }, mode: 'solid', cell: 8 },
      {
        kind: 'magnifier',
        source: { x: 100, y: 100 },
        target: { x: 400, y: 100 },
        radius: 60,
        zoom: 2,
        color: '#007aff',
        stroke: 4,
      },
    ];
    const body = layerSvg(shapes, size).replace(/^<svg[^>]*>|<\/svg>$/g, '');
    expect(body.match(/<circle /g)).toHaveLength(2);
    expect(body).toContain('cx="400" cy="100" r="60" fill="none"');
    expect(body).toContain('cx="100" cy="100" r="30" fill="none"');
    // From the edge of the small ring to the edge of the disc.
    expect(body).toContain('d="M130 100L340 100"');
    expect(body).not.toMatch(/<rect/);
  });

  it('puts each line of text at its own baseline, so an empty line keeps its place', () => {
    const svg = layerSvg([{ kind: 'text', at: { x: 10, y: 100 }, text: 'one\n\nthree', color: '#000000', size: 20 }], size);
    const baselines = [...svg.matchAll(/<text x="10" y="([\d.]+)"/g)].map((match) => Number(match[1]));
    expect(baselines).toHaveLength(2);
    // Two line heights of 1.25 × 20 apart.
    expect(baselines[1]! - baselines[0]!).toBeCloseTo(50, 1);
    expect(baselines[0]).toBeGreaterThan(100);
    expect(baselines[0]).toBeLessThan(120);
  });
});

describe('arrowHead', () => {
  it('ends at the tip and never grows past the line', () => {
    const head = arrowHead({ x: 0, y: 0 }, { x: 100, y: 0 }, 4)!;
    // Three widths and eight pixels long, half as wide on each side.
    expect(head.left.x).toBeCloseTo(80);
    expect(Math.abs(head.left.y - head.right.y)).toBeCloseTo(20);
    const short = arrowHead({ x: 0, y: 0 }, { x: 6, y: 0 }, 4)!;
    expect(short.left.x).toBeCloseTo(0);
    expect(arrowHead({ x: 5, y: 5 }, { x: 5, y: 5 }, 4)).toBeNull();
  });
});

describe('hitTest', () => {
  const rect = (fill: boolean): Shape => ({
    kind: 'rect',
    rect: { x: 100, y: 100, width: 200, height: 100 },
    color: '#000000',
    stroke: 4,
    fill,
  });

  it('picks an outline only near its edge, and a filled shape anywhere inside', () => {
    const center = { x: 200, y: 150 };
    const edge = { x: 101, y: 150 };
    expect(hitTest(rect(false), edge, 3, estimateText)).toBe(true);
    expect(hitTest(rect(false), center, 3, estimateText)).toBe(false);
    expect(hitTest(rect(true), center, 3, estimateText)).toBe(true);
    expect(hitTest(rect(true), { x: 320, y: 150 }, 3, estimateText)).toBe(false);
  });

  it('reaches a line within half its width and the slack', () => {
    expect(hitTest(line, { x: 60, y: 14 }, 3, estimateText)).toBe(true);
    expect(hitTest(line, { x: 60, y: 16 }, 3, estimateText)).toBe(false);
    expect(hitTest(line, { x: 116, y: 10 }, 3, estimateText)).toBe(false);
  });

  it('picks an ellipse on its outline, not at its center', () => {
    const ellipse: Shape = {
      kind: 'ellipse',
      rect: { x: 100, y: 100, width: 200, height: 100 },
      color: '#000000',
      stroke: 4,
      fill: false,
    };
    expect(hitTest(ellipse, { x: 300, y: 150 }, 3, estimateText)).toBe(true);
    expect(hitTest(ellipse, { x: 200, y: 150 }, 3, estimateText)).toBe(false);
  });
});

describe('shapeFromDrag', () => {
  it('ignores drags too small to mean a shape', () => {
    expect(shapeFromDrag('arrow', { x: 0, y: 0 }, { x: 1, y: 1 }, style, size, false, 3)).toBeNull();
    expect(shapeFromDrag('rect', { x: 0, y: 0 }, { x: 100, y: 1 }, style, size, false, 3)).toBeNull();
  });

  it('snaps lines to 45° and boxes to squares with Shift', () => {
    const arrow = shapeFromDrag('arrow', { x: 0, y: 0 }, { x: 100, y: 10 }, style, size, true, 3);
    expect(arrow?.kind === 'arrow' && arrow.to.y).toBeCloseTo(0);
    const box = shapeFromDrag('ellipse', { x: 10, y: 10 }, { x: 60, y: 30 }, style, size, true, 3);
    expect(box?.kind === 'ellipse' && box.rect).toEqual({ x: 10, y: 10, width: 50, height: 50 });
  });

  it('gives a redaction the chosen mode and cells that grow with the image', () => {
    const redaction = shapeFromDrag('redact', { x: 0, y: 0 }, { x: 40, y: 20 }, { ...style, redactMode: 'blur' }, size, false, 3);
    expect(redaction).toEqual({ kind: 'redact', rect: { x: 0, y: 0, width: 40, height: 20 }, mode: 'blur', cell: 20 });
    expect(redactCell({ width: 6000, height: 4000 })).toBe(100);
    expect(redactCell({ width: 100, height: 50 })).toBe(10);
  });

  it('puts a clicked magnifier beside the spot it enlarges, with its disc inside the image', () => {
    const click = (x: number, y: number) => {
      const shape = shapeFromDrag('magnifier', { x, y }, { x, y }, style, size, false, 3);
      if (shape?.kind !== 'magnifier') throw new Error(`not a magnifier: ${JSON.stringify(shape)}`);
      return shape;
    };
    const inside = ({ target, radius }: { target: { x: number; y: number }; radius: number }) =>
      target.x - radius >= 0 && target.y - radius >= 0 && target.x + radius <= size.width && target.y + radius <= size.height;
    const middle = click(200, 400);
    expect(middle.source).toEqual({ x: 200, y: 400 });
    // Up and to the right when there is room.
    expect([middle.target.x > 200, middle.target.y < 400]).toEqual([true, true]);
    // Near the top, below instead; in a corner, the other way across.
    const top = click(200, 30);
    expect(top.target.y).toBeGreaterThan(30);
    const corner = click(1180, 30);
    expect([corner.target.x < 1180, corner.target.y > 30]).toEqual([true, true]);
    for (const shape of [middle, top, corner]) expect(inside(shape)).toBe(true);
  });
});

describe('dragHandle', () => {
  it('moves one corner against the opposite one, square with Shift', () => {
    const box: Shape = { kind: 'redact', rect: { x: 100, y: 100, width: 50, height: 50 }, mode: 'solid', cell: 8 };
    const moved = dragHandle(box, 'se', { x: 300, y: 160 }, false);
    expect(moved.kind === 'redact' && moved.rect).toEqual({ x: 100, y: 100, width: 200, height: 60 });
    // Past the opposite corner, the box turns over rather than going negative.
    const flipped = dragHandle(box, 'se', { x: 40, y: 60 }, false);
    expect(flipped.kind === 'redact' && flipped.rect).toEqual({ x: 40, y: 60, width: 60, height: 40 });
    // The longer side wins: 150 across from the opposite corner at (150, 150).
    const square = dragHandle(box, 'nw', { x: 0, y: 120 }, true);
    expect(square.kind === 'redact' && square.rect).toEqual({ x: 0, y: 0, width: 150, height: 150 });
  });
});

describe('restyle', () => {
  it('keeps a highlighter five times as wide as a pen, and reads back the width it was given', () => {
    const highlight: Shape = { kind: 'highlighter', points: [{ x: 0, y: 0 }], color: '#ffcc00', stroke: 1 };
    const wider = restyle(highlight, { width: 7 });
    expect(wider.kind === 'highlighter' && wider.stroke).toBe(strokeWidth(7) * 5);
    expect(lineWidthOf(wider)).toBe(7);
    expect(lineWidthOf(restyle(line, { width: 7 }))).toBe(7);
  });

  it('sizes a badge from the text size and reads it back, and sets a magnifier zoom', () => {
    const badge: Shape = { kind: 'badge', center: { x: 5, y: 5 }, number: 1, color: '#ff3b30', radius: 10 };
    const larger = restyle(badge, { textSize: 30 });
    expect(larger).toMatchObject({ radius: 22.5 });
    expect(textSizeOf(larger)).toBe(30);
    const lens: Shape = {
      kind: 'magnifier',
      source: { x: 1, y: 1 },
      target: { x: 50, y: 50 },
      radius: 20,
      zoom: 2,
      color: '#ffffff',
      stroke: 2,
    };
    expect(restyle(lens, { zoom: 3.5 })).toMatchObject({ zoom: 3.5, stroke: 2 });
  });
});

describe('lineWidths', () => {
  it('starts at 1 pixel on any image, while the rest grows with it', () => {
    expect(lineWidths({ width: 6000, height: 4000 })).toEqual({ min: 1, max: 200, step: 1, initial: 40 });
    expect(lineWidths({ width: 512, height: 512 })).toEqual({ min: 1, max: 20, step: 1, initial: 4 });
    expect(restyle(line, { width: 1 })).toMatchObject({ stroke: 1 });
  });
});

describe('AnnotateTool', () => {
  it('undoes and redoes the drawing, a drag as one step', () => {
    const tool = new AnnotateTool(image(1200, 800));
    tool.add(line);
    tool.begin();
    for (const x of [20, 30, 40]) tool.set(0, { ...line, from: { x, y: 10 } });
    tool.end();
    expect(tool.shapes[0]).toMatchObject({ from: { x: 40, y: 10 } });
    tool.undo();
    expect(tool.shapes[0]).toEqual(line);
    tool.undo();
    expect(tool.shapes).toEqual([]);
    expect(tool.canUndo).toBe(false);
    tool.redo();
    tool.redo();
    expect(tool.shapes[0]).toMatchObject({ from: { x: 40, y: 10 } });
    expect(tool.canRedo).toBe(false);
  });

  it('restyles the selected shape, and takes the keys it uses', () => {
    const tool = new AnnotateTool(image(1200, 800));
    tool.add(line);
    tool.setStyle({ color: '#34c759' });
    expect(tool.shapes[0]).toMatchObject({ color: '#34c759' });
    expect(tool.key('Escape')).toBe(true);
    expect(tool.selected).toBeNull();
    // Nothing selected: Escape is the app's, which cancels the tool.
    expect(tool.key('Escape')).toBe(false);
    expect(tool.key('X')).toBe(true);
    expect(tool.kind).toBe('redact');
    tool.selected = 0;
    expect(tool.key('Delete')).toBe(true);
    expect(tool.shapes).toEqual([]);
    expect(tool.key('Mod+X')).toBe(false);
  });

  it('undoes a whole color pick at once, and a pick after another change separately', () => {
    const tool = new AnnotateTool(image(1200, 800));
    tool.add(line);
    for (const color of ['#101010', '#202020', '#303030']) tool.setStyle({ color }, true);
    expect(tool.shapes[0]).toMatchObject({ color: '#303030' });
    tool.setStyle({ width: 8 });
    tool.setStyle({ color: '#404040' }, true);
    tool.undo();
    expect(tool.shapes[0]).toMatchObject({ color: '#303030' });
    tool.undo();
    tool.undo();
    expect(tool.shapes[0]).toEqual(line);
    expect(tool.canUndo).toBe(true);
  });

  it('applies everything drawn as one step, with the SVG of it', () => {
    const tool = new AnnotateTool(image(1200, 800));
    expect(tool.op).toBeNull();
    expect(tool.changed).toBe(false);
    tool.add(line);
    expect(tool.op).toEqual({ kind: 'annotate', shapes: [line], svg: layerSvg([line], size) });
    expect(tool.changed).toBe(true);
  });

  it('opens again on the annotation the document ends with', () => {
    const annotate: EditOp = { kind: 'annotate', shapes: [line], svg: layerSvg([line], size) };
    const turn: EditOp = { kind: 'rotate90', turns: 1 };
    expect(trailingAnnotation([turn, annotate])).toEqual([line]);
    expect(trailingAnnotation([annotate, turn])).toBeNull();
    const tool = new AnnotateTool(image(1200, 800), trailingAnnotation([annotate]));
    expect([tool.reopened, tool.shapes]).toEqual([1, [line]]);
    // Applied unchanged, it goes back as it was; it counts as a change because it was taken back.
    expect(tool.changed).toBe(true);
  });
});
