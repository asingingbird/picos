<script lang="ts">
  import { t } from '../../lib/i18n/index.svelte';
  import { displayUrl } from '../../lib/ipc/protocol';
  import { dragRect, HANDLES, straightenScale, type Handle, type Rect } from './crop';
  import type { CropTool } from './crop-tool.svelte';

  interface Props {
    tool: CropTool;
  }

  let { tool }: Props = $props();

  /** Space around the image, so the handles at its edges can be grabbed. */
  const PADDING = 40;
  /** Smallest crop side on screen, in CSS pixels. */
  const MIN_SIDE = 24;

  let stage: HTMLDivElement;
  let stageSize = $state({ width: 0, height: 0 });
  let dpr = $state(window.devicePixelRatio || 1);

  interface Drag {
    handle: Handle;
    pointerId: number;
    x: number;
    y: number;
    start: Rect;
  }
  let drag = $state<Drag | null>(null);

  /** The image fitted inside the padding; `scale` is CSS pixels per image pixel. */
  const box = $derived.by(() => {
    const { width, height } = tool.size;
    const scale = Math.max(
      0,
      Math.min((stageSize.width - 2 * PADDING) / width, (stageSize.height - 2 * PADDING) / height),
    );
    const [w, h] = [width * scale, height * scale];
    return { x: (stageSize.width - w) / 2, y: (stageSize.height - h) / 2, width: w, height: h, scale };
  });

  const degrees = $derived(tool.tenths / 10);
  /** Turned, the image grows until it covers its own box again. */
  const zoom = $derived(1 / straightenScale(tool.size, degrees));
  /** Twice the box, so straightening has the pixels to zoom into. */
  const src = $derived(displayUrl(tool.image.id, box.width * dpr * 2, box.height * dpr * 2));
  const crop = $derived({
    x: box.x + tool.rect.x * box.scale,
    y: box.y + tool.rect.y * box.scale,
    width: tool.rect.width * box.scale,
    height: tool.rect.height * box.scale,
  });

  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) stageSize = { width: entry.contentRect.width, height: entry.contentRect.height };
    });
    observer.observe(stage);
    return () => observer.disconnect();
  });

  $effect(() => {
    const query = matchMedia(`(resolution: ${dpr}dppx)`);
    const update = () => (dpr = window.devicePixelRatio || 1);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });

  function begin(event: PointerEvent, handle: Handle): void {
    if (event.button !== 0 || drag) return;
    event.preventDefault();
    stage.setPointerCapture(event.pointerId);
    drag = { handle, pointerId: event.pointerId, x: event.clientX, y: event.clientY, start: tool.rect };
  }

  function onpointermove(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId || box.scale === 0) return;
    const toImage = 1 / box.scale;
    tool.rect = dragRect(
      drag.start,
      drag.handle,
      (event.clientX - drag.x) * toImage,
      (event.clientY - drag.y) * toImage,
      tool.size,
      tool.ratio,
      MIN_SIDE * toImage,
    );
  }

  function onpointerup(event: PointerEvent): void {
    if (drag?.pointerId === event.pointerId) drag = null;
  }

  /** Arrow keys move the crop box (10 px, or 1 px with Shift); Alt+Arrow resizes the bottom-right corner. */
  function oncropkeydown(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || box.scale === 0) return;
    const step = (event.shiftKey ? 1 : 10) / box.scale;
    let dx = 0;
    let dy = 0;
    if (event.key === 'ArrowLeft') dx = -step;
    else if (event.key === 'ArrowRight') dx = step;
    else if (event.key === 'ArrowUp') dy = -step;
    else if (event.key === 'ArrowDown') dy = step;
    else return;
    event.preventDefault();
    event.stopPropagation();
    tool.rect = dragRect(
      tool.rect,
      event.altKey ? 'se' : 'move',
      dx,
      dy,
      tool.size,
      tool.ratio,
      MIN_SIDE / box.scale,
    );
  }
</script>

<!-- The crop tool's canvas (DESIGN.md §6.2): the image straightened live, the
     part kept framed, and the rest dimmed. -->
