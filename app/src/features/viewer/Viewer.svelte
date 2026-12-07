<script lang="ts">
  import { TriangleExclamationPoint } from '@lucide/svelte';
  import { untrack } from 'svelte';

  import { t, type MessageKey } from '../../lib/i18n/index.svelte';
  import { api, type OpenedImage } from '../../lib/ipc/api';
  import { decodeImage, displayUrl, fullUrl, tileUrl } from '../../lib/ipc/protocol';
  import EmptyState from './EmptyState.svelte';
  import Hud from './Hud.svelte';
  import { LatestLoader, SKIPPED } from './latest';
  import { tileLevel, visibleTiles } from './tiles';
  import type { DisplayEvent } from './types';
  import type { ViewerState } from './viewer-state.svelte';
  import {
    clampScale,
    clampView,
    fitView,
    stepScale,
    zoomAround,
    zoomPercent,
    type Point,
    type Size,
    type View,
  } from './zoom';

  interface Props {
    viewer: ViewerState;
    onopen: () => void;
    /** Fires when a rendition reaches the screen (used by the P0 measurements). */
    ondisplay?: (event: DisplayEvent) => void;
    /**
     * A file is being dragged over the window; the empty state and error
     * messages step aside so they do not show through the drop prompt.
     */
    dropping?: boolean;
  }

  let { viewer, onopen, ondisplay, dropping = false }: Props = $props();

  /** What the `<img>` element shows: the display rendition, or the original. */
  interface Shown {
    image: OpenedImage;
    url: string;
    /** Width of the decoded bitmap in pixels. */
    pixels: number;
    full: boolean;
  }

  const HUD_HIDE_DELAY_MS = 1600;
  /** Neighbors whose display renditions are decoded ahead, nearest first. */
  const PREFETCH_OFFSETS = [1, -1, 2, -2];

  let canvas: HTMLDivElement;
  let viewport = $state<Size>({ width: 0, height: 0 });
  let dpr = $state(window.devicePixelRatio || 1);
  let view = $state<View>({ scale: 1, x: 0, y: 0 });
  let fitting = $state(true);
  let shown = $state<Shown | null>(null);
  let failed = $state(false);
  let hudRecent = $state(true);
  let hudHovered = $state(false);
  let drag = $state<{ x: number; y: number; view: View } | null>(null);

  /** Increments per image so results for an image no longer selected are dropped. */
  let loadToken = 0;
  /** Display renditions, one at a time: images skipped past are never decoded. */
  const displays = new LatestLoader(decodeImage);
  let fullRequestedFor = -1;
  /** The image whose decoded pixels Rust keeps for its tiles. */
  let tiledImage: number | null = null;
  /** Tiles of the current image that have loaded, by key. */
  let loadedTiles = new Set<string>();
  let hudTimer: ReturnType<typeof setTimeout> | undefined;

  const ready = $derived(viewport.width > 0 && viewport.height > 0);
  const size = $derived<Size | null>(
    shown ? { width: shown.image.info.width, height: shown.image.info.height } : null,
  );
  const zoom = $derived(view.scale * dpr);
  /** Zoomed past the pixels the `<img>` element holds. */
  const zoomedPast = $derived(
    shown !== null && !shown.full && zoom * shown.image.info.width > shown.pixels * 1.01,
  );
  /**
   * Formats decoded in Rust get full-resolution tiles over the rendition
   * instead of a re-encoded original; formats the webview decodes swap in
   * the original, which is faster and lighter for them (docs/perf/p1.md).
   */
  const tiles = $derived(
    zoomedPast && shown !== null && size !== null && !shown.image.webviewNative
      ? visibleTiles(size, view, viewport, tileLevel(zoom))
      : [],
  );
  const pannable = $derived(
    size !== null &&
      (size.width * view.scale > viewport.width + 0.5 ||
        size.height * view.scale > viewport.height + 0.5),
  );
  const errorKey = $derived<MessageKey>(`error.${viewer.error ?? 'decode'}`);

  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) viewport = { width: entry.contentRect.width, height: entry.contentRect.height };
    });
    observer.observe(canvas);
    return () => observer.disconnect();
  });

  // The device pixel ratio changes when the window moves between displays.
  $effect(() => {
    const query = matchMedia(`(resolution: ${dpr}dppx)`);
    const update = () => (dpr = window.devicePixelRatio || 1);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });

  // Registered by hand because it must not be passive.
  $effect(() => {
    canvas.addEventListener('wheel', onwheel, { passive: false });
    return () => canvas.removeEventListener('wheel', onwheel);
  });

  $effect(() => () => {
    clearTimeout(hudTimer);
    releaseTiles();
  });

  // A newly selected image: decode its display rendition, then fit it.
  $effect(() => {
    const image = viewer.current;
    if (image && ready) untrack(() => void show(image));
  });

  $effect(() => {
    if (viewer.error) {
      untrack(() => {
        loadToken++;
        shown = null;
        releaseTiles();
      });
    }
  });

  $effect(() => {
    if (tiles.length > 0 && shown) tiledImage = shown.image.id;
  });

  // Keep fitting while the window resizes; otherwise keep the image in bounds.
  $effect(() => {
    const area = viewport;
    const ratio = dpr;
    untrack(() => {
      if (size) view = fitting ? fitView(size, area, ratio) : clampView(view, size, area);
    });
  });

  $effect(() => {
    if (zoomedPast && shown?.image.webviewNative) untrack(loadFull);
  });

  // Decode the neighbors' display renditions ahead of time.
  $effect(() => {
    const id = shown?.image.id;
    if (id === undefined) return;
    untrack(() => {
      const width = viewport.width * dpr;
      const height = viewport.height * dpr;
      for (const offset of PREFETCH_OFFSETS) {
        viewer
          .neighbor(offset)
          ?.then((next) => decodeImage(displayUrl(next.id, width, height)))
          .catch(() => {});
      }
    });
  });

  async function show(image: OpenedImage): Promise<void> {
    const token = ++loadToken;
    if (tiledImage !== image.id) releaseTiles();
    loadedTiles = new Set();
    const url = displayUrl(image.id, viewport.width * dpr, viewport.height * dpr);
    try {
      const bitmap = await displays.request(url);
      if (bitmap === SKIPPED || token !== loadToken) return;
      failed = false;
      fitting = true;
      shown = { image, url, pixels: bitmap.naturalWidth, full: false };
      view = fitView({ width: image.info.width, height: image.info.height }, viewport, dpr);
      ondisplay?.({ image, variant: 'display' });
    } catch {
      if (token !== loadToken) return;
      failed = true;
      shown = null;
    }
  }

  /** Swaps in the original for a format the webview decodes. */
  function loadFull(): void {
    const target = shown;
    if (!target || fullRequestedFor === loadToken) return;
    fullRequestedFor = loadToken;
    const token = loadToken;
    const url = fullUrl(target.image.id);
    decodeImage(url)
      .then((bitmap) => {
        if (token !== loadToken) return;
        shown = { ...target, url, pixels: bitmap.naturalWidth, full: true };
        ondisplay?.({ image: target.image, variant: 'full' });
      })
      // The display rendition stays on screen.
      .catch(() => {});
  }

  /** Reports full resolution on screen once every wanted tile has loaded. */
  function tileLoaded(key: string): void {
    loadedTiles.add(key);
    if (shown && tiles.every((tile) => loadedTiles.has(tile.key))) {
      ondisplay?.({ image: shown.image, variant: 'full' });
    }
  }

  /** Lets Rust drop the decoded image once its tiles are no longer needed. */
  function releaseTiles(): void {
    if (tiledImage === null) return;
    void api.releaseTiles(tiledImage);
    tiledImage = null;
  }

  /** Zooms around `anchor`, the viewport center by default. */
  function zoomTo(
    scale: number,
    anchor: Point = { x: viewport.width / 2, y: viewport.height / 2 },
  ): void {
    if (!size) return;
    fitting = false;
    view = clampView(zoomAround(view, clampScale(scale, dpr), anchor), size, viewport);
  }

  function pointIn(event: MouseEvent): Point {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function onwheel(event: WheelEvent): void {
    if (!size) return;
    event.preventDefault();
    const unit =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? 16
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? viewport.height
          : 1;
    // Trackpad pinches arrive as wheel events with ctrlKey and small deltas.
    const sensitivity = event.ctrlKey ? 0.01 : 0.002;
    zoomTo(view.scale * Math.exp(-event.deltaY * unit * sensitivity), pointIn(event));
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0 || !pannable) return;
    canvas.setPointerCapture(event.pointerId);
    drag = { x: event.clientX, y: event.clientY, view };
  }

  function onpointermove(event: PointerEvent): void {
    revealHud();
    if (!drag || !size) return;
    fitting = false;
    view = clampView(
      {
        scale: drag.view.scale,
        x: drag.view.x + event.clientX - drag.x,
        y: drag.view.y + event.clientY - drag.y,
      },
      size,
      viewport,
    );
  }

  function onpointerup(event: PointerEvent): void {
    if (!drag) return;
    canvas.releasePointerCapture(event.pointerId);
    drag = null;
  }

  function ondblclick(event: MouseEvent): void {
    if (!size) return;
    if (!fitting) return fit();
    zoomTo((zoom < 0.999 ? 1 : 2) / dpr, pointIn(event));
  }

  function revealHud(): void {
    hudRecent = true;
    clearTimeout(hudTimer);
    hudTimer = setTimeout(() => (hudRecent = false), HUD_HIDE_DELAY_MS);
  }

  export function zoomIn(): void {
    zoomTo(stepScale(view.scale, 1, dpr));
  }

  export function zoomOut(): void {
    zoomTo(stepScale(view.scale, -1, dpr));
  }

  export function fit(): void {
    if (!size) return;
    fitting = true;
    view = fitView(size, viewport, dpr);
  }

  export function actualSize(): void {
    zoomTo(1 / dpr);
  }

  export function toggleZoom(): void {
    if (zoomPercent(view.scale, dpr) === 100) fit();
    else actualSize();
  }

  /** Measurement hook: places the image directly. */
  export function setView(next: View): void {
    fitting = false;
    view = next;
  }

  /** Measurement hook: the current geometry. */
  export function snapshot(): { view: View; viewport: Size; dpr: number } {
    return { view: $state.snapshot(view), viewport: $state.snapshot(viewport), dpr };
  }
