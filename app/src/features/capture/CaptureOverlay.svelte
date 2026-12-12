<script lang="ts">
  import { onMount } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import {
    api,
    type CaptureLoupePatch,
    type CaptureOverlay,
    type CaptureWindow,
    type Point,
    type Rect,
  } from '../../lib/ipc/api';
  import { chordLabel } from '../../lib/shortcuts';
  import { framePixel, LOUPE_CELL, LOUPE_PIXELS, LOUPE_SIZE, loupePlace, stepPixel } from '../color/pick';
  import { orientationMatrix, UPRIGHT } from '../viewer/orientation';
  import { isClick, region, windowAt } from './selection';

  /** The monitor's pixel dimensions and windows over the live screen. */
  let overlay = $state<CaptureOverlay | null>(null);
  let viewport = $state({ width: window.innerWidth, height: window.innerHeight });
  /** Where the pointer is, in capture pixels. */
  let pointer = $state<Point | null>(null);
  let drag = $state<{ start: Point; pointerId: number } | null>(null);
  let finishing = false;
  let surface: HTMLDivElement;

  /** Capture pixels per CSS pixel: the monitor's scale. */
  const scale = $derived(overlay ? overlay.width / viewport.width : 1);

  /** A color pick (DESIGN.md §6.10): a live loupe follows the pointer, and a click takes one pixel. */
  const picking = $derived(overlay?.purpose === 'pickColor');
  const windowOnly = $derived(overlay?.purpose === 'screenshotWindow');
  const areaOnly = $derived(overlay?.purpose === 'screenshotArea');
  const frameSize = $derived(overlay && { width: overlay.width, height: overlay.height });
  /** The monitor as the loupe draws it: upright, as it is. */
  const upright = $derived(frameSize && orientationMatrix(UPRIGHT, frameSize));
  /** The pixel a click or Return picks: the pointer's, or where the arrow keys moved it. */
  let pixel = $state<Point | null>(null);
  let loupePatch = $state<CaptureLoupePatch | null>(null);
  let loupeCanvas = $state<HTMLCanvasElement | null>(null);
  let sampling = false;
  let queuedSample: Point | null = null;
  let alive = true;

  function requestLoupe(at: Point): void {
    if (!picking || finishing) return;
    if (sampling) {
      queuedSample = at;
      return;
    }
    sampling = true;
    void api
      .captureLoupe(at.x, at.y)
      .then((patch) => {
        if (alive) loupePatch = patch;
      })
      .catch(() => {})
      .finally(() => {
        sampling = false;
        const next = queuedSample;
        queuedSample = null;
        if (next && alive && !finishing) requestLoupe(next);
      });
  }

  $effect(() => {
    const canvas = loupeCanvas;
    const patch = loupePatch;
    if (!canvas || !patch) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const img = ctx.createImageData(patch.size, patch.size);
    img.data.set(patch.pixels);
    ctx.putImageData(img, 0, 0);
  });

  const loupePos = $derived(
    picking && pixel ? loupePlace({ x: (pixel.x + 0.5) / scale, y: (pixel.y + 0.5) / scale }, viewport) : null,
  );

  /** What a click or Return would take now, tailored to the chosen capture mode. */
  const target = $derived.by((): { rect: Rect; window: CaptureWindow | null } | null => {
    if (!overlay) return null;
    if (areaOnly) {
      if (drag && pointer && !isClick(drag.start, pointer)) {
        return { rect: region(drag.start, pointer, overlay.width, overlay.height), window: null };
      }
      return null;
    }
    if (!windowOnly && drag && pointer && !isClick(drag.start, pointer)) {
      return { rect: region(drag.start, pointer, overlay.width, overlay.height), window: null };
    }
    const under = pointer ? windowAt(overlay.windows, pointer) : null;
    if (under) return { rect: under, window: under };
    return { rect: { x: 0, y: 0, width: overlay.width, height: overlay.height }, window: null };
  });

  /** The target in CSS pixels. */
  const shown = $derived(
    target && {
      x: target.rect.x / scale,
      y: target.rect.y / scale,
      width: target.rect.width / scale,
      height: target.rect.height / scale,
    },
  );

  onMount(() => {
    const resize = () => (viewport = { width: window.innerWidth, height: window.innerHeight });
    window.addEventListener('resize', resize);
    api.captureOverlay().then(
      (info) => {
        overlay = info;
        void api.showOverlay();
      },
      () => void api.cancelCapture(),
    );
    return () => {
      alive = false;
      window.removeEventListener('resize', resize);
    };
  });

  function toFrame(event: PointerEvent): Point {
    return { x: event.clientX * scale, y: event.clientY * scale };
  }

  function finish(rect: Rect): void {
    if (finishing || rect.width < 1 || rect.height < 1) return;
    finishing = true;
    void api.finishCapture(rect).catch(() => api.cancelCapture());
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0 || !overlay) return;
    event.preventDefault();
    surface.setPointerCapture(event.pointerId);
    pointer = toFrame(event);
    drag = { start: pointer, pointerId: event.pointerId };
  }

  function onpointermove(event: PointerEvent): void {
    pointer = toFrame(event);
    if (picking && frameSize) {
      const next = framePixel({ x: event.clientX, y: event.clientY }, scale, frameSize);
      pixel = next;
      requestLoupe(next);
    }
  }

  function onpointerup(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    pointer = toFrame(event);
    const start = drag.start;
    const chosen = target;
    drag = null;
    if (picking && frameSize) {
      pixel = framePixel({ x: event.clientX, y: event.clientY }, scale, frameSize);
      // The selection is the one pixel clicked; a drag picks nothing.
      if (isClick(start, pointer)) finish({ ...pixel, width: 1, height: 1 });
    } else if (areaOnly) {
      if (!isClick(start, pointer) && chosen) finish(chosen.rect);
    } else if (chosen) finish(chosen.rect);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      void api.cancelCapture();
    } else if (picking && frameSize && upright) {
      const from = pixel ?? { x: Math.floor(frameSize.width / 2), y: Math.floor(frameSize.height / 2) };
      const moved = stepPixel(from, event.key, event.shiftKey ? 10 : 1, upright, frameSize);
      if (moved) {
        event.preventDefault();
        pixel = moved;
        requestLoupe(moved);
      } else if (event.key === 'Enter' && pixel) {
        event.preventDefault();
        finish({ ...pixel, width: 1, height: 1 });
      }
    } else if (event.key === 'Enter' && overlay) {
      event.preventDefault();
      finish(target?.rect ?? { x: 0, y: 0, width: overlay.width, height: overlay.height });
    }
  }
