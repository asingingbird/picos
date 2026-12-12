/**
 * The annotate tool's drawing (DESIGN.md §6.4): shapes in pixels of the
 * image they are drawn on, the SVG that both the webview and Rust
 * (`picos_core::annotate`, with `resvg`) render, and the geometry the tool
 * edits shapes with.
 */
import type { Point, Rect, RedactMode, Shape } from '../../lib/ipc/api';
import type { Size } from './crop';

export type ShapeKind = Shape['kind'];

/** Shapes Rust draws into the pixels itself; the SVG leaves them (or, for a magnifier, its disc) out. */
export const isEffect = (shape: Shape): shape is Extract<Shape, { kind: 'redact' | 'magnifier' }> =>
  shape.kind === 'redact' || shape.kind === 'magnifier';

/** The palette, Apple's system colors, then black and white. */
export const COLORS = ['#ff3b30', '#ff9500', '#ffcc00', '#34c759', '#007aff', '#af52de', '#000000', '#ffffff'] as const;

/**
 * A drawing unit that grows with the image, so the same line width looks
 * alike on a screenshot and on a 24 MP photo: one pixel up to 600 pixels
 * on the long side.
 */
export function unit(size: Size): number {
  return Math.max(1, Math.max(size.width, size.height) / 600);
}

/** A slider's range and step, and where the tool starts. */
export interface Range {
  min: number;
  max: number;
  step: number;
  initial: number;
}

/**
 * Line widths in the image's pixels: from 1 pixel to 20 units (at least
 * 20 pixels), starting at 4 units, so a new line looks alike on a
 * screenshot and on a photo.
 */
export function lineWidths(size: Size): Range {
  const scale = unit(size);
  return { min: 1, max: Math.max(20, Math.round(20 * scale)), step: 1, initial: Math.round(4 * scale) };
}

/** Text sizes in the image's pixels: from 6 pixels to 100 units (at least 100 pixels), starting at 20 units. */
export function textSizes(size: Size): Range {
  const scale = unit(size);
  return { min: 6, max: Math.max(100, Math.round(100 * scale)), step: 1, initial: Math.round(20 * scale) };
}

/** How many times a magnifier enlarges, within the 1 to 16 Rust takes (`picos_core::annotate::ZOOMS`). */
export const MAGNIFIER_ZOOMS: Range = { min: 1.5, max: 8, step: 0.1, initial: 2 };

/** The highlighter's width as a multiple of the pen's. */
const HIGHLIGHTER_WIDTH = 5;
/** The highlighter's opacity. */
export const HIGHLIGHTER_OPACITY = 0.4;
/** A badge's radius as a multiple of its text size. */
const BADGE_RADIUS = 0.75;
/** A new magnifier's disc radius in units. */
const MAGNIFIER_UNITS = 60;
/** Redaction cells in units, within what Rust accepts. */
const CELL_UNITS = 10;
export const MIN_CELL = 4;
export const MAX_CELL = 1024;

/** A stroke in image pixels for a line `width` pixels wide: five times that for a highlighter. */
export const strokeWidth = (width: number, kind: ShapeKind = 'pen'): number =>
  width * (kind === 'highlighter' ? HIGHLIGHTER_WIDTH : 1);

/** The line width a shape's stroke was drawn with, in whole pixels; none for a shape without one. */
export function lineWidthOf(shape: Shape): number | null {
  if (!('stroke' in shape)) return null;
  return Math.max(1, Math.round(shape.stroke / (shape.kind === 'highlighter' ? HIGHLIGHTER_WIDTH : 1)));
}

export const badgeRadius = (textSize: number): number => round(textSize * BADGE_RADIUS);

/** The text size a text or badge was drawn at, in whole pixels; none for other shapes. */
export function textSizeOf(shape: Shape): number | null {
  if (shape.kind === 'text') return Math.round(shape.size);
  if (shape.kind === 'badge') return Math.round(shape.radius / BADGE_RADIUS);
  return null;
}

