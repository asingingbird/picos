<script lang="ts">
  import type { Area } from '../../lib/ipc/api';
  import { invert, transformPoint, type Matrix } from '../viewer/orientation';
  import type { Point, Size, View } from '../viewer/zoom';
  import { dragPlacement, type WatermarkSettings } from './watermark';
  import type { WatermarkTool } from './watermark-tool.svelte';

  interface Props {
    tool: WatermarkTool;
    /** How the viewer shows the image: its view, its turn and flip (`orientationMatrix`), and its size in pixels. */
    view: View;
    matrix: Matrix;
    size: Size;
  }

  let { tool, view, matrix, size }: Props = $props();

  /** How far past the mark's box a press still takes it, in CSS pixels, so a thin line of text is easy to grab. */
  const SLACK = 6;
  /** Moves shorter than this, in CSS pixels, are clicks, which leave the mark where it is. */
  const LEAST = 3;

  let layer: HTMLDivElement;

  interface Drag {
    pointerId: number;
    /** Where the press was, in client pixels and as fractions of the image. */
    from: Point;
    at: Point;
    /** The settings, and where Rust had laid out the mark, when it began. */
    start: WatermarkSettings;
    area: Area | null;
    moved: boolean;
  }
  let drag: Drag | null = null;
  let moving = $state(false);
  /** The last press moved the mark, so it is no click toward the viewer's double-click zoom. */
  let dragged = false;
  let tileCanvas = $state<HTMLCanvasElement>();
  let stampImage = $state<HTMLImageElement | null>(null);

  const tiled = $derived(tool.settings.position === 'tiled');

  // Keep a decoded HTMLImageElement of the transparent stamp ready for 60 fps tiled dragging.
  $effect(() => {
    const url = tool.stamp?.dataUrl;
    if (!url) {
      stampImage = null;
      return;
    }
    let live = true;
    const img = new Image();
    img.onload = () => {
      if (live) stampImage = img;
    };
    img.src = url;
    return () => {
      live = false;
    };
  });

  /** Exact CSS pixel placement of the single transparent stamp inside `.grab` so box and mark move as one. */
  const singleStamp = $derived.by(() => {
    if (tiled || !tool.dragging || !tool.stamp || !box) return null;
    const area = tool.area;
    if (!area) return null;
    const { position, x, y } = tool.settings;
    const cx = position === 'free' ? x / 1000 : area.x + area.width / 2;
    const cy = position === 'free' ? y / 1000 : area.y + area.height / 2;
    const { inkWidth, inkHeight, padLeft, padTop, padRight, padBottom } = tool.stamp;
    const rect = onScreen({
      x: cx - inkWidth / 2 - padLeft,
      y: cy - inkHeight / 2 - padTop,
      width: inkWidth + padLeft + padRight,
      height: inkHeight + padTop + padBottom,
    });
    return {
      left: rect.left - box.left,
      top: rect.top - box.top,
      width: rect.width,
      height: rect.height,
    };
  });

  // Paint tiled stamp at 60 fps while dragging a tiled watermark.
  $effect(() => {
    if (!tiled || !tool.dragging || !tileCanvas || !stampImage || !tool.stamp || !box) return;
    const dpr = window.devicePixelRatio || 1;
    const bw = Math.max(1, Math.round(box.width * dpr));
    const bh = Math.max(1, Math.round(box.height * dpr));
    if (tileCanvas.width !== bw || tileCanvas.height !== bh) {
      tileCanvas.width = bw;
      tileCanvas.height = bh;
    }
    const ctx = tileCanvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, box.width, box.height);
    const { angle, spacing, offsetX, offsetY } = tool.settings;
    const { inkWidth, inkHeight, padLeft, padTop, padRight, padBottom } = tool.stamp;
    const markW = inkWidth * box.width;
    const markH = inkHeight * box.height;
    const drawW = (inkWidth + padLeft + padRight) * box.width;
    const drawH = (inkHeight + padTop + padBottom) * box.height;
    const drawOffX = -((inkWidth / 2 + padLeft) * box.width);
    const drawOffY = -((inkHeight / 2 + padTop) * box.height);
    const gap = Math.min(box.width, box.height) * (spacing / 1000);
    const stepX = Math.max(4, markW + gap);
    const stepY = Math.max(4, markH + gap);
    const ox = box.width / 2 + (offsetX / 1000) * box.width;
    const oy = box.height / 2 + (offsetY / 1000) * box.height;
    const rad = (-angle * Math.PI) / 180;
    const diag = Math.hypot(box.width, box.height) + Math.hypot(drawW, drawH);
    const cols = Math.min(60, Math.ceil(diag / stepX) + 1);
    const rows = Math.min(60, Math.ceil(diag / stepY) + 1);
    ctx.save();
    ctx.translate(ox, oy);
    ctx.rotate(rad);
    for (let r = -rows; r <= rows; r++) {
      const shift = Math.abs(r) % 2 === 1 ? stepX / 2 : 0;
      const py = r * stepY;
      for (let c = -cols; c <= cols; c++) {
        const px = c * stepX + shift;
        ctx.drawImage(stampImage, px + drawOffX, py + drawOffY, drawW, drawH);
      }
    }
    ctx.restore();
  });

  /**
   * What a press takes, in the canvas's CSS pixels: when tiled, the whole image; else the mark's
   * box and a margin. A free mark is centered where its settings say, as Rust centers it, so its
   * box follows a drag at once; its size, and any other mark's box, is Rust's (`tool.area`).
   */
  const box = $derived.by(() => {
    if (tool.problem) return null;
    if (tiled) return onScreen({ x: 0, y: 0, width: 1, height: 1 });
    const area = tool.area;
    if (!area) return null;
    const { position, x, y } = tool.settings;
    const mark = onScreen(
      position === 'free' ? { ...area, x: x / 1000 - area.width / 2, y: y / 1000 - area.height / 2 } : area,
    );
    return {
      left: mark.left - SLACK,
      top: mark.top - SLACK,
      width: mark.width + 2 * SLACK,
      height: mark.height + 2 * SLACK,
    };
  });

  /** `rect`, in fractions of the image, on screen; the view turns only by quarters, so it stays a rectangle. */
  function onScreen(rect: Area): { left: number; top: number; width: number; height: number } {
    const [a, b] = [
      { x: rect.x, y: rect.y },
      { x: rect.x + rect.width, y: rect.y + rect.height },
    ].map((corner) => {
      const oriented = transformPoint(matrix, { x: corner.x * size.width, y: corner.y * size.height });
      return { x: view.x + oriented.x * view.scale, y: view.y + oriented.y * view.scale };
    }) as [Point, Point];
    return {
      left: Math.min(a.x, b.x),
      top: Math.min(a.y, b.y),
      width: Math.abs(a.x - b.x),
      height: Math.abs(a.y - b.y),
    };
  }

  /** The point under the pointer, as fractions of the image's width and height. */
  function fractionAt(event: PointerEvent): Point {
    const frame = layer.getBoundingClientRect();
    const pixel = transformPoint(invert(matrix), {
      x: (event.clientX - frame.left - view.x) / view.scale,
      y: (event.clientY - frame.top - view.y) / view.scale,
    });
    return { x: pixel.x / size.width, y: pixel.y / size.height };
  }

  // Presses on the mark, or anywhere on the image when tiled, stay here: the viewer would pan on them.
  function onpointerdown(event: PointerEvent): void {
    event.stopPropagation();
    if (event.button !== 0 || drag) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = {
      pointerId: event.pointerId,
      from: { x: event.clientX, y: event.clientY },
      at: fractionAt(event),
      start: $state.snapshot(tool.settings),
      area: $state.snapshot(tool.area),
      moved: false,
    };
  }

  /** Each move updates the live stamp placement locally at 60 fps; Rust renders once on release. */
  function onpointermove(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    if (!drag.moved && Math.hypot(event.clientX - drag.from.x, event.clientY - drag.from.y) < LEAST) return;
    drag.moved = moving = true;
    const at = fractionAt(event);
    const next = dragPlacement(drag.start, drag.area, at.x - drag.at.x, at.y - drag.at.y);
    if (tool.stamp) tool.dragTo(next);
    else void tool.set(next);
  }

  function onpointerup(event: PointerEvent): void {
    if (drag?.pointerId !== event.pointerId) return;
    const moved = drag.moved;
    dragged = moved;
    drag = null;
    moving = false;
    if (moved && tool.dragging) void tool.endDrag();
  }

  /** A drag the system interrupts puts the mark back where it began. */
  function onpointercancel(event: PointerEvent): void {
    if (drag?.pointerId !== event.pointerId) return;
    const { start, moved } = drag;
    dragged = moved;
    drag = null;
    moving = false;
    if (!moved) return;
    const { position, x, y, offsetX, offsetY } = start;
    if (tool.dragging) {
      tool.dragTo({ position, x, y, offsetX, offsetY });
      void tool.endDrag();
    } else {
      void tool.set({ position, x, y, offsetX, offsetY });
    }
  }
