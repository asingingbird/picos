<script lang="ts">
  import { untrack } from 'svelte';

  import type { OpenedImage, Point } from '../../lib/ipc/api';
  import { tileUrl } from '../../lib/ipc/protocol';
  import type { Matrix } from '../viewer/orientation';
  import type { Size, View } from '../viewer/zoom';
  import Loupe from './Loupe.svelte';
  import {
    CLICK_SLOP,
    loupePlace,
    loupeTiles,
    loupeTransform,
    pixelAt,
    startPixel,
    stepPixel,
    toScreen,
    type LoupeLayer,
  } from './pick';

  interface Props {
    /** The image the viewer shows, edits included. */
    image: OpenedImage;
    /** What its `<img>` shows (the display rendition or the original), drawn in the loupe until the tiles arrive. */
    url: string;
    view: View;
    /** The view's turn and flip (`orientationMatrix`). */
    matrix: Matrix;
    viewport: Size;
    /** A click or Return took `pixel`, in pixels of `image`. */
    onpick: (pixel: Point) => void;
  }

  let { image, url, view, matrix, viewport, onpick }: Props = $props();

  let layer: HTMLDivElement;
  const size = $derived<Size>({ width: image.info.width, height: image.info.height });
  /** The pixel a click or Return takes: the canvas's middle at first, then the pointer's or the arrow keys'. */
  let pixel = $state<Point>(untrack(() => startPixel(viewport, view, matrix, size)));
  /** The pointer is off the image: the loupe hides until it comes back or a key moves the point. */
  let away = $state(false);
  /** A press that becomes a pick if it is released where it went down. */
  let press: { id: number; at: Point } | null = null;

  const place = $derived(loupePlace(toScreen(pixel, view, matrix), viewport));
  /**
   * The picture the viewer shows, then the full-resolution tiles around the
   * point, which are exact and arrive a moment later; Rust reads the pick
   * from the image they are cut from (`color_sample`).
   */
  const layers = $derived<LoupeLayer[]>([
    { key: 'shown', url, left: 0, top: 0, width: size.width, height: size.height },
    ...loupeTiles(pixel, size).map((tile) => ({
      key: tile.key,
      url: tileUrl(image.id, 0, tile.x, tile.y),
      left: tile.left,
      top: tile.top,
      width: tile.width,
      height: tile.height,
    })),
  ]);

  function pointIn(event: PointerEvent): Point {
    const box = layer.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  }

  function moveTo(next: Point): void {
    if (next.x !== pixel.x || next.y !== pixel.y) pixel = next;
    away = false;
  }

  function onpointermove(event: PointerEvent): void {
    const under = pixelAt(pointIn(event), view, matrix, size);
    if (under) moveTo(under);
    else away = true;
  }

  // Presses stay here: the viewer would pan or zoom on them.
  function onpointerdown(event: PointerEvent): void {
    event.stopPropagation();
    if (event.button !== 0) return;
    press = { id: event.pointerId, at: pointIn(event) };
  }

  function onpointerup(event: PointerEvent): void {
    event.stopPropagation();
    if (!press || press.id !== event.pointerId) return;
    const start = press.at;
    press = null;
    const at = pointIn(event);
    if (Math.hypot(at.x - start.x, at.y - start.y) >= CLICK_SLOP) return;
    const under = pixelAt(at, view, matrix, size);
    if (!under) return;
    moveTo(under);
    onpick(under);
  }

  /**
   * The pick mode's keys, which the app hands over before its own: an
   * arrow moves the point a pixel (ten with Shift) the way it points on
   * screen, Return picks. Whether the key was one of them.
   */
  export function key(event: KeyboardEvent): boolean {
    if (event.altKey || event.ctrlKey || event.metaKey) return false;
    if (event.key === 'Enter') {
      away = false;
      onpick(pixel);
      return true;
    }
    const next = stepPixel(pixel, event.key, event.shiftKey ? 10 : 1, matrix, size);
    if (!next) return false;
    moveTo(next);
    return true;
  }
</script>

<!-- The eyedropper over the viewer (DESIGN.md §6.10): a crosshair, and the loupe beside the point it takes. -->
<div
  bind:this={layer}
  class="pick"
  role="presentation"
  {onpointermove}
  {onpointerdown}
  {onpointerup}
  onpointercancel={() => (press = null)}
  onpointerleave={() => (away = true)}
  ondblclick={(event) => event.stopPropagation()}
>
  {#if !away}
    <Loupe x={place.x} y={place.y} {layers} transform={loupeTransform(pixel, matrix)} />
  {/if}
</div>

<style>
  .pick {
    position: absolute;
    inset: 0;
    z-index: 3;
    cursor: crosshair;
    touch-action: none;
  }
</style>
