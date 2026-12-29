<script lang="ts">
  import { ChevronsLeftRight, Expand, Scan, ZoomIn, ZoomOut } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';
  import { untrack } from 'svelte';

  import IconButton from '../../lib/design/IconButton.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, type FolderEntry, type OpenedImage } from '../../lib/ipc/api';
  import { defaultOpenDir, rememberOpenPath } from '../../lib/last-dirs';
  import { reducedMotion } from '../../lib/motion';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel, type ActionId } from '../../lib/shortcuts';
  import { showToast } from '../../lib/toast.svelte';
  import { fileName } from '../edit/export';
  import { glide, isMoving, recentSamples, releaseVelocity, type Sample } from '../viewer/inertia';
  import {
    anchorAt,
    clampScale,
    clampView,
    distance,
    midpoint,
    modeView,
    stepScale,
    wheelAction,
    zoomAround,
    zoomPercent,
    type Point,
    type Size,
    type View,
    type ZoomMode,
  } from '../viewer/zoom';
  import CompareBar from './CompareBar.svelte';
  import CompareImage from './CompareImage.svelte';
  import {
    dividerFraction,
    dividerSpan,
    dividerX,
    frameOf,
    imageView,
    paneSize,
    placeIn,
    recenter,
    toPane,
    type CompareLayout,
  } from './compare';

  /** WebKit's trackpad pinch event on macOS; not in the DOM typings. */
  interface GestureEvent extends UIEvent {
    readonly scale: number;
    readonly clientX: number;
    readonly clientY: number;
  }

  interface Props {
    /** The image the viewer shows, which compare starts with at the left. */
    base: OpenedImage;
    /** The image compare starts with at the right. */
    other: OpenedImage;
    /** The open folder's images, which the picker offers. */
    entries: readonly FolderEntry[];
    onpairchange?: (pair: [OpenedImage, OpenedImage]) => void;
    ondone: () => void;
  }

  let { base, other, entries, onpairchange, ondone }: Props = $props();

  // Made each time compare opens, so it starts from the images it was given.
  /** The image at the left or under, and the one at the right or over. */
  let pair = $state.raw<[OpenedImage, OpenedImage]>(untrack(() => [base, other]));
  let layout = $state<CompareLayout>('sideBySide');
  let canvas: HTMLDivElement;
  let divider: HTMLDivElement | undefined = $state();
  let area = $state<Size>({ width: 0, height: 0 });
  let dpr = $state(window.devicePixelRatio || 1);
  /** Where the shared frame sits in each pane; both images follow it. */
  let view = $state<View>({ scale: 1, x: 0, y: 0 });
  /** The mode the view keeps while the panes resize; null after the user zooms or pans. */
  let mode = $state<ZoomMode | null>('fit');
  /** The swipe divider's place, as a fraction of the pane's width. */
  let split = $state(0.5);
  /** The onion skin's opacity of the second image, in percent. */
  let opacity = $state(50);
  /**
   * The display renditions' box in device pixels: the area when compare
   * opened, which is the viewer's canvas, so the first image's rendition is
   * the one the viewer already decoded.
   */
  let rendition = $state<Size | null>(null);
  /** A one-pointer pan, in pane coordinates. */
  let drag = $state<{ x: number; y: number; view: View } | null>(null);
  /** Pointers on the canvas, in pane coordinates, in the order they went down. */
  const pointers = new Map<number, Point>();
  /** A two-finger pinch: the view and finger positions when it started. */
  let pinch: { base: View; from: [Point, Point] } | null = null;
  /** A WebKit trackpad pinch in progress. */
  let gesture: { base: View; anchor: Point } | null = null;
  /** Recent pointer positions of the drag, for the glide after release. */
  let samples: Sample[] = [];
  let glideFrame = 0;
  /** The pointer dragging the divider. */
  let splitting = -1;
  /** Increments per pick so a slow answer for an older one is dropped. */
  let picking = 0;

  const sizes = $derived<[Size, Size]>([sizeOf(pair[0]), sizeOf(pair[1])]);
  const frame = $derived(frameOf(sizes[0], sizes[1]));
  const pane = $derived(paneSize(area, layout));
  const views = $derived<[View, View]>([
    imageView(view, placeIn(sizes[0], frame)),
    imageView(view, placeIn(sizes[1], frame)),
  ]);
  const span = $derived(dividerSpan(view, frame, pane));
  const splitX = $derived(dividerX(split, pane, span));
  const pannable = $derived(
    frame.width * view.scale > pane.width + 0.5 || frame.height * view.scale > pane.height + 0.5,
  );
  const zoom = $derived(view.scale * dpr);
  const key = (id: ActionId) => shortcutLabel(id, settings.value.shortcuts);

  function sizeOf(image: OpenedImage): Size {
    return { width: image.info.width, height: image.info.height };
  }

  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) area = { width: entry.contentRect.width, height: entry.contentRect.height };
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

  // Registered by hand because they must not be passive. WebKit on macOS
  // reports trackpad pinches as gesture events rather than wheel events.
  $effect(() => {
    const gestureStart = ongesturestart as EventListener;
    const gestureChange = ongesturechange as EventListener;
    canvas.addEventListener('wheel', onwheel, { passive: false });
    canvas.addEventListener('gesturestart', gestureStart, { passive: false });
    canvas.addEventListener('gesturechange', gestureChange, { passive: false });
    canvas.addEventListener('gestureend', ongestureend);
    return () => {
      canvas.removeEventListener('wheel', onwheel);
      canvas.removeEventListener('gesturestart', gestureStart);
      canvas.removeEventListener('gesturechange', gestureChange);
      canvas.removeEventListener('gestureend', ongestureend);
    };
  });

  $effect(() => () => stopGlide());

  $effect(() => {
    if (!rendition && area.width > 0 && area.height > 0) {
      rendition = { width: area.width * dpr, height: area.height * dpr };
    }
  });

  /** The pane and frame the view was last placed for. */
  let placed: { pane: Size; frame: Size } | null = null;

  // Another image of another size fits again; a pane that changes size (a
  // layout, the window) keeps the zoom mode, or else the point at its center.
  $effect(() => {
    const nextPane = pane;
    const nextFrame = frame;
    const ratio = dpr;
    untrack(() => {
      if (nextPane.width <= 0 || nextPane.height <= 0) return;
      const last = placed;
      placed = { pane: nextPane, frame: nextFrame };
      if (!last || last.frame.width !== nextFrame.width || last.frame.height !== nextFrame.height) {
        stopGlide();
        mode = mode === 'fill' ? 'fill' : 'fit';
      }
      view =
        mode || !last
          ? modeView(mode ?? 'fit', nextFrame, nextPane, ratio)
          : clampView(recenter(view, last.pane, nextPane), nextFrame, nextPane);
    });
  });

  /** Replaces the second image with the file at `path`; the first image or the second again changes nothing. */
  export async function choose(path: string): Promise<void> {
    if (path === pair[0].path || path === pair[1].path) return;
    const request = ++picking;
    try {
      const image = await api.openImage(path);
      if (request !== picking || image.id === pair[0].id || image.id === pair[1].id) return;
      const next: [OpenedImage, OpenedImage] = [pair[0], image];
      pair = next;
      onpairchange?.(next);
    } catch {
      if (request === picking) showToast(t('compare.openFailed', { name: fileName(path) }));
    }
  }

  /** Picks the second image from any folder through the open dialog. */
  async function chooseFile(): Promise<void> {
    const VIDEO_EXTS = new Set(['mp4', 'm4v', 'mov', 'webm']);
    const extensions = (await api.supportedExtensions()).filter((ext) => !VIDEO_EXTS.has(ext));
    const [path] = await api.dialogOpenFiles({
      multiple: false,
      defaultPath: defaultOpenDir(),
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    if (path) {
      rememberOpenPath(path);
      await choose(path);
    }
  }

  function swap(): void {
    const next: [OpenedImage, OpenedImage] = [pair[1], pair[0]];
    pair = next;
    onpairchange?.(next);
  }

  /** Zooms both images around `anchor` in a pane, its center by default. */
  function zoomTo(scale: number, anchor: Point = { x: pane.width / 2, y: pane.height / 2 }): void {
    stopGlide();
    mode = null;
    view = clampView(zoomAround(view, clampScale(scale, dpr), anchor), frame, pane);
  }

  function canvasPoint(event: { clientX: number; clientY: number }): Point {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function pointIn(event: { clientX: number; clientY: number }): Point {
    return toPane(canvasPoint(event), area, layout);
  }

  function onwheel(event: WheelEvent): void {
    event.preventDefault();
    // WebKit may send wheel events during its own pinch gesture; that one wins.
    if (gesture) return;
    const action = wheelAction(event, pane.height);
    if ('zoom' in action) {
      zoomTo(view.scale * action.zoom, pointIn(event));
    } else if (pannable) {
      stopGlide();
      mode = null;
      view = clampView({ scale: view.scale, x: view.x + action.pan.x, y: view.y + action.pan.y }, frame, pane);
    }
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    stopGlide();
    canvas.setPointerCapture(event.pointerId);
    // Keep drag and pinch pointers in continuous canvas coordinates so crossing
    // the Side-by-Side center seam never teleports the image (#52).
    const at = canvasPoint(event);
    pointers.set(event.pointerId, at);
    if (pointers.size === 2) startPinch();
    else if (pointers.size === 1 && pannable) startDrag(at, event.timeStamp);
  }

  function startDrag(at: Point, time: number): void {
    drag = { x: at.x, y: at.y, view };
    samples = [{ t: time, ...at }];
  }

  function startPinch(): void {
    const [a, b] = [...pointers.values()];
    if (!a || !b) return;
    drag = null;
    pinch = { base: view, from: [a, b] };
  }

  function onpointermove(event: PointerEvent): void {
    if (!pointers.has(event.pointerId)) return;
    const at = canvasPoint(event);
    pointers.set(event.pointerId, at);
    if (pinch) {
      const [a, b] = [...pointers.values()];
      if (!a || !b) return;
      const [from0, from1] = pinch.from;
      const ratio = distance(a, b) / Math.max(1, distance(from0, from1));
      const scale = clampScale(pinch.base.scale * ratio, dpr);
      const midFrom = midpoint(from0, from1);
      const midNow = midpoint(a, b);
      const fromAnchor = toPane(midFrom, area, layout);
      const toAnchor = { x: fromAnchor.x + (midNow.x - midFrom.x), y: fromAnchor.y + (midNow.y - midFrom.y) };
      mode = null;
      view = clampView(anchorAt(pinch.base, scale, fromAnchor, toAnchor), frame, pane);
    } else if (drag) {
      mode = null;
      samples.push({ t: event.timeStamp, ...at });
      if (samples.length > 32) samples = recentSamples(samples, event.timeStamp);
      view = clampView(
        { scale: drag.view.scale, x: drag.view.x + at.x - drag.x, y: drag.view.y + at.y - drag.y },
        frame,
        pane,
      );
    }
  }

  function onpointerup(event: PointerEvent): void {
    if (!pointers.delete(event.pointerId)) return;
    if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
    if (pinch) {
      if (pointers.size < 2) {
        pinch = null;
        // A finger still down keeps panning from where it is.
        const [rest] = [...pointers.values()];
        if (rest && pannable) startDrag(rest, event.timeStamp);
      }
      return;
    }
    if (!drag || pointers.size > 0) return;
    const velocity = releaseVelocity(samples, event.timeStamp);
    drag = null;
    if (event.type === 'pointerup' && isMoving(velocity) && !reducedMotion()) startGlide(velocity);
  }

  /** Keeps a released pan moving and slows it down, stopping at the frame's edges. */
  function startGlide(initial: Point): void {
    let velocity = initial;
    let last = performance.now();
    const step = (now: number) => {
      glideFrame = 0;
      const moved = glide(velocity, Math.max(0, now - last));
      last = now;
      const target = { scale: view.scale, x: view.x + moved.dx, y: view.y + moved.dy };
      const next = clampView(target, frame, pane);
      velocity = {
        x: next.x === target.x ? moved.velocity.x : 0,
        y: next.y === target.y ? moved.velocity.y : 0,
      };
      view = next;
      if (isMoving(velocity)) glideFrame = requestAnimationFrame(step);
    };
    glideFrame = requestAnimationFrame(step);
  }

  function stopGlide(): void {
    cancelAnimationFrame(glideFrame);
    glideFrame = 0;
  }

  function ongesturestart(event: GestureEvent): void {
    event.preventDefault();
    stopGlide();
    gesture = { base: view, anchor: pointIn(event) };
  }

  function ongesturechange(event: GestureEvent): void {
    event.preventDefault();
    if (!gesture) return;
    mode = null;
    const scale = clampScale(gesture.base.scale * event.scale, dpr);
    view = clampView(zoomAround(gesture.base, scale, gesture.anchor), frame, pane);
  }

  function ongestureend(): void {
    gesture = null;
  }

  function ondblclick(event: MouseEvent): void {
    if (mode !== 'fit') return fit();
    zoomTo((zoom < 0.999 ? 1 : 2) / dpr, pointIn(event));
  }

  /** The divider takes hold of the pointer, so dragging it never pans. */
  function onsplitdown(event: PointerEvent): void {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    event.preventDefault();
    divider?.focus();
    splitting = event.pointerId;
    divider?.setPointerCapture(event.pointerId);
  }

  function onsplitmove(event: PointerEvent): void {
    if (event.pointerId !== splitting) return;
    split = dividerFraction(event.clientX - canvas.getBoundingClientRect().left, pane, span);
  }

  function onsplitup(event: PointerEvent): void {
    if (event.pointerId === splitting) splitting = -1;
  }

  /** Arrow keys move the divider by 1 % of the pane (10 % with Shift); Home and End take it to the ends. */
  function onsplitkey(event: KeyboardEvent): void {
    const step = pane.width * (event.shiftKey ? 0.1 : 0.01);
    let x: number;
    switch (event.key) {
      case 'ArrowLeft':
      case 'ArrowDown':
        x = splitX - step;
        break;
      case 'ArrowRight':
      case 'ArrowUp':
        x = splitX + step;
        break;
      case 'Home':
        x = span.min;
        break;
      case 'End':
        x = span.max;
        break;
      default:
        return;
    }
    event.preventDefault();
    split = dividerFraction(x, pane, span);
  }

  /**
   * Each side of the divider shows only its own image, so where one image
   * is narrower than the frame the canvas shows, not the other image.
   */
  function swipeClip(second: boolean): string {
    return second ? `inset(0 0 0 ${splitX}px)` : `inset(0 ${Math.max(0, pane.width - splitX)}px 0 0)`;
  }

  /** The divider's place as a percentage of the pane's width, as read aloud. */
  function percentOf(x: number): number {
    return pane.width > 0 ? Math.round((x / pane.width) * 100) : 50;
  }

  export function zoomIn(): void {
    zoomTo(stepScale(view.scale, 1, dpr));
  }

  export function zoomOut(): void {
    zoomTo(stepScale(view.scale, -1, dpr));
  }

  export function fit(): void {
    setMode('fit');
  }

  /** Fit, or fill when the images already fit (the `0` key and the fit button). */
  export function toggleFit(): void {
    setMode(mode === 'fit' ? 'fill' : 'fit');
  }

  function setMode(next: ZoomMode): void {
    stopGlide();
    mode = next;
    view = modeView(next, frame, pane, dpr);
  }

  export function actualSize(): void {
    zoomTo(1 / dpr);
  }

  function toggleZoom(): void {
    if (zoomPercent(view.scale, dpr) === 100) fit();
    else actualSize();
  }
</script>

<!-- Compare mode (DESIGN.md §6.10, "Compare"): takes over the canvas area while the viewer waits beneath. -->
<div class="compare">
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
    {#if rendition}
      {#each pair as image, index (image.id)}
        {@const second = index === 1}
        <div
          class="pane"
          style:left="{second && layout === 'sideBySide' ? pane.width : 0}px"
          style:width="{pane.width}px"
          style:clip-path={layout === 'swipe' ? swipeClip(second) : undefined}
          style:opacity={second && layout === 'onion' ? opacity / 100 : undefined}
        >
          <CompareImage {image} view={views[second ? 1 : 0]} {pane} {dpr} {rendition} />
        </div>
      {/each}
    {/if}
    {#if layout === 'sideBySide'}
      <div class="seam" style:left="{pane.width}px"></div>
    {/if}
  </div>

  {#if layout === 'swipe'}
    <div
      bind:this={divider}
      class="divider"
      style:left="{splitX}px"
      role="slider"
      tabindex="0"
      aria-label={t('compare.divider')}
      aria-orientation="horizontal"
      aria-valuemin={percentOf(span.min)}
      aria-valuemax={percentOf(span.max)}
      aria-valuenow={percentOf(splitX)}
      aria-valuetext="{percentOf(splitX)}%"
      onpointerdown={onsplitdown}
      onpointermove={onsplitmove}
      onpointerup={onsplitup}
      onpointercancel={onsplitup}
      onkeydown={onsplitkey}
    >
      <span class="knob"><ChevronsLeftRight size={14} strokeWidth={1.5} /></span>
    </div>
  {/if}

  <CompareBar
    {layout}
    first={pair[0]}
    second={pair[1]}
    {entries}
    {opacity}
    onlayout={(next) => (layout = next)}
    onopacity={(next) => (opacity = next)}
    onswap={swap}
    onpick={(path) => void choose(path)}
    onpickfile={() => void chooseFile()}
    {ondone}
  />

  <div class="zoom" role="toolbar" tabindex="-1" aria-label={t('compare.zoom')}>
    <IconButton label={t('viewer.zoomOut')} shortcut={key('zoomOut')} tooltipSide="top" onclick={zoomOut}>
      <ZoomOut size={16} strokeWidth={1.5} />
    </IconButton>
    <Tooltip.Root>
      <Tooltip.Trigger onclick={toggleZoom} aria-label={t('viewer.zoomLevel', { percent: zoomPercent(view.scale, dpr) })}>
        {#snippet child({ props })}
          <button {...props} type="button" class="readout tabular">{zoomPercent(view.scale, dpr)}%</button>
        {/snippet}
      </Tooltip.Trigger>
      <TooltipContent text={t('viewer.actualSize')} shortcut={key('actualSize')} side="top" />
    </Tooltip.Root>
    <IconButton label={t('viewer.zoomIn')} shortcut={key('zoomIn')} tooltipSide="top" onclick={zoomIn}>
      <ZoomIn size={16} strokeWidth={1.5} />
    </IconButton>
    <IconButton
      label={mode === 'fit' ? t('viewer.fill') : t('viewer.fit')}
      shortcut={key('fit')}
      tooltipSide="top"
      onclick={toggleFit}
    >
      {#if mode === 'fit'}<Expand size={16} strokeWidth={1.5} />{:else}<Scan size={16} strokeWidth={1.5} />{/if}
    </IconButton>
  </div>
</div>

<style>
  /* Over the viewer and OCR's bar, under the title bar in full screen. */
  .compare {
    position: absolute;
    inset: 0;
    z-index: 10;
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

  .pane {
    position: absolute;
    top: 0;
    bottom: 0;
    overflow: hidden;
  }

  .seam {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    margin-left: -0.5px;
    background: var(--border);
    pointer-events: none;
  }

  /* A wide, invisible grip around a hairline, so the divider is easy to take hold of. */
  .divider {
    position: absolute;
    top: 0;
    bottom: 0;
    display: grid;
    place-items: center;
    width: var(--control-height);
    transform: translateX(-50%);
    cursor: ew-resize;
    touch-action: none;
  }

  .divider::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 2px;
    margin-left: -1px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
  }

  .divider:focus-visible {
    outline: none;
  }

  .knob {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--control-height);
    height: var(--control-height);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text-secondary);
  }

  .divider:focus-visible .knob {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .zoom {
    position: absolute;
    left: 50%;
    bottom: var(--space-5);
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
  }

  .zoom:focus {
    outline: none;
  }

  .readout {
    min-width: 52px;
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .readout:hover {
    background: var(--fill-hover);
  }

  .readout:active {
    background: var(--fill-pressed);
  }
</style>
