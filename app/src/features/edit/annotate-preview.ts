/**
 * The annotate tool's preview of what Rust does to the pixels
 * (`picos_core::annotate`, DESIGN.md §6.4): the displayed image with the
 * redactions, then the magnifier discs, drawn on a canvas at screen size.
 * The SVG of every other shape goes on top. Redactions read the canvas's
 * pixels, so the picture must be loaded with CORS (`picos://` allows it).
 */
import type { Shape } from '../../lib/ipc/api';
import type { Size } from './crop';

type Effect = Extract<Shape, { kind: 'redact' | 'magnifier' }>;

/**
 * Draws `picture` filling `canvas`, which shows an image of `size` pixels,
 * with `effects` applied in their order: redactions first, then magnifier
 * discs, which show the redacted picture.
 */
export function drawEffects(
  canvas: HTMLCanvasElement,
  picture: CanvasImageSource,
  size: Size,
  effects: readonly Effect[],
): void {
  const context = canvas.getContext('2d');
  if (!context) return;
  const scale = canvas.width / size.width;
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = 'high';
  context.clearRect(0, 0, canvas.width, canvas.height);
  context.drawImage(picture, 0, 0, canvas.width, canvas.height);

  for (const effect of effects) {
    if (effect.kind === 'redact') redact(context, effect, size, scale);
  }
  const magnifiers = effects.filter((effect) => effect.kind === 'magnifier');
  if (magnifiers.length === 0) return;
  // Every disc enlarges the redacted picture, not another disc.
  const redacted = copy(canvas);
  for (const magnifier of magnifiers) magnify(context, redacted, magnifier, scale);
}

function copy(canvas: HTMLCanvasElement): HTMLCanvasElement {
  const snapshot = document.createElement('canvas');
  snapshot.width = canvas.width;
  snapshot.height = canvas.height;
  snapshot.getContext('2d')?.drawImage(canvas, 0, 0);
  return snapshot;
}

function redact(
  context: CanvasRenderingContext2D,
  shape: Extract<Effect, { kind: 'redact' }>,
  size: Size,
  scale: number,
): void {
  // Whole pixels, as in Rust: the rectangle widened outward and kept inside the image.
  const x0 = Math.max(0, Math.floor(shape.rect.x));
  const y0 = Math.max(0, Math.floor(shape.rect.y));
  const x1 = Math.min(size.width, Math.ceil(shape.rect.x + shape.rect.width));
  const y1 = Math.min(size.height, Math.ceil(shape.rect.y + shape.rect.height));
  if (x1 <= x0 || y1 <= y0) return;
  if (shape.mode === 'solid') {
    context.fillStyle = '#000000';
    context.fillRect(x0 * scale, y0 * scale, (x1 - x0) * scale, (y1 - y0) * scale);
    return;
  }

  // The canvas pixels whose centers fall inside the rectangle, and where each is in it, in image pixels.
  const left = Math.floor(x0 * scale);
  const top = Math.floor(y0 * scale);
  const width = Math.ceil(x1 * scale) - left;
  const height = Math.ceil(y1 * scale) - top;
  const region = context.getImageData(left, top, width, height);
  const { data } = region;
  const offsets = (start: number, count: number, from: number) =>
    Array.from({ length: count }, (_, index) => (start + index + 0.5) / scale - from);
  const across = offsets(left, width, x0);
  const down = offsets(top, height, y0);
  const [spanX, spanY] = [x1 - x0, y1 - y0];

  // Each cell's mean, of every channel.
  const { cell } = shape;
  const columns = Math.ceil(spanX / cell);
  const rows = Math.ceil(spanY / cell);
  const sums = new Float64Array(columns * rows * 4);
  const counts = new Float64Array(columns * rows);
  for (let y = 0; y < height; y++) {
    const dy = down[y]!;
    if (dy < 0 || dy >= spanY) continue;
    for (let x = 0; x < width; x++) {
      const dx = across[x]!;
      if (dx < 0 || dx >= spanX) continue;
      const at = Math.floor(dy / cell) * columns + Math.floor(dx / cell);
      const from = (y * width + x) * 4;
      for (let channel = 0; channel < 4; channel++) sums[at * 4 + channel]! += data[from + channel]!;
      counts[at]! += 1;
    }
  }
  const mean = (at: number, channel: number) => sums[at * 4 + channel]! / Math.max(1, counts[at]!);

  // Blur: bilinear between the means at the cells' centers; past the outer centers, the edge cell's mean.
  const between = (offset: number, count: number) => {
    const center = Math.min(Math.max(offset / cell - 0.5, 0), count - 1);
    const first = Math.floor(center);
    return { first, next: Math.min(first + 1, count - 1), weight: center - first };
  };
  for (let y = 0; y < height; y++) {
    const dy = down[y]!;
    if (dy < 0 || dy >= spanY) continue;
    const vertical = between(dy, rows);
    for (let x = 0; x < width; x++) {
      const dx = across[x]!;
      if (dx < 0 || dx >= spanX) continue;
      const to = (y * width + x) * 4;
      if (shape.mode === 'pixelate') {
        const at = Math.floor(dy / cell) * columns + Math.floor(dx / cell);
        for (let channel = 0; channel < 4; channel++) data[to + channel] = mean(at, channel);
        continue;
      }
      const horizontal = between(dx, columns);
      const blend = (row: number, channel: number) =>
        mean(row * columns + horizontal.first, channel) * (1 - horizontal.weight) +
        mean(row * columns + horizontal.next, channel) * horizontal.weight;
      for (let channel = 0; channel < 4; channel++) {
        data[to + channel] =
          blend(vertical.first, channel) * (1 - vertical.weight) + blend(vertical.next, channel) * vertical.weight;
      }
    }
  }
  context.putImageData(region, left, top);
}

