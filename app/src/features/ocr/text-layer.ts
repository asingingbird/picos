/**
 * The text layer OCR draws over the image (DESIGN.md §6.9): where each line's
 * invisible, selectable text goes, its outline on screen, the order lines are
 * drawn in, and what a selection copies.
 */
import type { OcrDocument, OcrLine } from '../../lib/ipc/api';

export interface Point {
  x: number;
  y: number;
}

/** How far an outline stands off its line's box, in CSS pixels (as buddy draws it). */
export const OUTLINE_INFLATE = 3;
/**
 * How much looser than its line's box an outline may be, as a share of the
 * line's height: across it (above and below), where neighbouring lines
 * leave room, and at its ends. The box hugs big text so closely that its ink
 * can touch it; loosened in image pixels, the outline keeps off the text at
 * every zoom.
 */
export const OUTLINE_LOOSEN = 0.15;
export const OUTLINE_LOOSEN_ENDS = 0.1;
/** The radius of an outline's corners, in CSS pixels. */
export const OUTLINE_RADIUS = 4;
/** How long the outlines take to come in, top to bottom, once OCR is done. */
export const OUTLINE_STAGGER_MS = 600;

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

/** Selected or extracted lines belonging to one block (`-1` for a line in no block). */
export interface TextGroup {
  block: number;
  lines: string[];
}

/**
 * What a selection copies: `pieces[i]` is the selected part of `order[i]`'s
 * text, or null when none of it is selected. Pieces of one block go
 * together, so the copy can join them as a paragraph; a line in no block
 * stands alone.
 */
export function groupPieces(order: readonly Drawn[], pieces: readonly (string | null)[]): TextGroup[] {
  const groups: TextGroup[] = [];
  let last: number | null = null;
  order.forEach((drawn, index) => {
    const piece = pieces[index];
    if (piece === null || piece === undefined || piece === '') return;
    if (drawn.block >= 0 && drawn.block === last) groups[groups.length - 1]!.lines.push(piece);
    else groups.push({ block: drawn.block, lines: [piece] });
    last = drawn.block;
  });
  return groups;
}

/** The texts of every block's lines, for Show Text and Copy All. */
export function allText(doc: OcrDocument): TextGroup[] {
  const order = drawOrder(doc);
  return groupPieces(
    order,
    order.map((drawn) => doc.lines[drawn.line]!.text),
  );
}

const TRAILING_SOFT_HYPHEN = /\p{L}\s*[-\u00ad]$/u;
const LEADING_LOWERCASE = /^\p{Ll}/u;
const HYPHEN_SUFFIX = /[-\u00ad]\s*$/;

/**
 * Whether a wrap beside code point `c` joins without a space (ported from
 * buddy's `ocr_line_join.dart`): Han and Kana, CJK punctuation, and full-width
 * forms. Hangul is written with spaces between words, so its wraps take one.
 */
function setTight(c: number): boolean {
  return (
    (c >= 0x3400 && c <= 0x9fff) ||
    (c >= 0x3040 && c <= 0x30ff) ||
    (c >= 0x3000 && c <= 0x303f) ||
    (c >= 0xff00 && c <= 0xffef)
  );
}

function lastCodePoint(text: string): number | undefined {
  const last = Array.from(text).at(-1);
  return last?.codePointAt(0);
}

function needsSpace(left: string, right: string): boolean {
  const a = lastCodePoint(left);
  const b = right.codePointAt(0);
  if (a === undefined || b === undefined) return false;
  return !setTight(a) && !setTight(b);
}

/**
 * Joins one block's wrapped lines back into a paragraph, undoing soft
 * hyphenation and omitting the space Chinese and Japanese never had.
 */
export function joinLines(lines: readonly string[]): string {
  let result = '';
  for (const raw of lines) {
    const next = raw.trim();
    if (next === '') continue;
    if (result === '') {
      result = next;
    } else if (TRAILING_SOFT_HYPHEN.test(result) && LEADING_LOWERCASE.test(next)) {
      result = result.replace(HYPHEN_SUFFIX, '') + next;
    } else if (needsSpace(result, next)) {
      result = `${result} ${next}`;
    } else {
      result += next;
    }
  }
  return result.trim();
}

