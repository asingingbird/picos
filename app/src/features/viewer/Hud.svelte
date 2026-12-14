<script module lang="ts">
  import type { HudPlace } from './hud';

  /** Where the HUD was dragged in the viewer, kept for the rest of the session. */
  let lastPlace: HudPlace | null = null;
</script>

<script lang="ts">
  import { ChevronLeft, ChevronRight, Expand, GripVertical, RotateCw, Scan, ZoomIn, ZoomOut } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';
  import { onMount, tick } from 'svelte';

  import IconButton from '../../lib/design/IconButton.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { reducedMotion } from '../../lib/motion';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel, type ActionId } from '../../lib/shortcuts';
  import { clampHudPlace, HUD_DRAG_THRESHOLD, pointInRect, recenterOffset } from './hud';

  interface Props {
    visible: boolean;
    zoomPercent: number;
    canPrevious: boolean;
    canNext: boolean;
    onprevious: () => void;
    onnext: () => void;
    onzoomin: () => void;
    onzoomout: () => void;
    /** The image fits the window, so the fit button fills it instead. */
    fitted: boolean;
    /** Fits the image, or fills the window when it already fits. */
    ontogglefit: () => void;
    /** Toggles between fit and 100 %. */
    ontogglezoom: () => void;
    /** Jumps directly to `percent` % when the user right-clicks the readout and types a number. */
    onzoompercent?: (percent: number) => void;
    /** Turns the view a quarter clockwise. */
    onturn: () => void;
    /** Off while an edit tool holds the image. */
    canTurn: boolean;
    onhoverchange: (hovering: boolean) => void;
    /** Fired after double-clicking the HUD returns it to bottom-center. */
    onrecenter?: () => void;
  }

  let {
    visible,
    zoomPercent,
    canPrevious,
    canNext,
    onprevious,
    onnext,
    onzoomin,
    onzoomout,
    fitted,
    ontogglefit,
    ontogglezoom,
    onzoompercent,
    onturn,
    canTurn,
    onhoverchange,
    onrecenter,
  }: Props = $props();

  const icon = { size: 16, strokeWidth: 1.5 };
  const key = (id: ActionId) => shortcutLabel(id, settings.value.shortcuts);

  let hud: HTMLDivElement;
  /** The HUD's top-left in the viewer once dragged; null while centered at the bottom. */
  let place = $state.raw(lastPlace);
  let dragging = $state(false);
  let recentering = $state(false);
  let gripTipOpen = $state(false);
  let recenterAnim: Animation | null = null;
  /** Where in the HUD the pointer took hold, and whether it moved past the drag threshold. */
  let grip = { id: -1, x: 0, y: 0, startX: 0, startY: 0, moved: false };

  let editingZoom = $state(false);
  let draftZoom = $state('');
  let zoomInput = $state<HTMLInputElement>();

  function inside(x: number, y: number): HudPlace {
    const frame = hud.offsetParent;
    if (!(frame instanceof HTMLElement)) return { x, y };
    return clampHudPlace(
      { x, y },
      { width: hud.offsetWidth, height: hud.offsetHeight },
      { width: frame.clientWidth, height: frame.clientHeight },
    );
  }

  // Keep a dragged HUD wholly inside the viewer when the window resizes or a side panel opens.
  onMount(() => {
    const observer = new ResizeObserver(() => {
      if (!place) return;
      const kept = inside(place.x, place.y);
      if (kept.x !== place.x || kept.y !== place.y) {
        place = kept;
        lastPlace = kept;
      }
    });
    observer.observe(hud);
    if (hud.offsetParent) observer.observe(hud.offsetParent);
    return () => {
      observer.disconnect();
      recenterAnim?.cancel();
    };
  });

  function ondown(event: PointerEvent): void {
    if (event.button !== 0 || (event.target instanceof Element && event.target.closest('button, input'))) return;
    const box = hud.getBoundingClientRect();
    if (recenterAnim) {
      // Catch a mid-flight recenter at its live on-screen position.
      const frame = hud.offsetParent;
      recenterAnim.cancel();
      recenterAnim = null;
      recentering = false;
      if (frame instanceof HTMLElement) {
        const origin = frame.getBoundingClientRect();
        place = inside(
          box.left - origin.left - frame.clientLeft,
          box.top - origin.top - frame.clientTop,
        );
      }
    }
    grip = {
      id: event.pointerId,
      x: event.clientX - box.left,
      y: event.clientY - box.top,
      startX: event.clientX,
      startY: event.clientY,
      moved: false,
    };
    hud.setPointerCapture(event.pointerId);
    event.preventDefault();
  }

  function onmove(event: PointerEvent): void {
    const frame = hud.offsetParent;
    if (event.pointerId !== grip.id || !(frame instanceof HTMLElement)) return;
    if (!grip.moved) {
      if (Math.hypot(event.clientX - grip.startX, event.clientY - grip.startY) < HUD_DRAG_THRESHOLD) return;
      grip.moved = true;
      dragging = true;
      gripTipOpen = false;
    }
    const origin = frame.getBoundingClientRect();
    place = inside(
      event.clientX - grip.x - origin.left - frame.clientLeft,
      event.clientY - grip.y - origin.top - frame.clientTop,
    );
  }

  function onup(event: PointerEvent): void {
    if (event.pointerId !== grip.id) return;
    if (grip.moved) lastPlace = place;
    dragging = false;
    grip.id = -1;
  }

  async function ondblclick(event: MouseEvent): Promise<void> {
    if (event.target instanceof Element && event.target.closest('button, input')) return;
    if (place === null) return;
    const before = hud.getBoundingClientRect();
    recenterAnim?.cancel();
    recenterAnim = null;
    recentering = true;
    place = null;
    lastPlace = null;
    gripTipOpen = false;
    onrecenter?.();
    await tick();
    const after = hud.getBoundingClientRect();
    if (!pointInRect(event.clientX, event.clientY, after)) onhoverchange(false);
    const delta = recenterOffset(before, after);
    if (reducedMotion() || (Math.abs(delta.x) <= 0.5 && Math.abs(delta.y) <= 0.5)) {
      recentering = false;
      return;
    }
    const anim = hud.animate(
      [
        { transform: `translate(calc(-50% + ${delta.x}px), ${delta.y}px)` },
        { transform: 'translate(-50%, 0)' },
      ],
      { duration: 220, easing: 'cubic-bezier(0.2, 0, 0, 1)' },
    );
    recenterAnim = anim;
    const finish = () => {
      if (recenterAnim === anim) {
        recenterAnim = null;
        recentering = false;
      }
    };
    anim.onfinish = finish;
    anim.oncancel = finish;
  }

  async function openZoomInput(event: MouseEvent): Promise<void> {
    if (!onzoompercent) return;
    event.preventDefault();
    event.stopPropagation();
    draftZoom = String(zoomPercent);
    editingZoom = true;
    await tick();
    zoomInput?.focus();
    zoomInput?.select();
  }

  function commitZoom(): void {
    if (!editingZoom) return;
    editingZoom = false;
    const parsed = Number.parseFloat(draftZoom.replace(/%/g, '').replace(',', '.').trim());
    if (Number.isFinite(parsed) && parsed > 0) onzoompercent?.(parsed);
  }

  function onzoomkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      commitZoom();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      editingZoom = false;
    }
  }