export const magnifierRadius = (size: Size): number => round(MAGNIFIER_UNITS * unit(size));
export const redactCell = (size: Size): number =>
  Math.min(MAX_CELL, Math.max(MIN_CELL, Math.round(CELL_UNITS * unit(size))));

/** The font the webview and Rust both have as "Inter" (the bundled SemiBold), then system fonts for other scripts. */
export const FONT_FAMILY = "Inter, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";
export const FONT_WEIGHT = 600;
/** Lines of text, as multiples of the font size. */
export const LINE_HEIGHT = 1.25;
/** Inter 4.1 SemiBold, in font units: its ascender, descender, and cap height (hhea, typo, and win agree). */
const UNITS_PER_EM = 2048;
const ASCENDER = 1984;
const DESCENDER = 494;
const CAP_HEIGHT = 1490;
/**
 * From the top of a line to its baseline, as a multiple of the font size:
 * where CSS puts it in the text box the tool types into (half the leading,
 * then the ascender), so text stays in place when typing ends.
 */
const BASELINE = (LINE_HEIGHT - (ASCENDER + DESCENDER) / UNITS_PER_EM) / 2 + ASCENDER / UNITS_PER_EM;
/** From a badge's center to its number's baseline, as a multiple of the font size: half the cap height. */
const BADGE_BASELINE = CAP_HEIGHT / UNITS_PER_EM / 2;
const BADGE_TEXT = 1.1;

/** Two decimals are far below what anyone sees, and keep the SVG short. */
const round = (value: number) => Math.round(value * 100) / 100;
const num = (value: number) => String(round(value) || 0);
const pt = ({ x, y }: Point) => `${num(x)} ${num(y)}`;