/**
 * Whether a block whose lines have `boxes` keeps them on separate lines rather
 * than joining them into one paragraph (ported from buddy's `ocrKeepsLines`):
 * at least three lines, more than half shorter than 70 % of the longest, as in
 * a menu, sidebar, or poster broken by hand. A paragraph's wrapped lines are
 * mostly full, only its last one short.
 */
export function keepsLines(boxes: readonly LineBox[]): boolean {
  if (boxes.length < 3) return false;
  let longest = 0;
  for (const box of boxes) {
    if (box.length > longest) longest = box.length;
  }
  if (longest <= 0) return false;
  let short = 0;
  for (const box of boxes) {
    if (box.length < 0.7 * longest) short++;
  }
  return short * 2 > boxes.length;
}

/** Indices of blocks in `doc` that keep separate lines (`keepsLines`). */
export function keptLineBlocks(doc: OcrDocument, boxes: readonly LineBox[] = doc.lines.map(lineBox)): Set<number> {
  const kept = new Set<number>();
  doc.blocks.forEach((block, index) => {
    const blockBoxes: LineBox[] = [];
    for (const line of block.lines) {
      const box = boxes[line];
      if (box) blockBoxes.push(box);
    }
    if (keepsLines(blockBoxes)) kept.add(index);
  });
  return kept;
}

/** One block formatted as either separate lines or a joined paragraph. */
export function blockText(lines: readonly string[], keepLines = false): string {
  if (keepLines) {
    return lines
      .map((line) => line.trim())
      .filter((line) => line !== '')
      .join('\n');
  }
  return joinLines(lines);
}

/**
 * Formatted OCR text: each block joined as a paragraph (or kept line by line
 * when its index is in `kept`), with a blank line between blocks.
 */
export function copiedText(groups: readonly TextGroup[], kept?: ReadonlySet<number>): string {
  return groups
    .map((group) => blockText(group.lines, group.block >= 0 && (kept?.has(group.block) ?? false)))
    .filter((block) => block !== '')
    .join('\n\n');
}

/** The whole document formatted by paragraph, as Show Text and Copy All show it. */
export function documentText(doc: OcrDocument): string {
  return copiedText(allText(doc), keptLineBlocks(doc));
}

/** The upright box around `points`; null when there are none. */
export function bounds(points: readonly Point[]): { x: number; y: number; width: number; height: number } | null {
  if (points.length === 0) return null;
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const { x, y } of points) {
    left = Math.min(left, x);
    top = Math.min(top, y);
    right = Math.max(right, x);
    bottom = Math.max(bottom, y);
  }
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/**
 * A line's corners (in the order it reads) pushed out along and across it,
 * `inflate` on every side, so its outline stands off the text along its
 * slant; null for a box with no length or height.
 */
export function outlineCorners(corners: readonly Point[], inflate: number): Point[] | null {
  return standOff(corners, { ends: inflate, above: inflate, below: inflate });
}

/** {@link outlineCorners} with its own amount at the ends, above, and below the line as it reads. */
export function standOff(
  corners: readonly Point[],
  by: { ends: number; above: number; below: number },
): Point[] | null {
  const [p0, p1, p2, p3] = corners;
  if (!p0 || !p1 || !p2 || !p3) return null;
  const along = { x: p1.x - p0.x, y: p1.y - p0.y };
  const across = { x: p3.x - p0.x, y: p3.y - p0.y };
  const la = Math.hypot(along.x, along.y);
  const lc = Math.hypot(across.x, across.y);
  if (la < 1e-6 || lc < 1e-6) return null;
  const u = { x: along.x / la, y: along.y / la };
  const v = { x: across.x / lc, y: across.y / lc };
  const at = (p: Point, a: number, b: number): Point => ({ x: p.x + u.x * a + v.x * b, y: p.y + u.y * a + v.y * b });
  return [
    at(p0, -by.ends, -by.above),
    at(p1, by.ends, -by.above),
    at(p2, by.ends, by.below),
    at(p3, -by.ends, by.below),
  ];
}