</script>

<!-- The watermark tool over the viewer (DESIGN.md §6.10): the mark, or with tiles the whole image,
     can be dragged; presses anywhere else reach the viewer, which pans. -->
<div bind:this={layer} class="watermark">
  {#if box}
    <div
      class="grab"
      class:tiled
      class:moving
      style:left="{box.left}px"
      style:top="{box.top}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
      style:--slack="{SLACK}px"
      role="presentation"
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      {onpointercancel}
      ondblclick={(event) => {
        if (dragged) event.stopPropagation();
      }}
    >
      {#if singleStamp && tool.stamp}
        <img
          class="live-stamp"
          src={tool.stamp.dataUrl}
          alt=""
          draggable="false"
          style:left="{singleStamp.left}px"
          style:top="{singleStamp.top}px"
          style:width="{singleStamp.width}px"
          style:height="{singleStamp.height}px"
        />
      {:else if tiled && tool.dragging && tool.stamp}
        <canvas bind:this={tileCanvas} class="live-tiles"></canvas>
      {/if}
    </div>
  {/if}
</div>

<style>
  .watermark {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .grab {
    position: absolute;
    pointer-events: auto;
    cursor: move;
    touch-action: none;
  }

  /* A mark in a bottom corner can sit where the viewer's HUD floats once
     the pointer moves; the mark stays on top so it can still be grabbed.
     Tiles cover the whole image, so they stay under the HUD. */
  .grab:not(.tiled) {
    z-index: 1;
  }

  /* The mark's box, while it is hovered or dragged. */
  .grab:not(.tiled)::after {
    position: absolute;
    inset: var(--slack);
    outline: 1px solid rgba(255, 255, 255, 0.9);
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.35);
    content: '';
    opacity: 0;
  }

  .live-stamp {
    position: absolute;
    pointer-events: none;
    user-select: none;
  }

  .live-tiles {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .grab.moving::after {
    opacity: 1;
  }

  @media (hover: hover) {
    .grab:hover::after {
      opacity: 1;
    }
  }
</style>