</script>

<div
  bind:this={hud}
  class="hud"
  class:visible={visible || editingZoom || dragging}
  class:placed={place !== null}
  class:dragging
  class:recentering
  style:left={place ? `${place.x}px` : undefined}
  style:top={place ? `${place.y}px` : undefined}
  role="toolbar"
  tabindex="-1"
  onpointerenter={() => onhoverchange(true)}
  onpointerleave={() => onhoverchange(false)}
  onpointerdown={ondown}
  onpointermove={onmove}
  onpointerup={onup}
  onpointercancel={onup}
  {ondblclick}
>
  <Tooltip.Root bind:open={gripTipOpen} disabled={dragging}>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <span {...props} class="grip" aria-label={t('viewer.hudDrag')}>
          <GripVertical size={14} strokeWidth={1.5} />
        </span>
      {/snippet}
    </Tooltip.Trigger>
    <TooltipContent text={t('viewer.hudDrag')} side="top" />
  </Tooltip.Root>
  <IconButton shape="round" label={t('viewer.previous')} shortcut={key('previous')} tooltipSide="top" disabled={!canPrevious} onclick={onprevious}>
    <ChevronLeft {...icon} />
  </IconButton>
  <span class="separator"></span>
  <IconButton shape="round" label={t('viewer.zoomOut')} shortcut={key('zoomOut')} tooltipSide="top" onclick={onzoomout}>
    <ZoomOut {...icon} />
  </IconButton>
  {#if editingZoom}
    <input
      bind:this={zoomInput}
      type="text"
      inputmode="decimal"
      class="readout-input tabular"
      aria-label={t('viewer.zoomInput')}
      bind:value={draftZoom}
      onkeydown={onzoomkeydown}
      onblur={commitZoom}
      onpointerdown={(event) => event.stopPropagation()}
    />
  {:else}
    <Tooltip.Root>
      <Tooltip.Trigger
        onclick={ontogglezoom}
        oncontextmenu={openZoomInput}
        aria-label={t('viewer.zoomLevel', { percent: zoomPercent })}
      >
        {#snippet child({ props })}
          <button {...props} type="button" class="readout tabular">{zoomPercent}%</button>
        {/snippet}
      </Tooltip.Trigger>
      <TooltipContent text={t('viewer.zoomTooltip')} shortcut={key('actualSize')} side="top" />
    </Tooltip.Root>
  {/if}
  <IconButton shape="round" label={t('viewer.zoomIn')} shortcut={key('zoomIn')} tooltipSide="top" onclick={onzoomin}>
    <ZoomIn {...icon} />
  </IconButton>
  <IconButton shape="round" label={fitted ? t('viewer.fill') : t('viewer.fit')} shortcut={key('fit')} tooltipSide="top" onclick={ontogglefit}>
    {#if fitted}<Expand {...icon} />{:else}<Scan {...icon} />{/if}
  </IconButton>
  <IconButton
    shape="round"
    label={t('action.rotateRight')}
    shortcut={key('rotateRight')}
    tooltipSide="top"
    disabled={!canTurn}
    onclick={onturn}
  >
    <RotateCw {...icon} />
  </IconButton>
  <span class="separator"></span>
  <IconButton shape="round" label={t('viewer.next')} shortcut={key('next')} tooltipSide="top" disabled={!canNext} onclick={onnext}>
    <ChevronRight {...icon} />
  </IconButton>
</div>

<style>
  .hud {
    position: absolute;
    left: 50%;
    bottom: var(--space-5);
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    opacity: 0;
    pointer-events: none;
    transform: translate(-50%, calc(6px * var(--motion)));
    cursor: grab;
    touch-action: none;
    transition:
      opacity var(--duration-medium) var(--ease),
      transform var(--duration-medium) var(--ease);
  }

  /* Keyboard focus inside shows it too, so a focused control is never
     invisible. The buttons belong to IconButton, hence `:global`. */
  .visible,
  .hud:has(:global(:focus-visible)) {
    opacity: 1;
    pointer-events: auto;
    transform: translate(-50%, 0);
  }

  .hud.placed {
    bottom: auto;
    transform: translateY(calc(6px * var(--motion)));
  }

  .hud.placed.visible,
  .hud.placed:has(:global(:focus-visible)) {
    transform: translateY(0);
  }

  .hud.dragging {
    cursor: grabbing;
    transition: none;
  }

  /* During FLIP recentering, Web Animations drives `transform` directly so the
     CSS `transform` transition does not fight or shift the measured target. */
  .hud.recentering {
    transition: opacity var(--duration-medium) var(--ease);
  }

  .hud :global(button) {
    cursor: default;
  }

  .hud :global(input) {
    cursor: text;
  }

  .grip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: calc(var(--control-height) - 4px);
    padding-left: calc(6px * var(--ui-scale));
    padding-right: calc(2px * var(--ui-scale));
    color: var(--text-tertiary);
    transition: color var(--duration-fast) var(--ease);
  }

  .grip:hover {
    color: var(--text-secondary);
  }

  .separator {
    width: 1px;
    height: 16px;
    margin: 0 var(--space-1);
    background: var(--border);
  }

  .readout {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: calc(52px * var(--ui-scale));
    height: calc(var(--control-height) - 4px);
    padding: 0 calc(10px * var(--ui-scale));
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-pill);
    background: var(--surface-well);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 600;
    line-height: 1;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease);
  }

  .readout:hover {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  .readout:active {
    background: var(--fill-pressed);
  }

  .readout-input {
    width: calc(60px * var(--ui-scale));
    height: calc(var(--control-height) - 4px);
    padding: 0 calc(8px * var(--ui-scale));
    border: 1px solid var(--accent-text);
    border-radius: var(--radius-pill);
    background: var(--surface-card);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 600;
    text-align: center;
    outline: none;
  }
</style>