/**
 * The free space above and below each line as it reads, in image pixels:
 * to the nearest line stacked over or under it (lying beside it along its
 * length). Infinity where none is; lines that overlap it are not counted.
 */
export function freeSpace(lines: readonly OcrLine[]): { above: number; below: number }[] {
  const frames = lines.map(({ corners: [c0, c1, , c3] }) => {
    const along = { x: c1[0] - c0[0], y: c1[1] - c0[1] };
    const across = { x: c3[0] - c0[0], y: c3[1] - c0[1] };
    const length = Math.hypot(along.x, along.y);
    const height = Math.hypot(across.x, across.y);
    if (length < 1e-6 || height < 1e-6) return null;
    return {
      origin: { x: c0[0], y: c0[1] },
      u: { x: along.x / length, y: along.y / length },
      v: { x: across.x / height, y: across.y / height },
      length,
      height,
    };
  });
  return frames.map((frame, i) => {
    const room = { above: Infinity, below: Infinity };
    if (!frame) return room;
    lines.forEach((other, j) => {
      if (i === j) return;
      // The other line's corners in this line's frame: s along it, t across.
      const s: number[] = [];
      const t: number[] = [];
      for (const [x, y] of other.corners) {
        const [dx, dy] = [x - frame.origin.x, y - frame.origin.y];
        s.push(dx * frame.u.x + dy * frame.u.y);
        t.push(dx * frame.v.x + dy * frame.v.y);
      }
      if (Math.max(...s) <= 0 || Math.min(...s) >= frame.length) return;
      const [top, bottom] = [Math.min(...t), Math.max(...t)];
      if (bottom <= 0) room.above = Math.min(room.above, -bottom);
      else if (top >= frame.height) room.below = Math.min(room.below, top - frame.height);
    });
    return room;
  });
}

/**
 * SVG path data for the quadrilateral `q` with its corners rounded by
 * `radius` (less where a side is too short for it), in either winding: a
 * mirrored view reverses it.
 */
export function roundedPath(q: readonly Point[], radius: number): string {
  const side = (a: Point, b: Point) => Math.hypot(b.x - a.x, b.y - a.y);
  const shortest = Math.min(...q.map((point, i) => side(point, q[(i + 1) % q.length]!)));
  const r = Math.max(0, Math.min(radius, shortest / 2));
  const [a, b, c] = q as [Point, Point, Point];
  // With y pointing down, a positive cross product turns clockwise on screen.
  const sweep = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) > 0 ? 1 : 0;
  const toward = (from: Point, to: Point): Point => {
    const length = side(from, to);
    return { x: from.x + ((to.x - from.x) / length) * r, y: from.y + ((to.y - from.y) / length) * r };
  };
  const fixed = (point: Point) => `${point.x.toFixed(2)} ${point.y.toFixed(2)}`;
  let path = '';
  q.forEach((corner, i) => {
    const start = toward(corner, q[(i + q.length - 1) % q.length]!);
    const end = toward(corner, q[(i + 1) % q.length]!);
    path += `${i === 0 ? 'M' : 'L'}${fixed(start)}A${r.toFixed(2)} ${r.toFixed(2)} 0 0 ${sweep} ${fixed(end)}`;
  });
  return `${path}Z`;
}

/**
 * When a line's outline starts to come in after OCR is done: lines nearer
 * the top first, over `OUTLINE_STAGGER_MS`.
 */
export function revealDelay(line: OcrLine, height: number): number {
  const top = Math.min(...line.corners.map(([, y]) => y));
  return height > 0 ? OUTLINE_STAGGER_MS * Math.min(Math.max(top / height, 0), 1) : 0;
}