</script>

<div class="viewer">
  <div
    bind:this={canvas}
    class="canvas"
    class:pannable
    class:dragging={drag !== null}
    role="presentation"
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
    {ondblclick}
  >
    {#if viewer.error || failed}
      <div class="message" class:covered={dropping}>
        <TriangleExclamationPoint size={32} strokeWidth={1.25} />
        <p>{t(errorKey)}</p>
      </div>
    {:else if shown}
      <img
        class="image"
        src={shown.url}
        alt={shown.image.name}
        draggable="false"
        class:pixelated={zoom >= 4}
        style:width="{shown.image.info.width}px"
        style:height="{shown.image.info.height}px"
        style:transform="translate({view.x}px, {view.y}px) scale({view.scale})"
      />
      {#if tiles.length > 0}
        <div
          class="tiles"
          class:pixelated={zoom >= 4}
          style:width="{shown.image.info.width}px"
          style:height="{shown.image.info.height}px"
          style:transform="translate({view.x}px, {view.y}px) scale({view.scale})"
        >
          {#each tiles as tile (tile.key)}
            <img
              src={tileUrl(shown.image.id, tile.level, tile.x, tile.y)}
              alt=""
              draggable="false"
              decoding="async"
              style:left="{tile.left}px"
              style:top="{tile.top}px"
              style:width="{tile.width}px"
              style:height="{tile.height}px"
              onload={() => tileLoaded(tile.key)}
            />
          {/each}
        </div>
      {/if}
    {:else if !viewer.current}
      <div class="message" class:covered={dropping}><EmptyState {onopen} /></div>
    {/if}
  </div>

  {#if shown && !viewer.error && !failed}
    <Hud
      visible={hudRecent || hudHovered}
      zoomPercent={zoomPercent(view.scale, dpr)}
      canPrevious={viewer.hasPrevious}
      canNext={viewer.hasNext}
      onprevious={() => viewer.go(-1)}
      onnext={() => viewer.go(1)}
      onzoomin={zoomIn}
      onzoomout={zoomOut}
      onfit={fit}
      ontogglezoom={toggleZoom}
      onhoverchange={(hovering) => (hudHovered = hovering)}
    />
  {/if}
</div>

<style>
  .viewer {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .canvas {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: var(--canvas);
    touch-action: none;
  }

  .pannable {
    cursor: grab;
  }

  .dragging {
    cursor: grabbing;
  }

  .image,
  .tiles {
    position: absolute;
    top: 0;
    left: 0;
    max-width: none;
    transform-origin: 0 0;
    will-change: transform;
    pointer-events: none;
  }

  .tiles img {
    position: absolute;
    max-width: none;
    will-change: transform;
  }

  .pixelated {
    image-rendering: pixelated;
  }

  .message {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    height: 100%;
    color: var(--text-secondary);
    text-align: center;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .covered {
    opacity: 0;
  }

  .message p {
    margin: 0;
    font: var(--text-callout);
  }
</style>