</script>

<svelte:window {onkeydown} />

<!-- One monitor's capture overlay (DESIGN.md §6.5): its frozen frame, dimmed
     but for what a click takes, which is a dragged region, the window under
     the pointer, or the whole screen; for a color pick (§6.10), the frame
     as it is with a loupe at the pointer. -->
<div
  bind:this={surface}
  class="overlay"
  role="presentation"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={() => (drag = null)}
>
  {#if overlay}
    {#if areaOnly && !shown}
      <div class="area-veil" aria-hidden="true"></div>
    {/if}
    {#if shown && target && !picking}
      <div
        class="target"
        class:region={target.window === null && drag !== null}
        class:label-inside={shown.y + shown.height + 28 > viewport.height}
        style:left="{shown.x}px"
        style:top="{shown.y}px"
        style:width="{shown.width}px"
        style:height="{shown.height}px"
      >
        <span class="size tabular">{target.rect.width} × {target.rect.height}</span>
      </div>
    {/if}
    {#if picking && loupePos}
      <div class="live-loupe-wrap" style:left="{loupePos.x}px" style:top="{loupePos.y}px">
        <div class="live-loupe" style:width="{LOUPE_SIZE}px" style:height="{LOUPE_SIZE}px">
          <canvas
            bind:this={loupeCanvas}
            width={LOUPE_PIXELS}
            height={LOUPE_PIXELS}
            class="live-canvas"
          ></canvas>
          <div class="grid" aria-hidden="true"></div>
          <div class="center" style:width="{LOUPE_CELL}px" style:height="{LOUPE_CELL}px" aria-hidden="true"></div>
        </div>
        {#if loupePatch}
          <span class="live-hex tabular">{loupePatch.hex}</span>
        {/if}
      </div>
    {/if}
    {#if !drag && !(picking && pointer && pointer.y / scale < 72)}
      <p class="hint">
        {overlay.purpose === 'pickColor'
          ? t('color.screenHint', { enter: chordLabel('Enter') })
          : t(
              overlay.purpose === 'scanQr'
                ? 'capture.scanHint'
                : overlay.purpose === 'screenshotWindow'
                  ? 'capture.windowHint'
                  : overlay.purpose === 'screenshotArea'
                    ? 'capture.areaHint'
                    : 'capture.hint',
            )}
      </p>
    {/if}
  {/if}
</div>

<style>
  :global(html),
  :global(body),
  :global(#app) {
    margin: 0;
    overflow: hidden;
    background: transparent !important;
  }

  .overlay {
    position: fixed;
    inset: 0;
    /* Minimal non-zero alpha keeps pointer hit-testing solid across macOS,
       Windows WebView2, and Linux compositors while staying visually clear. */
    background: rgba(0, 0, 0, 0.004);
    cursor: crosshair;
    user-select: none;
    touch-action: none;
  }

  .area-veil {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.24);
    pointer-events: none;
  }

  /* Everything but the target is dimmed gently over the live screen. */
  .target {
    position: absolute;
    box-sizing: border-box;
    border: 2px solid var(--accent);
    box-shadow: 0 0 0 100vmax rgba(0, 0, 0, 0.24);
    pointer-events: none;
  }

  .live-loupe-wrap {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    pointer-events: none;
    z-index: 5;
  }

  .live-loupe {
    position: relative;
    overflow: hidden;
    border: 2px solid rgba(255, 255, 255, 0.92);
    border-radius: 50%;
    box-shadow:
      0 0 0 1px rgba(0, 0, 0, 0.32),
      0 6px 18px rgba(0, 0, 0, 0.28);
    background: #111113;
  }

  .live-canvas {
    display: block;
    width: 100%;
    height: 100%;
    image-rendering: pixelated;
  }

  .grid {
    position: absolute;
    inset: 0;
    background-image:
      linear-gradient(to right, rgba(255, 255, 255, 0.14) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(255, 255, 255, 0.14) 1px, transparent 1px);
    background-size: 8px 8px;
  }

  .center {
    position: absolute;
    top: 50%;
    left: 50%;
    box-sizing: border-box;
    border: 1.5px solid #ffffff;
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.65);
    transform: translate(-50%, -50%);
  }

  .live-hex {
    padding: 2px 8px;
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: var(--radius-pill);
    background: rgba(18, 18, 22, 0.84);
    color: #ffffff;
    font: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.02em;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.28);
  }

  .target.region {
    border-style: solid;
    border-width: 1px;
  }

  .size {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    padding: 2px 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: var(--radius-pill);
    background: rgba(18, 18, 22, 0.78);
    color: #ffffff;
    font: var(--text-caption);
    white-space: nowrap;
  }

  /* At the bottom of the screen, the size goes inside the target's corner. */
  .label-inside .size {
    top: auto;
    bottom: 6px;
    left: 6px;
  }

  .hint {
    position: absolute;
    top: 24px;
    left: 50%;
    margin: 0;
    padding: 8px 16px;
    transform: translateX(-50%);
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: var(--radius-pill);
    background: rgba(18, 18, 22, 0.8);
    box-shadow: var(--shadow-floating);
    color: #ffffff;
    font: var(--text-footnote);
    font-weight: 500;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
