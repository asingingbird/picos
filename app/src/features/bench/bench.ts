/**
 * P0 measurements (docs/perf/p0.md). Runs only when the app was started
 * with `PICOS_BENCH_DIR` (app/src-tauri/src/bench.rs); otherwise
 * `benchConfig()` returns null and nothing here executes.
 */
import { invoke } from '@tauri-apps/api/core';

import { api, type OpenedImage } from '../../lib/ipc/api';
import { decodeImage, displayUrl, fullUrl } from '../../lib/ipc/protocol';
import type { DisplayEvent } from '../viewer/types';
import type { ViewerState } from '../viewer/viewer-state.svelte';
import type { Size, View } from '../viewer/zoom';

export interface BenchStart {
  dir: string;
  /** Process start until the first paint, in milliseconds. */
  uptimeMs: number;
  holdMs: number;
  /** `idle`: open the first image and hold; `browse`: walk the folder at 100 %. */
  mode: 'measure' | 'idle' | 'browse';
}

export interface ViewerControls {
  fit(): void;
  actualSize(): void;
  setView(view: View): void;
  snapshot(): { view: View; viewport: Size; dpr: number };
}

export interface BenchContext {
  viewer: ViewerState;
  controls: () => ViewerControls;
  /** Resolves with the next display event matching `accept`. */
  nextDisplay: (accept: (event: DisplayEvent) => boolean) => Promise<DisplayEvent>;
}

const TIMEOUT_MS = 20_000;
const ANIMATION_MS = 3_000;
/** Frames slower than this count as dropped at 60 Hz. */
const DROPPED_FRAME_MS = 25;

export function benchConfig(): Promise<BenchStart | null> {
  return invoke<BenchStart | null>('bench_config');
}

export async function runBench(start: BenchStart, context: BenchContext): Promise<void> {
  let report: Record<string, unknown>;
  try {
    report = { coldStartMs: start.uptimeMs, ...(await measure(start, context)) };
  } catch (error) {
    report = { coldStartMs: start.uptimeMs, error: String(error) };
  }
  await invoke('bench_report', { report });
}

async function measure(start: BenchStart, context: BenchContext): Promise<Record<string, unknown>> {
  const listing = await api.listFolder(start.dir);
  const jpegs = listing.entries.filter((entry) => /\.jpe?g$/i.test(entry.name));
  const tiff = listing.entries.find((entry) => /\.tiff?$/i.test(entry.name));
  if (jpegs.length < 18) throw new Error(`need at least 18 JPEGs, found ${jpegs.length}`);

  if (start.mode === 'idle') {
    const first = jpegs[0]!;
    const displayed = context.nextDisplay((event) => event.image.path === first.path);
    await context.viewer.openFile(first.path);
    await withTimeout(displayed);
    await new Promise((resolve) => setTimeout(resolve, start.holdMs));
    return { idle: true, image: first.name };
  }

  if (start.mode === 'browse') return browse(start, context, jpegs[0]!.path);

  const { viewport, dpr } = context.controls().snapshot();
  const deviceWidth = viewport.width * dpr;
  const deviceHeight = viewport.height * dpr;

  // 1. Display strategies, each on images nothing has touched yet.
  const strategy = { renditionMs: [] as number[], originalMs: [] as number[] };
  for (const index of [12, 13, 14]) {
    const image = await api.openImage(jpegs[index]!.path);
    strategy.renditionMs.push(await time(() => decodeImage(displayUrl(image.id, deviceWidth, deviceHeight))));
  }
  for (const index of [15, 16, 17]) {
    const image = await api.openImage(jpegs[index]!.path);
    strategy.originalMs.push(await time(() => decodeImage(fullUrl(image.id))));
  }

  // 2. Opening a file until its first pixels are on screen. Every third
  // image, so the ±1 prefetch of the previous one never warms it.
  const openToFirstPixelsMs: number[] = [];
  for (const index of [0, 3, 6, 9]) {
    const entry = jpegs[index]!;
    openToFirstPixelsMs.push(
      await time(async () => {
        const displayed = context.nextDisplay((event) => event.image.path === entry.path);
        await context.viewer.openFile(entry.path);
        await withTimeout(displayed);
      }),
    );
  }

  // 3. Next image after the prefetch had time to finish.
  const nextPrefetchedMs: number[] = [];
  for (let step = 0; step < 4; step++) {
    await new Promise((resolve) => setTimeout(resolve, 1_000));
    const expected = context.viewer.entries[context.viewer.index + 1];
    if (!expected) break;
    nextPrefetchedMs.push(
      await time(async () => {
        const displayed = context.nextDisplay((event) => event.image.path === expected.path);
        await context.viewer.go(1);
        await withTimeout(displayed);
      }),
    );
  }

  // 4. Frame times while panning at 100 % and while zooming.
  const current = context.viewer.current!;
  const fullShown = context.nextDisplay(
    (event) => event.image.id === current.id && event.variant === 'full',
  );
  context.controls().actualSize();
  const fullResolutionMs = await time(() => withTimeout(fullShown));
  const pan = await animate(context, current, (progress, base) => ({
    scale: base.scale,
    x: base.x - Math.sin(progress * Math.PI) * (current.info.width * base.scale - base.viewport.width),
    y: base.y - Math.sin(progress * Math.PI * 2) ** 2 * (current.info.height * base.scale - base.viewport.height) / 2,
  }));
  context.controls().fit();
  const zoom = await animate(context, current, (progress, base) => {
    const scale = base.scale + (1 / base.dpr - base.scale) * Math.sin(progress * Math.PI);
    return {
      scale,
      x: (base.viewport.width - current.info.width * scale) / 2,
      y: (base.viewport.height - current.info.height * scale) / 2,
    };
  });
  context.controls().fit();

  // 5. Formats decoded in Rust: lossless transports for a full-size TIFF.
  const tiffReport = tiff ? await measureTiff(await api.openImage(tiff.path), deviceWidth, deviceHeight) : null;

  await new Promise((resolve) => setTimeout(resolve, start.holdMs));

  return {
    viewport: { ...viewport, dpr },
    userAgent: navigator.userAgent,
    strategy,
    openToFirstPixelsMs,
    nextPrefetchedMs,
    fullResolutionMs,
    pan,
    zoom,
    tiff: tiffReport,
  };
}

