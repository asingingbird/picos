import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { layerSvg } from '../../app/src/features/edit/annotate.ts';
import type { EditOp, EditState, Shape } from '../../app/src/lib/ipc/api.ts';
import { declineUpdateChecks, expectShowing, message } from '../app.ts';
import { ANNOTATE_SIZE } from '../fixtures.ts';
import { currentFixtures } from '../launches.ts';
import { readPng, type Pixels } from '../png.ts';

// The exit test of P3 (ROADMAP.md): what the annotate tool shows matches
// what Rust writes, for every kind of shape. The document gets the shapes
// through picos's own command, with the SVG the UI makes of them; the tool
// then opens on them, as it does on an annotation it made before.
const shot = currentFixtures().annotate;
const name = basename(shot);
const size = ANNOTATE_SIZE;

/** One shape per cell of a 4 × 3 grid, so each is compared on its own. */
const COLUMN = size.width / 4;
const ROW = size.height / 3;
const at = (column: number, row: number, x: number, y: number) => ({ x: column * COLUMN + x, y: row * ROW + y });
const box = (column: number, row: number) => ({ ...at(column, row, 20, 20), width: COLUMN - 40, height: ROW - 40 });

const SHAPES: readonly { kind: string; cell: [number, number]; shape: Shape }[] = [
  { kind: 'line', cell: [0, 0], shape: { kind: 'line', from: at(0, 0, 20, 20), to: at(0, 0, 130, 110), color: '#ff3b30', stroke: 6 } },
  { kind: 'arrow', cell: [1, 0], shape: { kind: 'arrow', from: at(1, 0, 20, 110), to: at(1, 0, 130, 20), color: '#007aff', stroke: 6 } },
  { kind: 'rect', cell: [2, 0], shape: { kind: 'rect', rect: box(2, 0), color: '#34c759', stroke: 6, fill: false } },
  { kind: 'ellipse', cell: [3, 0], shape: { kind: 'ellipse', rect: box(3, 0), color: '#af52de', stroke: 6, fill: true } },
  {
    kind: 'pen',
    cell: [0, 1],
    shape: {
      kind: 'pen',
      points: [at(0, 1, 20, 100), at(0, 1, 50, 30), at(0, 1, 80, 100), at(0, 1, 110, 30), at(0, 1, 130, 70)],
      color: '#ff9500',
      stroke: 5,
    },
  },
  {
    kind: 'highlighter',
    cell: [1, 1],
    shape: { kind: 'highlighter', points: [at(1, 1, 20, 66), at(1, 1, 75, 60), at(1, 1, 130, 70)], color: '#ffcc00', stroke: 24 },
  },
  { kind: 'text', cell: [2, 1], shape: { kind: 'text', at: at(2, 1, 12, 20), text: 'Picos\nTwo', color: '#000000', size: 30 } },
  { kind: 'badge', cell: [3, 1], shape: { kind: 'badge', center: at(3, 1, 75, 66), number: 3, color: '#ff3b30', radius: 28 } },
  { kind: 'solid', cell: [0, 2], shape: { kind: 'redact', rect: box(0, 2), mode: 'solid', cell: 10 } },
  { kind: 'pixelate', cell: [1, 2], shape: { kind: 'redact', rect: box(1, 2), mode: 'pixelate', cell: 10 } },
  { kind: 'blur', cell: [2, 2], shape: { kind: 'redact', rect: box(2, 2), mode: 'blur', cell: 10 } },
  {
    kind: 'magnifier',
    cell: [3, 2],
    shape: {
      kind: 'magnifier',
      source: at(3, 2, 40, 40),
      target: at(3, 2, 95, 75),
      radius: 40,
      zoom: 2,
      color: '#007aff',
      stroke: 4,
    },
  },
];

/**
 * How far the preview may stray from the export in a cell: the mean
 * difference per channel, and the share of pixels off by more than a
 * quarter of the range. Antialiasing differs between the webview and
 * `resvg`, and the preview of a redaction works from the image at screen
 * size; a shape in the wrong place or missing is far past both.
 */
const MAX_MEAN = 6;
const MAX_OUTLIERS = 0.02;
const OUTLIER = 64;

declare global {
  interface Window {
    /** Tauri's IPC entry point, which `@tauri-apps/api` calls under the hood. */
    __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> };
  }
}

/** Calls a picos command from the page, as the UI does; `T` is what the command returns. */
async function invoke<T>(command: string, args: Record<string, unknown>): Promise<T> {
  const result: unknown = await browser.execute(
    (command: string, args: Record<string, unknown>) => window.__TAURI_INTERNALS__.invoke(command, args),
    command,
    args,
  );
  return result as T;
}

/** The registry ID of the image the viewer shows, from its `picos://` URL. */
async function shownId(): Promise<number> {
  const src = await $('img.image').getAttribute('src');
  const id = /img\/(\d+)\//.exec(src ?? '')?.[1];
  if (!id) throw new Error(`no image ID in ${src}`);
  return Number(id);
}