function escapeXml(text: string): string {
  return text.replace(/[&<>"']/g, (char) => `&#${char.charCodeAt(0)};`);
}

const strokeAttrs = (color: string, stroke: number) =>
  `fill="none" stroke="${color}" stroke-width="${num(stroke)}" stroke-linecap="round" stroke-linejoin="round"`;

/** The SVG of the shapes the size of the image, as `Op::Annotate` carries it. */
export function layerSvg(shapes: readonly Shape[], size: Size): string {
  const { width, height } = size;
  const body = shapes.map(shapeSvg).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">${body}</svg>`;
}

export function shapeSvg(shape: Shape): string {
  switch (shape.kind) {
    case 'line':
      return `<path d="M${pt(shape.from)}L${pt(shape.to)}" ${strokeAttrs(shape.color, shape.stroke)}/>`;
    case 'arrow':
      return arrowSvg(shape.from, shape.to, shape.color, shape.stroke);
    case 'rect': {
      const { x, y, width, height } = shape.rect;
      const box = `x="${num(x)}" y="${num(y)}" width="${num(width)}" height="${num(height)}"`;
      return shape.fill
        ? `<rect ${box} fill="${shape.color}"/>`
        : `<rect ${box} ${strokeAttrs(shape.color, shape.stroke)}/>`;
    }
    case 'ellipse': {
      const { x, y, width, height } = shape.rect;
      const box = `cx="${num(x + width / 2)}" cy="${num(y + height / 2)}" rx="${num(width / 2)}" ry="${num(height / 2)}"`;
      return shape.fill
        ? `<ellipse ${box} fill="${shape.color}"/>`
        : `<ellipse ${box} ${strokeAttrs(shape.color, shape.stroke)}/>`;
    }
    case 'pen':
      return pathSvg(shape.points, shape.color, shape.stroke, 1);
    case 'highlighter':
      return pathSvg(shape.points, shape.color, shape.stroke, HIGHLIGHTER_OPACITY);
    case 'text':
      return textSvg(shape);
    case 'badge': {
      const { center, radius } = shape;
      const size = radius * BADGE_TEXT;
      return (
        `<circle cx="${num(center.x)}" cy="${num(center.y)}" r="${num(radius)}" fill="${shape.color}"/>` +
        `<text x="${num(center.x)}" y="${num(center.y + size * BADGE_BASELINE)}" text-anchor="middle" ` +
        `${fontAttrs(size)} fill="#ffffff">${shape.number}</text>`
      );
    }
    case 'magnifier':
      return magnifierSvg(shape);
    case 'redact':
      return '';
  }
}

/** CSS/SVG font-family list starting with a chosen custom family, falling back to Inter and CJK fonts. */
export function fontFamilyFor(font?: string): string {
  const name = font?.trim();
  if (!name || name.toLowerCase() === 'inter') return FONT_FAMILY;
  const safe = name.replace(/['"\\]/g, '');
  return `'${safe}', ${FONT_FAMILY}`;
}

const fontAttrs = (size: number, font?: string, italic = false) =>
  `font-family="${escapeXml(fontFamilyFor(font))}" font-weight="${FONT_WEIGHT}"` +
  (italic ? ' font-style="italic"' : '') +
  ` font-size="${num(size)}"`;

/** Each line is its own `<text>`, at its own baseline, so empty lines keep their place in both renderers. */
function textSvg(shape: Extract<Shape, { kind: 'text' }>): string {
  const { at, size, color, font, italic } = shape;
  return shape.text
    .split('\n')
    .map((line, index) =>
      line
        ? `<text x="${num(at.x)}" y="${num(at.y + (index * LINE_HEIGHT + BASELINE) * size)}" ` +
          `xml:space="preserve" ${fontAttrs(size, font, Boolean(italic))} fill="${color}">${escapeXml(line)}</text>`
        : '',
    )
    .join('');
}

/** A freehand path smoothed through the midpoints of its points; a single point is a dot. */
function pathSvg(points: readonly Point[], color: string, stroke: number, opacity: number): string {
  const alpha = opacity < 1 ? ` opacity="${opacity}"` : '';
  const [first] = points;
  if (!first) return '';
  if (points.length === 1) {
    return `<circle cx="${num(first.x)}" cy="${num(first.y)}" r="${num(stroke / 2)}" fill="${color}"${alpha}/>`;
  }
  let d = `M${pt(first)}`;
  for (let index = 1; index < points.length - 1; index++) {
    const [point, next] = [points[index]!, points[index + 1]!];
    d += `Q${pt(point)} ${pt(midpoint(point, next))}`;
  }
  d += `L${pt(points[points.length - 1]!)}`;
  return `<path d="${d}" ${strokeAttrs(color, stroke)}${alpha}/>`;
}

/** The arrow's head: its tip at `to`, as long as three line widths and eight pixels more, and half as wide. */
export function arrowHead(from: Point, to: Point, stroke: number): { left: Point; right: Point; shaftEnd: Point } | null {
  const length = distance(from, to);
  if (length < 1e-6) return null;
  const [ux, uy] = [(to.x - from.x) / length, (to.y - from.y) / length];
  const head = Math.min(length, stroke * 3 + 8);
  const half = head / 2;
  const base = { x: to.x - ux * head, y: to.y - uy * head };
  return {
    left: { x: base.x - uy * half, y: base.y + ux * half },
    right: { x: base.x + uy * half, y: base.y - ux * half },
    // Into the head, so the line's round end hides under it.
    shaftEnd: { x: to.x - ux * head * 0.7, y: to.y - uy * head * 0.7 },
  };
}

function arrowSvg(from: Point, to: Point, color: string, stroke: number): string {
  const head = arrowHead(from, to, stroke);
  if (!head) return '';
  return (
    `<path d="M${pt(from)}L${pt(head.shaftEnd)}" ${strokeAttrs(color, stroke)}/>` +
    `<path d="M${pt(to)}L${pt(head.left)}L${pt(head.right)}Z" fill="${color}" stroke="${color}" ` +
    `stroke-width="${num(stroke / 2)}" stroke-linejoin="round"/>`
  );
}

/** The rings around the disc and around the area it enlarges, and the line between them; Rust fills the disc. */
function magnifierSvg(shape: Extract<Shape, { kind: 'magnifier' }>): string {
  const { source, target, radius, zoom, color, stroke } = shape;
  const inner = radius / zoom;
  const ring = (center: Point, r: number) =>
    `<circle cx="${num(center.x)}" cy="${num(center.y)}" r="${num(r)}" ${strokeAttrs(color, stroke)}/>`;
  let svg = ring(source, inner) + ring(target, radius);
  const gap = distance(source, target);
  if (gap > radius + inner) {
    const [ux, uy] = [(target.x - source.x) / gap, (target.y - source.y) / gap];
    const start = { x: source.x + ux * inner, y: source.y + uy * inner };
    const end = { x: target.x - ux * radius, y: target.y - uy * radius };
    svg += `<path d="M${pt(start)}L${pt(end)}" ${strokeAttrs(color, stroke)}/>`;
  }
  return svg;
}

export function distance(a: Point, b: Point): number {
  return Math.hypot(a.x - b.x, a.y - b.y);
}

function midpoint(a: Point, b: Point): Point {
  return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
}

/** The rectangle two corners span. */
export function rectBetween(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(b.x - a.x), height: Math.abs(b.y - a.y) };
}

/** `to`, moved so the line from `from` points along a multiple of 45°. */
export function snapAngle(from: Point, to: Point): Point {
  const length = distance(from, to);
  const step = Math.PI / 4;
  const angle = Math.round(Math.atan2(to.y - from.y, to.x - from.x) / step) * step;
  return { x: from.x + Math.cos(angle) * length, y: from.y + Math.sin(angle) * length };
}

/** `to`, moved so the rectangle from `from` is a square as large as the longer side. */
export function snapSquare(from: Point, to: Point): Point {
  const side = Math.max(Math.abs(to.x - from.x), Math.abs(to.y - from.y));
  return { x: from.x + Math.sign(to.x - from.x || 1) * side, y: from.y + Math.sign(to.y - from.y || 1) * side };
}

/** How wide a line of text is at `size`, in the same units. */
export type MeasureText = (line: string, size: number) => number;

/** A width that is close enough where no font can be measured (tests). */
export const estimateText: MeasureText = (line, size) => line.length * size * 0.6;

/** The box a text shape takes. */
export function textRect(shape: Extract<Shape, { kind: 'text' }>, measure: MeasureText): Rect {
  const lines = shape.text.split('\n');
  const width = Math.max(shape.size * 0.5, ...lines.map((line) => measure(line, shape.size)));
  return { x: shape.at.x, y: shape.at.y, width, height: lines.length * LINE_HEIGHT * shape.size };
}

/** The smallest rectangle holding everything `shape` draws. */
export function bounds(shape: Shape, measure: MeasureText): Rect {
  switch (shape.kind) {
    case 'line':
    case 'arrow':
      return grow(rectBetween(shape.from, shape.to), shape.stroke / 2);
    case 'rect':
    case 'ellipse':
      return grow(shape.rect, shape.fill ? 0 : shape.stroke / 2);
    case 'redact':
      return shape.rect;
    case 'pen':
    case 'highlighter': {
      const xs = shape.points.map((point) => point.x);
      const ys = shape.points.map((point) => point.y);
      const corner = { x: Math.min(...xs), y: Math.min(...ys) };
      return grow(rectBetween(corner, { x: Math.max(...xs), y: Math.max(...ys) }), shape.stroke / 2);
    }
    case 'text':
      return textRect(shape, measure);
    case 'badge':
      return grow({ ...shape.center, width: 0, height: 0 }, shape.radius);
    case 'magnifier': {
      const outer = grow({ ...shape.target, width: 0, height: 0 }, shape.radius + shape.stroke / 2);
      const inner = grow({ ...shape.source, width: 0, height: 0 }, shape.radius / shape.zoom + shape.stroke / 2);
      return union(outer, inner);
    }
  }
}

function grow(rect: Rect, by: number): Rect {
  return { x: rect.x - by, y: rect.y - by, width: rect.width + 2 * by, height: rect.height + 2 * by };
}

function union(a: Rect, b: Rect): Rect {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, width: Math.max(a.x + a.width, b.x + b.width) - x, height: Math.max(a.y + a.height, b.y + b.height) - y };
}

const inside = (rect: Rect, { x, y }: Point, slack = 0) =>
  x >= rect.x - slack && x <= rect.x + rect.width + slack && y >= rect.y - slack && y <= rect.y + rect.height + slack;

function segmentDistance(point: Point, a: Point, b: Point): number {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const lengthSquared = dx * dx + dy * dy;
  const t = lengthSquared === 0 ? 0 : Math.max(0, Math.min(1, ((point.x - a.x) * dx + (point.y - a.y) * dy) / lengthSquared));
  return distance(point, { x: a.x + t * dx, y: a.y + t * dy });
}

/** Whether `point` is on `shape`, within `slack` pixels of what it draws. */
export function hitTest(shape: Shape, point: Point, slack: number, measure: MeasureText): boolean {
  switch (shape.kind) {
    case 'line':
    case 'arrow':
      return segmentDistance(point, shape.from, shape.to) <= shape.stroke / 2 + slack;
    case 'pen':
    case 'highlighter': {
      const { points } = shape;
      if (points.length === 1) return distance(point, points[0]!) <= shape.stroke / 2 + slack;
      return points.some((start, index) => {
        const end = points[index + 1];
        return end !== undefined && segmentDistance(point, start, end) <= shape.stroke / 2 + slack;
      });
    }
    case 'rect':
    case 'redact': {
      const filled = shape.kind === 'redact' || shape.fill;
      if (filled) return inside(shape.rect, point, slack);
      const edge = shape.stroke / 2 + slack;
      const { x, y, width, height } = shape.rect;
      const nearEdge =
        Math.min(Math.abs(point.x - x), Math.abs(point.x - x - width)) <= edge ||
        Math.min(Math.abs(point.y - y), Math.abs(point.y - y - height)) <= edge;
      return inside(shape.rect, point, edge) && nearEdge;
    }
    case 'ellipse': {
      const { x, y, width, height } = shape.rect;
      const [rx, ry] = [width / 2, height / 2];
      if (rx <= 0 || ry <= 0) return false;
      // Distance along the ray from the center, scaled to the ellipse: 1 on its outline.
      const [nx, ny] = [(point.x - x - rx) / rx, (point.y - y - ry) / ry];
      const reach = Math.hypot(nx, ny);
      if (shape.fill) return reach <= 1 + slack / Math.min(rx, ry);
      return Math.abs(reach - 1) * Math.min(rx, ry) <= shape.stroke / 2 + slack;
    }
    case 'text':
      return inside(textRect(shape, measure), point, slack);
    case 'badge':
      return distance(point, shape.center) <= shape.radius + slack;
    case 'magnifier':
      return (
        distance(point, shape.target) <= shape.radius + slack ||
        distance(point, shape.source) <= shape.radius / shape.zoom + slack
      );
  }
}

const shift = ({ x, y }: Point, dx: number, dy: number): Point => ({ x: x + dx, y: y + dy });

/** `shape` moved by `dx`, `dy`. */
export function translate(shape: Shape, dx: number, dy: number): Shape {
  switch (shape.kind) {
    case 'line':
    case 'arrow':
      return { ...shape, from: shift(shape.from, dx, dy), to: shift(shape.to, dx, dy) };
    case 'rect':
    case 'ellipse':
    case 'redact':
      return { ...shape, rect: { ...shape.rect, x: shape.rect.x + dx, y: shape.rect.y + dy } };
    case 'pen':
    case 'highlighter':
      return { ...shape, points: shape.points.map((point) => shift(point, dx, dy)) };
    case 'text':
      return { ...shape, at: shift(shape.at, dx, dy) };
    case 'badge':
      return { ...shape, center: shift(shape.center, dx, dy) };
    case 'magnifier':
      return { ...shape, source: shift(shape.source, dx, dy), target: shift(shape.target, dx, dy) };
  }
}

export type HandleId = 'from' | 'to' | 'nw' | 'ne' | 'se' | 'sw' | 'source' | 'target' | 'radius';

/** The points of `shape` that can be dragged to change it. */
export function handles(shape: Shape): { id: HandleId; at: Point }[] {
  switch (shape.kind) {
    case 'line':
    case 'arrow':
      return [
        { id: 'from', at: shape.from },
        { id: 'to', at: shape.to },
      ];
    case 'rect':
    case 'ellipse':
    case 'redact': {
      const { x, y, width, height } = shape.rect;
      return [
        { id: 'nw', at: { x, y } },
        { id: 'ne', at: { x: x + width, y } },
        { id: 'se', at: { x: x + width, y: y + height } },
        { id: 'sw', at: { x, y: y + height } },
      ];
    }
    case 'magnifier':
      return [
        { id: 'source', at: shape.source },
        { id: 'target', at: shape.target },
        { id: 'radius', at: { x: shape.target.x + shape.radius, y: shape.target.y } },
      ];
    default:
      return [];
  }
}

/** `shape` with handle `id` dragged to `to`; `constrain` (Shift) snaps lines to 45° and boxes to squares. */
export function dragHandle(shape: Shape, id: HandleId, to: Point, constrain: boolean): Shape {
  switch (shape.kind) {
    case 'line':
    case 'arrow': {
      const fixed = id === 'from' ? shape.to : shape.from;
      const moved = constrain ? snapAngle(fixed, to) : to;
      return id === 'from' ? { ...shape, from: moved } : { ...shape, to: moved };
    }
    case 'rect':
    case 'ellipse':
    case 'redact': {
      const { x, y, width, height } = shape.rect;
      const opposite = {
        nw: { x: x + width, y: y + height },
        ne: { x, y: y + height },
        se: { x, y },
        sw: { x: x + width, y },
      }[id as 'nw' | 'ne' | 'se' | 'sw'];
      if (!opposite) return shape;
      return { ...shape, rect: rectBetween(opposite, constrain ? snapSquare(opposite, to) : to) };
    }
    case 'magnifier':
      if (id === 'source') return { ...shape, source: to };
      if (id === 'target') return { ...shape, target: to };
      return { ...shape, radius: Math.max(4, distance(shape.target, to)) };
    default:
      return shape;
  }
}

/** What the tool needs to make a shape: the style chosen in the inspector. */
export interface Style {
  color: string;
  /** A line's width in the image's pixels (`lineWidths`); a highlighter is five times as wide. */
  width: number;
  /** Text's size in the image's pixels (`textSizes`); a badge's radius is three quarters of it. */
  textSize: number;
  /** Font family for text annotations (`'Inter'` or an installed system font). */
  font?: string;
  /** Italic style for text annotations. */
  italic?: boolean;
  /** How many times a magnifier enlarges (`MAGNIFIER_ZOOMS`). */
  zoom: number;
  fill: boolean;
  redactMode: RedactMode;
}

/**
 * The shape a drag from `start` to `end` draws, or null when it is too
 * small to mean one (`least`, in image pixels). Freehand shapes are built
 * point by point instead (`extendPath`).
 */
export function shapeFromDrag(
  kind: 'line' | 'arrow' | 'rect' | 'ellipse' | 'redact' | 'magnifier',
  start: Point,
  end: Point,
  style: Style,
  size: Size,
  constrain: boolean,
  least: number,
): Shape | null {
  const { color } = style;
  switch (kind) {
    case 'line':
    case 'arrow': {
      const to = constrain ? snapAngle(start, end) : end;
      if (distance(start, to) < least) return null;
      return { kind, from: start, to, color, stroke: strokeWidth(style.width) };
    }
    case 'rect':
    case 'ellipse':
    case 'redact': {
      const rect = rectBetween(start, constrain ? snapSquare(start, end) : end);
      if (rect.width < least || rect.height < least) return null;
      return kind === 'redact'
        ? { kind, rect, mode: style.redactMode, cell: redactCell(size) }
        : { kind, rect, color, stroke: strokeWidth(style.width), fill: style.fill };
    }
    case 'magnifier': {
      const radius = magnifierRadius(size);
      // A click puts the disc beside the spot; a drag puts it where the drag ends.
      const target = distance(start, end) < least ? besideSpot(start, radius, size) : end;
      return { kind, source: start, target, radius, zoom: style.zoom, color, stroke: strokeWidth(style.width) };
    }
  }
}

/**
 * Where a clicked magnifier's disc goes: diagonally off the spot it
 * enlarges, up and right first, on the first side where the whole disc
 * fits in the image; kept inside the image when none does.
 */
function besideSpot(spot: Point, radius: number, size: Size): Point {
  const offset = radius * 1.6;
  const fits = ({ x, y }: Point) =>
    x - radius >= 0 && y - radius >= 0 && x + radius <= size.width && y + radius <= size.height;
  const sides: readonly [number, number][] = [
    [1, -1],
    [1, 1],
    [-1, -1],
    [-1, 1],
  ];
  const candidates = sides.map(([across, down]) => ({ x: spot.x + across * offset, y: spot.y + down * offset }));
  const chosen = candidates.find(fits);
  if (chosen) return chosen;
  const keep = (value: number, length: number) =>
    length < 2 * radius ? length / 2 : Math.min(Math.max(value, radius), length - radius);
  const [first] = candidates;
  return { x: keep(first!.x, size.width), y: keep(first!.y, size.height) };
}

/** `points` with `point` added, unless it is closer than `least` to the last one. */
export function extendPath(points: readonly Point[], point: Point, least: number): Point[] {
  const last = points.at(-1);
  return last && distance(last, point) < least ? [...points] : [...points, point];
}

/** The number the next badge gets: one more than the largest so far. */
export function nextBadgeNumber(shapes: readonly Shape[]): number {
  return shapes.reduce((largest, shape) => (shape.kind === 'badge' ? Math.max(largest, shape.number) : largest), 0) + 1;
}

/** `shape` restyled: what the style sets for its kind; the rest stays. */
export function restyle(shape: Shape, style: Partial<Style>): Shape {
  switch (shape.kind) {
    case 'redact':
      return style.redactMode ? { ...shape, mode: style.redactMode } : shape;
    case 'text': {
      const next: Extract<Shape, { kind: 'text' }> = {
        ...shape,
        color: style.color ?? shape.color,
        ...(style.textSize !== undefined ? { size: style.textSize } : {}),
        ...(style.font !== undefined ? { font: style.font === 'Inter' ? undefined : style.font } : {}),
        ...(style.italic !== undefined ? { italic: style.italic } : {}),
      };
      return next;
    }
    case 'badge': {
      const next = { ...shape, color: style.color ?? shape.color };
      return style.textSize === undefined ? next : { ...next, radius: badgeRadius(style.textSize) };
    }
    case 'rect':
    case 'ellipse': {
      const next = { ...shape, color: style.color ?? shape.color, fill: style.fill ?? shape.fill };
      return style.width === undefined ? next : { ...next, stroke: strokeWidth(style.width) };
    }
    case 'magnifier': {
      const next = { ...shape, color: style.color ?? shape.color, zoom: style.zoom ?? shape.zoom };
      return style.width === undefined ? next : { ...next, stroke: strokeWidth(style.width) };
    }
    default: {
      const next = { ...shape, color: style.color ?? shape.color };
      return style.width === undefined ? next : { ...next, stroke: strokeWidth(style.width, shape.kind) };
    }
  }
}