<div
  bind:this={stage}
  class="stage"
  class:dragging={drag !== null}
  role="presentation"
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
>
  {#if box.scale > 0}
    <img
      class="image"
      {src}
      alt=""
      draggable="false"
      style:left="{box.x}px"
      style:top="{box.y}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
      style:transform="rotate({degrees}deg) scale({zoom})"
    />
    <div
      class="crop"
      class:straightening={tool.tenths !== 0}
      style:left="{crop.x}px"
      style:top="{crop.y}px"
      style:width="{crop.width}px"
      style:height="{crop.height}px"
      role="slider"
      tabindex="0"
      aria-label={t('edit.crop')}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={tool.size.width > 0 ? Math.round((tool.rect.width / tool.size.width) * 100) : 100}
      onpointerdown={(event) => begin(event, 'move')}
      onkeydown={oncropkeydown}
    >
      {#if drag || tool.tenths !== 0}
        <div class="grid" aria-hidden="true"></div>
      {/if}
      {#each HANDLES as handle (handle)}
        <div
          class="handle {handle}"
          role="presentation"
          onpointerdown={(event) => {
            event.stopPropagation();
            begin(event, handle);
          }}
        ></div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .stage {
    position: absolute;
    inset: 0;
    z-index: 1;
    overflow: hidden;
    background: var(--canvas);
    touch-action: none;
    user-select: none;
  }

  .image {
    position: absolute;
    transform-origin: center;
    pointer-events: none;
  }

  /* Everything outside the crop is dimmed by the frame's own shadow. */
  .crop {
    position: absolute;
    box-shadow: 0 0 0 100vmax rgba(0, 0, 0, 0.55);
    outline: 1px solid rgba(255, 255, 255, 0.9);
    cursor: move;
  }

  /* Thirds while dragging; finer lines while straightening. */
  .grid {
    position: absolute;
    inset: 0;
    background-image:
      linear-gradient(to right, rgba(255, 255, 255, 0.45) 1px, transparent 1px),
      linear-gradient(to bottom, rgba(255, 255, 255, 0.45) 1px, transparent 1px);
    background-position: -1px -1px;
    background-size: calc(100% / 3) calc(100% / 3);
    pointer-events: none;
  }

  .straightening .grid {
    background-size: calc(100% / 9) calc(100% / 9);
  }

  .handle {
    --size: 24px;
    --bar: 3px;
    position: absolute;
    width: var(--size);
    height: var(--size);
  }

  /* Corners are L-shaped brackets drawn with two borders. */
  .nw,
  .ne,
  .se,
  .sw {
    border: 0 solid #ffffff;
  }

  .nw {
    top: calc(var(--bar) * -1);
    left: calc(var(--bar) * -1);
    border-width: var(--bar) 0 0 var(--bar);
    cursor: nwse-resize;
  }

  .ne {
    top: calc(var(--bar) * -1);
    right: calc(var(--bar) * -1);
    border-width: var(--bar) var(--bar) 0 0;
    cursor: nesw-resize;
  }

  .se {
    right: calc(var(--bar) * -1);
    bottom: calc(var(--bar) * -1);
    border-width: 0 var(--bar) var(--bar) 0;
    cursor: nwse-resize;
  }

  .sw {
    bottom: calc(var(--bar) * -1);
    left: calc(var(--bar) * -1);
    border-width: 0 0 var(--bar) var(--bar);
    cursor: nesw-resize;
  }

  /* Edges are short bars at each side's middle, with a wider grab area. */
  .n,
  .s {
    left: calc(50% - var(--size) / 2);
    cursor: ns-resize;
  }

  .e,
  .w {
    top: calc(50% - var(--size) / 2);
    cursor: ew-resize;
  }

  .n {
    top: calc(var(--size) / -2);
  }

  .s {
    bottom: calc(var(--size) / -2);
  }

  .e {
    right: calc(var(--size) / -2);
  }

  .w {
    left: calc(var(--size) / -2);
  }

  .n::after,
  .s::after,
  .e::after,
  .w::after {
    position: absolute;
    background: #ffffff;
    content: '';
  }

  .n::after,
  .s::after {
    top: calc(50% - var(--bar) / 2);
    left: 0;
    width: 100%;
    height: var(--bar);
  }

  .e::after,
  .w::after {
    top: 0;
    left: calc(50% - var(--bar) / 2);
    width: var(--bar);
    height: 100%;
  }

  .dragging,
  .dragging .crop {
    cursor: grabbing;
  }
</style>