/** Time on each image at 100 %, roughly how long a user looks at it. */
const BROWSE_DWELL_MS = 500;

/**
 * Browses the whole folder like a user would: each image at fit, then at
 * 100 % (which loads the original, or tiles for formats decoded in Rust),
 * then the next. Memory is sampled externally; `steps` carries wall-clock
 * times to line the samples up.
 */
async function browse(start: BenchStart, context: BenchContext, first: string) {
  const steps: { name: string; at: number; fullMs: number }[] = [];
  let target = first;
  for (;;) {
    const path = target;
    const displayed = context.nextDisplay((event) => event.image.path === path);
    if (path === first) await context.viewer.openFile(path);
    else await context.viewer.go(1);
    await withTimeout(displayed);

    const current = context.viewer.current!;
    const full = context.nextDisplay(
      (event) => event.image.id === current.id && event.variant === 'full',
    );
    context.controls().actualSize();
    const fullMs = await time(() => withTimeout(full));
    steps.push({ name: current.name, at: Date.now(), fullMs });
    await new Promise((resolve) => setTimeout(resolve, BROWSE_DWELL_MS));

    const next = context.viewer.entries[context.viewer.index + 1];
    if (!next) break;
    target = next.path;
  }
  const finishedAt = Date.now();
  await new Promise((resolve) => setTimeout(resolve, start.holdMs));
  return { mode: 'browse', finishedAt, steps };
}

async function measureTiff(image: OpenedImage, deviceWidth: number, deviceHeight: number) {
  const result = {
    width: image.info.width,
    height: image.info.height,
    displayJpegMs: [] as number[],
    pngMs: [] as number[],
    pngBytes: 0,
    rawMs: [] as number[],
    rawBytes: 0,
  };
  for (let run = 0; run < 2; run++) {
    result.pngMs.push(
      await time(async () => {
        const blob = await (await fetch(fullUrl(image.id, 'png'))).blob();
        result.pngBytes = blob.size;
        (await createImageBitmap(blob)).close();
      }),
    );
    result.rawMs.push(
      await time(async () => {
        const response = await fetch(fullUrl(image.id, 'raw'));
        const width = Number(response.headers.get('x-picos-width'));
        const height = Number(response.headers.get('x-picos-height'));
        const buffer = await response.arrayBuffer();
        result.rawBytes = buffer.byteLength;
        const pixels = new ImageData(new Uint8ClampedArray(buffer), width, height);
        (await createImageBitmap(pixels)).close();
      }),
    );
  }
  // Different sizes each run so the rendition cache cannot answer.
  for (const shrink of [0, 256]) {
    result.displayJpegMs.push(
      await time(() => decodeImage(displayUrl(image.id, deviceWidth - shrink, deviceHeight - shrink))),
    );
  }
  return result;
}

interface Base {
  scale: number;
  x: number;
  y: number;
  viewport: Size;
  dpr: number;
}

/** Drives the view for ANIMATION_MS and summarizes the frame intervals. */
async function animate(
  context: BenchContext,
  image: OpenedImage,
  frame: (progress: number, base: Base) => View,
) {
  const { view, viewport, dpr } = context.controls().snapshot();
  const base: Base = { ...view, viewport, dpr };
  const intervals: number[] = [];
  await new Promise<void>((resolve) => {
    const startedAt = performance.now();
    let previous = startedAt;
    const tick = (now: number) => {
      if (now !== startedAt) intervals.push(now - previous);
      previous = now;
      const progress = Math.min(1, (now - startedAt) / ANIMATION_MS);
      context.controls().setView(frame(progress, base));
      if (progress < 1) requestAnimationFrame(tick);
      else resolve();
    };
    requestAnimationFrame(tick);
  });
  const sorted = [...intervals].sort((a, b) => a - b);
  const mean = intervals.reduce((sum, value) => sum + value, 0) / Math.max(1, intervals.length);
  return {
    image: `${image.info.width}×${image.info.height}`,
    frames: intervals.length,
    fps: round(1000 / mean),
    p95FrameMs: round(sorted[Math.floor(sorted.length * 0.95)] ?? 0),
    maxFrameMs: round(sorted[sorted.length - 1] ?? 0),
    droppedFrames: intervals.filter((value) => value > DROPPED_FRAME_MS).length,
  };
}

async function time(task: () => Promise<unknown>): Promise<number> {
  const startedAt = performance.now();
  await task();
  return round(performance.now() - startedAt);
}

function withTimeout<T>(promise: Promise<T>): Promise<T> {
  return Promise.race([
    promise,
    new Promise<never>((_, reject) =>
      setTimeout(() => reject(new Error(`timed out after ${TIMEOUT_MS} ms`)), TIMEOUT_MS),
    ),
  ]);
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}