/** The annotate stage's picture in screen pixels, averaged down to one value per image pixel. */
async function preview(): Promise<Pixels | string> {
  const frame = await browser.execute(() => {
    const picture = document.querySelector('.stage canvas.picture');
    const layer = document.querySelector('.stage .layer svg');
    if (!picture || !layer) return 'no annotate stage yet';
    if (!document.fonts.check('600 16px Inter')) return 'Inter not loaded yet';
    const rect = picture.getBoundingClientRect();
    return { x: rect.left, y: rect.top, width: rect.width, height: rect.height, viewportWidth: innerWidth };
  });
  if (typeof frame === 'string') return frame;
  if (Math.round(frame.width) !== size.width || Math.round(frame.height) !== size.height) {
    return `the stage shows the image at ${frame.width} × ${frame.height} CSS pixels, not one per pixel`;
  }
  const screen = readPng(Buffer.from(await browser.takeScreenshot(), 'base64'));
  const scale = screen.width / frame.viewportWidth;
  const data = Buffer.alloc(size.width * size.height * 3);
  for (let y = 0; y < size.height; y++) {
    for (let x = 0; x < size.width; x++) {
      const [left, right] = [Math.floor((frame.x + x) * scale), Math.floor((frame.x + x + 1) * scale)];
      const [top, bottom] = [Math.floor((frame.y + y) * scale), Math.floor((frame.y + y + 1) * scale)];
      const sum = [0, 0, 0];
      let count = 0;
      for (let sy = top; sy < Math.max(bottom, top + 1); sy++) {
        for (let sx = left; sx < Math.max(right, left + 1); sx++) {
          const from = (sy * screen.width + sx) * screen.channels;
          for (let channel = 0; channel < 3; channel++) sum[channel]! += screen.data[from + channel]!;
          count++;
        }
      }
      for (let channel = 0; channel < 3; channel++) data[(y * size.width + x) * 3 + channel] = Math.round(sum[channel]! / count);
    }
  }
  return { width: size.width, height: size.height, channels: 3, data };
}

interface CellDifference {
  kind: string;
  mean: number;
  outliers: number;
}

/** How each shape's cell of `seen` differs from `expected`. */
function compare(seen: Pixels, expected: Pixels): CellDifference[] {
  return SHAPES.map(({ kind, cell: [column, row] }) => {
    let total = 0;
    let outliers = 0;
    let count = 0;
    for (let y = Math.ceil(row * ROW); y < Math.floor((row + 1) * ROW); y++) {
      for (let x = Math.ceil(column * COLUMN); x < Math.floor((column + 1) * COLUMN); x++) {
        let worst = 0;
        for (let channel = 0; channel < 3; channel++) {
          const a = seen.data[(y * seen.width + x) * seen.channels + channel]!;
          const b = expected.data[(y * expected.width + x) * expected.channels + channel]!;
          total += Math.abs(a - b);
          worst = Math.max(worst, Math.abs(a - b));
        }
        if (worst > OUTLIER) outliers++;
        count++;
      }
    }
    return { kind, mean: total / (count * 3), outliers: outliers / count };
  });
}

const history = () => $$('aside .history li');

describe('annotating', () => {
  let exported: Pixels;

  it('writes every kind of shape into the pixels', async () => {
    await expectShowing(name);
    await declineUpdateChecks();
    const op: EditOp = {
      kind: 'annotate',
      shapes: SHAPES.map(({ shape }) => shape),
      svg: layerSvg(
        SHAPES.map(({ shape }) => shape),
        size,
      ),
    };
    const state = await invoke<EditState>('edit_push', { id: await shownId(), op });
    expect(state.ops).toHaveLength(1);
    const path = join(mkdtempSync(join(tmpdir(), 'picos-annotate-')), 'annotated.png');
    await invoke('export_image', { id: state.image.id, path, options: { format: 'png', quality: 92, keepMetadata: false } });
    exported = readPng(readFileSync(path));
    expect([exported.width, exported.height]).toEqual([size.width, size.height]);
    // The solid redaction is black all through; the original there is not.
    const [column, row] = SHAPES.find(({ kind }) => kind === 'solid')!.cell;
    const middle = ((Math.round((row + 0.5) * ROW) * size.width + Math.round((column + 0.5) * COLUMN)) * exported.channels);
    expect([...exported.data.subarray(middle, middle + 3)]).toEqual([0, 0, 0]);
  });

  it('previews each shape as Rust draws it', async () => {
    await browser.keys('e');
    await expect(history()).toBeElementsArrayOfSize(2);
    await browser.keys('a');
    let last = 'nothing';
    try {
      await browser.waitUntil(async () => {
        const seen = await preview();
        if (typeof seen === 'string') {
          last = seen;
          return false;
        }
        const cells = compare(seen, exported);
        last = cells.map(({ kind, mean, outliers }) => `${kind} ${mean.toFixed(2)}/${(outliers * 100).toFixed(2)}%`).join(', ');
        return cells.every(({ mean, outliers }) => mean <= MAX_MEAN && outliers <= MAX_OUTLIERS);
      });
    } catch (error) {
      throw new Error(`the preview differs from the export (mean per channel / share of outliers): ${last}`, {
        cause: error,
      });
    }
    console.log(`preview against export: ${last}`);
  });

  it('keeps the annotation when cancelled, and applies it as one step', async () => {
    // The tool took the annotation back to edit it; Cancel puts it back.
    await browser.keys('x');
    await expect($(`button[aria-label="${await message('annotate.kind.redact')}"]`)).toHaveAttribute('aria-pressed', 'true');
    await browser.keys(Key.Escape);
    await expect($('.stage canvas.picture')).not.toBeExisting();
    await expect(history()).toBeElementsArrayOfSize(2);
    await browser.keys('a');
    await expect($('.stage canvas.picture')).toBeExisting();
    await browser.keys(Key.Enter);
    await expect($('.stage canvas.picture')).not.toBeExisting();
    await expect(history()).toBeElementsArrayOfSize(2);
    await expect(history()[1]).toHaveText(await message('edit.op.annotate', { count: SHAPES.length }));
  });
});
