<script lang="ts">
  import { onMount } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import { api, type CaptureOverlay, type CaptureWindow, type Point, type Rect } from '../../lib/ipc/api';
  import { fullUrl } from '../../lib/ipc/protocol';
  import { chordLabel } from '../../lib/shortcuts';
  import Loupe from '../color/Loupe.svelte';
  import { framePixel, loupePlace, loupeTransform, stepPixel } from '../color/pick';
  import { orientationMatrix, UPRIGHT } from '../viewer/orientation';
  import { isClick, region, windowAt } from './selection';

  /** The monitor's frozen frame and its windows; null until they arrive. */
  let overlay = $state<CaptureOverlay | null>(null);
  let viewport = $state({ width: window.innerWidth, height: window.innerHeight });
  /** Where the pointer is, in frame pixels. */
  let pointer = $state<Point | null>(null);
  let drag = $state<{ start: Point; pointerId: number } | null>(null);
  let finishing = false;
  let surface: HTMLDivElement;

  /** Frame pixels per CSS pixel: the monitor's scale, read from the frame itself. */
  const scale = $derived(overlay ? overlay.width / viewport.width : 1);

  /** A color pick (DESIGN.md §6.10): a loupe follows the pointer, and a click takes one pixel. */
  const picking = $derived(overlay?.purpose === 'pickColor');
  const frameSize = $derived(overlay && { width: overlay.width, height: overlay.height });
  /** The frame as the loupe draws it: upright, as it is. */
  const upright = $derived(frameSize && orientationMatrix(UPRIGHT, frameSize));
  /** The frame pixel a click or Return picks: the pointer's, or where the arrow keys moved it. */
  let pixel = $state<Point | null>(null);

  /** What a click or Return would take now: the region dragged, the window under the pointer, or the screen. */
  const target = $derived.by((): { rect: Rect; window: CaptureWindow | null } | null => {
    if (!overlay) return null;
    if (drag && pointer && !isClick(drag.start, pointer)) {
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
      (info) => (overlay = info),
      () => void api.cancelCapture(),
    );
    return () => window.removeEventListener('resize', resize);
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
    if (picking && frameSize) pixel = framePixel({ x: event.clientX, y: event.clientY }, scale, frameSize);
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
    <img class="frame" src={fullUrl(overlay.frame)} alt="" draggable="false" onload={() => void api.showOverlay()} />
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
    {#if picking && pixel && upright}
      <Loupe
        {...loupePlace({ x: (pixel.x + 0.5) / scale, y: (pixel.y + 0.5) / scale }, viewport)}
        layers={[
          { key: 'frame', url: fullUrl(overlay.frame), left: 0, top: 0, width: overlay.width, height: overlay.height },
        ]}
        transform={loupeTransform(pixel, upright)}
      />
    {/if}
    {#if !drag}
      <p class="hint">
        {overlay.purpose === 'pickColor'
          ? t('color.screenHint', { enter: chordLabel('Enter') })
          : t(overlay.purpose === 'scanQr' ? 'capture.scanHint' : 'capture.hint')}
      </p>
    {/if}
  {/if}
</div>

<style>
  :global(html),
  :global(body) {
    margin: 0;
    overflow: hidden;
    background: #000000;
  }

  .overlay {
    position: fixed;
    inset: 0;
    cursor: crosshair;
    user-select: none;
    touch-action: none;
  }

  .frame {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  /* Everything but the target is dimmed by the target's own shadow. */
  .target {
    position: absolute;
    box-sizing: border-box;
    border: 2px solid var(--accent);
    box-shadow: 0 0 0 100vmax rgba(0, 0, 0, 0.4);
    pointer-events: none;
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
