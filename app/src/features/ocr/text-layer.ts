/**
 * The text layer OCR draws over the image (DESIGN.md §6.9): where each line's
 * invisible, selectable text goes, the order lines are drawn in, and what a
 * selection copies.
 */
import type { OcrDocument, OcrLine } from '../../lib/ipc/api';

/** A line's text box, in image pixels: its top-left corner as it reads, its size, and its turn. */
export interface LineBox {
  x: number;
  y: number;
  length: number;
  height: number;
  /** Clockwise, from the line's first corner to its second. */
  degrees: number;
}

export function lineBox(line: OcrLine): LineBox {
  const [[x0, y0], [x1, y1], , [x3, y3]] = line.corners;
  return {
    x: x0,
    y: y0,
    length: Math.hypot(x1 - x0, y1 - y0),
    height: Math.hypot(x3 - x0, y3 - y0),
    degrees: (Math.atan2(y1 - y0, x1 - x0) * 180) / Math.PI,
  };
}

/** A line as the layer draws it, with the block it belongs to (-1 for none). */
export interface Drawn {
  line: number;
  block: number;
}

/**
 * Every line once, block by block in reading order, then any line no block
 * holds. Drawn in this order, a drag across lines selects them as they read.
 */
export function drawOrder(doc: OcrDocument): Drawn[] {
  const seen = new Set<number>();
  const order: Drawn[] = [];
  doc.blocks.forEach((block, index) => {
    for (const line of block.lines) {
      if (line < 0 || line >= doc.lines.length || seen.has(line)) continue;
      seen.add(line);
      order.push({ line, block: index });
    }
  });
  doc.lines.forEach((_, line) => {
    if (!seen.has(line)) order.push({ line, block: -1 });
  });
  return order;
}

/**
 * What a selection copies: `pieces[i]` is the selected part of `order[i]`'s
 * text, or null when none of it is selected. Pieces of one block go
 * together, so the copy can join them as running text; a line in no block
 * stands alone.
 */
export function groupPieces(order: readonly Drawn[], pieces: readonly (string | null)[]): string[][] {
  const groups: string[][] = [];
  let last: number | null = null;
  order.forEach((drawn, index) => {
    const piece = pieces[index];
    if (piece === null || piece === undefined || piece === '') return;
    if (drawn.block >= 0 && drawn.block === last) groups[groups.length - 1]!.push(piece);
    else groups.push([piece]);
    last = drawn.block;
  });
  return groups;
}

/** The texts of every block's lines, for Copy All. */
export function allText(doc: OcrDocument): string[][] {
  const order = drawOrder(doc);
  return groupPieces(
    order,
    order.map((drawn) => doc.lines[drawn.line]!.text),
  );
}

/**
 * Copied text: a line break between lines, a blank line between blocks.
 * Lines are never joined into running text, which would run a block's
 * separate lines (a list, a table row) together.
 */
export function copiedText(groups: readonly (readonly string[])[]): string {
  return groups
    .map((lines) => lines.map((line) => line.trim()).filter((line) => line !== '').join('\n'))
    .filter((block) => block !== '')
    .join('\n\n');
}

/** The box around a block's lines, in image pixels. */
export function blockBounds(doc: OcrDocument, block: number): { x: number; y: number; width: number; height: number } {
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const index of doc.blocks[block]?.lines ?? []) {
    for (const [x, y] of doc.lines[index]?.corners ?? []) {
      left = Math.min(left, x);
      top = Math.min(top, y);
      right = Math.max(right, x);
      bottom = Math.max(bottom, y);
    }
  }
  if (left > right) return { x: 0, y: 0, width: 0, height: 0 };
  return { x: left, y: top, width: right - left, height: bottom - top };
}
