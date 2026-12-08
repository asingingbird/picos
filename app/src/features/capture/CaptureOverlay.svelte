<script lang="ts">
  import { onMount } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import { api, type CaptureOverlay, type CaptureWindow, type Point, type Rect } from '../../lib/ipc/api';
  import { fullUrl } from '../../lib/ipc/protocol';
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
  }

  function onpointerup(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    pointer = toFrame(event);
    const chosen = target;
    drag = null;
    if (chosen) finish(chosen.rect);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      void api.cancelCapture();
    } else if (event.key === 'Enter' && overlay) {
      event.preventDefault();
      finish(target?.rect ?? { x: 0, y: 0, width: overlay.width, height: overlay.height });
    }
  }
</script>

<svelte:window {onkeydown} />

<!-- One monitor's capture overlay (DESIGN.md §6.5): its frozen frame, dimmed
     but for what a click takes, which is a dragged region, the window under
     the pointer, or the whole screen. -->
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
    {#if shown && target}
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
    {#if !drag}
      <p class="hint">{t(overlay.purpose === 'scanQr' ? 'capture.scanHint' : 'capture.hint')}</p>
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
    padding: 2px 6px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.7);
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
    padding: 8px 14px;
    transform: translateX(-50%);
    border-radius: var(--radius-popover);
    background: rgba(0, 0, 0, 0.72);
    color: #ffffff;
    font: var(--text-body);
    pointer-events: none;
  }
</style>