function magnify(
  context: CanvasRenderingContext2D,
  source: HTMLCanvasElement,
  shape: Extract<Effect, { kind: 'magnifier' }>,
  scale: number,
): void {
  const sw = source.width;
  const sh = source.height;
  if (sw <= 0 || sh <= 0) return;
  const radius = shape.radius * scale;
  const reach = radius / shape.zoom;
  const [tx, ty] = [shape.target.x * scale, shape.target.y * scale];
  const [sx, sy] = [shape.source.x * scale, shape.source.y * scale];
  context.save();
  context.beginPath();
  context.arc(tx, ty, radius, 0, Math.PI * 2);
  context.clip();
  // Match Rust (`picos_core::edit::sample`), which clamps out-of-bounds
  // magnifier coordinates to edge pixels rather than clipping to blank (#51).
  if (sx - reach >= 0 && sy - reach >= 0 && sx + reach <= sw && sy + reach <= sh) {
    context.drawImage(
      source,
      sx - reach,
      sy - reach,
      reach * 2,
      reach * 2,
      tx - radius,
      ty - radius,
      radius * 2,
      radius * 2,
    );
  } else {
    const zoom = shape.zoom;
    const dx0 = tx - sx * zoom;
    const dy0 = ty - sy * zoom;
    const dx1 = dx0 + sw * zoom;
    const dy1 = dy0 + sh * zoom;
    const cx0 = tx - radius;
    const cy0 = ty - radius;
    const cx1 = tx + radius;
    const cy1 = ty + radius;
    // Four clamped corners
    if (cx0 < dx0 && cy0 < dy0) context.drawImage(source, 0, 0, 1, 1, cx0, cy0, dx0 - cx0, dy0 - cy0);
    if (dx1 < cx1 && cy0 < dy0) context.drawImage(source, sw - 1, 0, 1, 1, dx1, cy0, cx1 - dx1, dy0 - cy0);
    if (cx0 < dx0 && dy1 < cy1) context.drawImage(source, 0, sh - 1, 1, 1, cx0, dy1, dx0 - cx0, cy1 - dy1);
    if (dx1 < cx1 && dy1 < cy1) context.drawImage(source, sw - 1, sh - 1, 1, 1, dx1, dy1, cx1 - dx1, cy1 - dy1);
    // Four clamped edge strips
    if (cy0 < dy0) context.drawImage(source, 0, 0, sw, 1, dx0, cy0, dx1 - dx0, dy0 - cy0);
    if (dy1 < cy1) context.drawImage(source, 0, sh - 1, sw, 1, dx0, dy1, dx1 - dx0, cy1 - dy1);
    if (cx0 < dx0) context.drawImage(source, 0, 0, 1, sh, cx0, dy0, dx0 - cx0, dy1 - dy0);
    if (dx1 < cx1) context.drawImage(source, sw - 1, 0, 1, sh, dx1, dy0, cx1 - dx1, dy1 - dy0);
    // Main image interior
    context.drawImage(source, 0, 0, sw, sh, dx0, dy0, dx1 - dx0, dy1 - dy0);
  }
  context.restore();
}
