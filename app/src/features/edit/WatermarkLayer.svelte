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

  let layer = $state<HTMLDivElement>();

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

  /** Exact CSS pixel placement and view orientation transform of the single stamp inside `.grab`. */
  const singleStamp = $derived.by(() => {
    if (tiled || !tool.dragging || !tool.stamp || !box) return null;
    const area = tool.area;
    if (!area) return null;
    const { position, x, y } = tool.settings;
    const cx = position === 'free' ? x / 1000 : area.x + area.width / 2;
    const cy = position === 'free' ? y / 1000 : area.y + area.height / 2;
    const { inkWidth, inkHeight, padLeft, padTop, padRight, padBottom } = tool.stamp;
    const imgX = (cx - inkWidth / 2 - padLeft) * size.width;
    const imgY = (cy - inkHeight / 2 - padTop) * size.height;
    const imgW = (inkWidth + padLeft + padRight) * size.width;
    const imgH = (inkHeight + padTop + padBottom) * size.height;
    const origin = transformPoint(matrix, { x: imgX, y: imgY });
    return {
      left: view.x + origin.x * view.scale - box.left,
      top: view.y + origin.y * view.scale - box.top,
      width: imgW * view.scale,
      height: imgH * view.scale,
      transform: `matrix(${matrix.a}, ${matrix.b}, ${matrix.c}, ${matrix.d}, 0, 0)`,
    };
  });

  /** Visible intersection of `box` with the viewport so `tileCanvas` stays bounded even at high zoom. */
  const tileClip = $derived.by(() => {
    if (!tiled || !box) return null;
    const viewW = layer?.clientWidth || window.innerWidth;
    const viewH = layer?.clientHeight || window.innerHeight;
    const left = Math.max(0, -box.left);
    const top = Math.max(0, -box.top);
    const right = Math.min(box.width, viewW - box.left);
    const bottom = Math.min(box.height, viewH - box.top);
    const width = Math.max(0, right - left);
    const height = Math.max(0, bottom - top);
    if (width <= 0 || height <= 0) return null;
    return { left, top, width, height };
  });

  // Paint tiled stamp at 60 fps while dragging a tiled watermark, clipped to the visible viewport
  // and transformed by `matrix` so rotated/flipped views match the exported pixels (#22, #51).
  $effect(() => {
    if (!tiled || !tool.dragging || !tileCanvas || !stampImage || !tool.stamp || !box || !tileClip) return;
    if (view.scale <= 0) return;
    const dpr = window.devicePixelRatio || 1;
    const bw = Math.max(1, Math.round(tileClip.width * dpr));
    const bh = Math.max(1, Math.round(tileClip.height * dpr));
    if (tileCanvas.width !== bw || tileCanvas.height !== bh) {
      tileCanvas.width = bw;
      tileCanvas.height = bh;
    }
    const ctx = tileCanvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, bw, bh);
    // Map unrotated image pixels `(px, py)` directly into `tileCanvas` backing pixels.
    const s = view.scale * dpr;
    const tx = (view.x + matrix.e * view.scale - box.left - tileClip.left) * dpr;
    const ty = (view.y + matrix.f * view.scale - box.top - tileClip.top) * dpr;
    ctx.setTransform(matrix.a * s, matrix.b * s, matrix.c * s, matrix.d * s, tx, ty);
    const { angle, spacing, offsetX, offsetY } = tool.settings;
    const { inkWidth, inkHeight, padLeft, padTop, padRight, padBottom } = tool.stamp;
    const markW = inkWidth * size.width;
    const markH = inkHeight * size.height;
    const drawW = (inkWidth + padLeft + padRight) * size.width;
    const drawH = (inkHeight + padTop + padBottom) * size.height;
    const drawOffX = -((inkWidth / 2 + padLeft) * size.width);
    const drawOffY = -((inkHeight / 2 + padTop) * size.height);
    const gap = Math.min(size.width, size.height) * (spacing / 1000);
    const stepX = Math.max(4, markW + gap);
    const stepY = Math.max(4, markH + gap);
    const ox = size.width / 2 + (offsetX / 1000) * size.width;
    const oy = size.height / 2 + (offsetY / 1000) * size.height;
    const rad = (-angle * Math.PI) / 180;
    const cos = Math.cos(rad);
    const sin = Math.sin(rad);
    // Project the visible clip rectangle back into image pixel coordinates, then into the tile grid.
    const inv = invert(matrix);
    const screenCorners: [number, number][] = [
      [box.left + tileClip.left, box.top + tileClip.top],
      [box.left + tileClip.left + tileClip.width, box.top + tileClip.top],
      [box.left + tileClip.left, box.top + tileClip.top + tileClip.height],
      [box.left + tileClip.left + tileClip.width, box.top + tileClip.top + tileClip.height],
    ];
    let minGx = Infinity;
    let maxGx = -Infinity;
    let minGy = Infinity;
    let maxGy = -Infinity;
    for (const [sx, sy] of screenCorners) {
      const imgPt = transformPoint(inv, { x: (sx - view.x) / view.scale, y: (sy - view.y) / view.scale });
      const dx = imgPt.x - ox;
      const dy = imgPt.y - oy;
      const gx = dx * cos + dy * sin;
      const gy = -dx * sin + dy * cos;
      if (gx < minGx) minGx = gx;
      if (gx > maxGx) maxGx = gx;
      if (gy < minGy) minGy = gy;
      if (gy > maxGy) maxGy = gy;
    }
    const padX = Math.max(Math.abs(drawOffX), Math.abs(drawOffX + drawW));
    const padY = Math.max(Math.abs(drawOffY), Math.abs(drawOffY + drawH));
    const rMin = Math.max(-60, Math.floor((minGy - padY) / stepY));
    const rMax = Math.min(60, Math.ceil((maxGy + padY) / stepY));
    ctx.save();
    ctx.translate(ox, oy);
    ctx.rotate(rad);
    for (let r = rMin; r <= rMax; r++) {
      const shift = Math.abs(r) % 2 === 1 ? stepX / 2 : 0;
      const py = r * stepY;
      const cMin = Math.max(-60, Math.floor((minGx - padX - shift) / stepX));
      const cMax = Math.min(60, Math.ceil((maxGx + padX - shift) / stepX));
      for (let c = cMin; c <= cMax; c++) {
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
    const frame = layer!.getBoundingClientRect();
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
          style:transform={singleStamp.transform}
        />
      {:else if tiled && tool.dragging && tool.stamp && tileClip}
        <canvas
          bind:this={tileCanvas}
          class="live-tiles"
          style:left="{tileClip.left}px"
          style:top="{tileClip.top}px"
          style:width="{tileClip.width}px"
          style:height="{tileClip.height}px"
        ></canvas>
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
    transform-origin: 0 0;
    pointer-events: none;
    user-select: none;
  }

  .live-tiles {
    position: absolute;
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
