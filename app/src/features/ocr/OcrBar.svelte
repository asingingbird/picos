<script module lang="ts">
  import type { HudPlace } from '../viewer/hud';

  /** Where the bar was dragged and whether its text showed, kept for the rest of the session. */
  let lastPlace: HudPlace | null = null;
  let lastShowText = false;
</script>

<script lang="ts">
  import { GripVertical, ScanText } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';
  import { onMount, tick } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import { Copied } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { OcrDocument } from '../../lib/ipc/api';
  import { reducedMotion } from '../../lib/motion';
  import { clampHudPlace, HUD_DRAG_THRESHOLD, recenterOffset } from '../viewer/hud';
  import { documentText } from './text-layer';

  interface Props {
    /** What OCR read; null while it still reads, when the bar offers only Done. */
    result: OcrDocument | null;
    /** Copies `text`; resolves whether it did. */
    oncopy: (text: string) => Promise<boolean>;
    ondone: () => void;
  }

  let { result, oncopy, ondone }: Props = $props();

  const copied = new Copied<'all'>();

  async function copyAll(document: OcrDocument): Promise<void> {
    if (await oncopy(documentText(document))) copied.show('all');
  }

  let bar: HTMLDivElement;
  /** The bar's top-left in the canvas area once dragged; null while it sits centered at the top. */
  let place = $state.raw(lastPlace);
  let showText = $state(lastShowText);
  let dragging = $state(false);
  let gripTipOpen = $state(false);
  let recenterAnim: Animation | null = null;
  /** Where in the bar the pointer took hold, and whether it moved past the drag threshold. */
  let grip = { id: -1, x: 0, y: 0, startX: 0, startY: 0, moved: false };

  const expanded = $derived(result !== null && showText);
  const text = $derived(expanded && result ? documentText(result) : '');

  /** `x, y` moved as little as keeps the whole bar inside the canvas area. */
  function inside(x: number, y: number): HudPlace {
    const frame = bar.offsetParent;
    if (!(frame instanceof HTMLElement)) return { x, y };
    return clampHudPlace(
      { x, y },
      { width: bar.offsetWidth, height: bar.offsetHeight },
      { width: frame.clientWidth, height: frame.clientHeight },
    );
  }

  // A smaller window, a panel opening beside, or the text showing keeps the bar inside.
  onMount(() => {
    const observer = new ResizeObserver(() => {
      if (!place) return;
      const kept = inside(place.x, place.y);
      if (kept.x !== place.x || kept.y !== place.y) {
        place = kept;
        lastPlace = kept;
      }
    });
    observer.observe(bar);
    if (bar.offsetParent) observer.observe(bar.offsetParent);
    return () => {
      observer.disconnect();
      recenterAnim?.cancel();
    };
  });

  /** A press on the bar, off its buttons and text, takes hold of it. */
  function ondown(event: PointerEvent): void {
    if (event.button !== 0 || (event.target instanceof Element && event.target.closest('button, textarea'))) return;
    const box = bar.getBoundingClientRect();
    if (recenterAnim) {
      // Catch a mid-flight recenter at its live on-screen position.
      const frame = bar.offsetParent;
      recenterAnim.cancel();
      recenterAnim = null;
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
    bar.setPointerCapture(event.pointerId);
    event.preventDefault();
  }

  function onmove(event: PointerEvent): void {
    const frame = bar.offsetParent;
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
    if (event.target instanceof Element && event.target.closest('button, textarea')) return;
    if (place === null) return;
    const before = bar.getBoundingClientRect();
    recenterAnim?.cancel();
    recenterAnim = null;
    place = null;
    lastPlace = null;
    gripTipOpen = false;
    await tick();
    const after = bar.getBoundingClientRect();
    const delta = recenterOffset(before, after);
    if (reducedMotion() || (Math.abs(delta.x) <= 0.5 && Math.abs(delta.y) <= 0.5)) return;
    const anim = bar.animate(
      [
        { transform: `translate(calc(-50% + ${delta.x}px), ${delta.y}px)` },
        { transform: 'translateX(-50%)' },
      ],
      { duration: 220, easing: 'cubic-bezier(0.2, 0, 0, 1)' },
    );
    recenterAnim = anim;
    const finish = () => {
      if (recenterAnim === anim) recenterAnim = null;
    };
    anim.onfinish = finish;
    anim.oncancel = finish;
  }

  function toggleText(): void {
    showText = !showText;
    lastShowText = showText;
  }

  /** Escape in the text hides the layer, as it does everywhere else. */
  function ontextkey(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    ondone();
  }
</script>

<!-- Floats over the image while its text layer shows; drag it off the text it covers (DESIGN.md §6.9). -->
<div
  bind:this={bar}
  class="bar"
  class:expanded
  class:placed={place !== null}
  class:dragging
  style:left={place ? `${place.x}px` : undefined}
  style:top={place ? `${place.y}px` : undefined}
  role="toolbar"
  tabindex="-1"
  aria-label={t('ocr.title')}
  onpointerdown={ondown}
  onpointermove={onmove}
  onpointerup={onup}
  onpointercancel={onup}
  {ondblclick}
>
  <div class="row">
    <Tooltip.Root bind:open={gripTipOpen} disabled={dragging}>
      <Tooltip.Trigger>
        {#snippet child({ props })}
          <span {...props} class="grip" role="img" aria-label={t('viewer.hudDrag')}>
            <GripVertical size={14} strokeWidth={1.5} />
          </span>
        {/snippet}
      </Tooltip.Trigger>
      <TooltipContent text={t('viewer.hudDrag')} side="bottom" />
    </Tooltip.Root>
    <span class="label" aria-live="polite">
      <ScanText size={15} strokeWidth={1.5} />
      <span>{t(result ? 'ocr.title' : 'ocr.reading')}</span>
      {#if result}
        <span class="picos-pill-badge accent tabular">{result.lines.length}</span>
      {/if}
    </span>
    <span class="separator" aria-hidden="true"></span>
    <div class="actions">
      {#if result}
        {@const document = result}
        <Button size="sm" aria-expanded={showText} aria-controls="ocr-text" onclick={toggleText}>
          <span class="stable-label">
            <span class="slot" class:hidden={showText} aria-hidden={showText || undefined}>{t('ocr.showText')}</span>
            <span class="slot" class:hidden={!showText} aria-hidden={!showText || undefined}>{t('ocr.hideText')}</span>
          </span>
        </Button>
        <Button size="sm" onclick={() => void copyAll(document)}>
          <CopyIcon copied={copied.is('all')} size={14} strokeWidth={1.75} />
          <span class="stable-label">
            <span class="slot" class:hidden={copied.is('all')} aria-hidden={copied.is('all') || undefined}>{t('ocr.copyAll')}</span>
            <span class="slot" class:hidden={!copied.is('all')} aria-hidden={!copied.is('all') || undefined}>{t('copy.copied')}</span>
          </span>
        </Button>
      {/if}
      <Button variant="primary" size="sm" onclick={ondone}>{t('ocr.done')}</Button>
    </div>
  </div>
  {#if expanded}
    <textarea
      id="ocr-text"
      class="text"
      readonly
      spellcheck="false"
      aria-label={t('ocr.text')}
      value={text}
      onkeydown={ontextkey}
    ></textarea>
  {/if}
</div>

<style>
  .bar {
    position: absolute;
    top: var(--space-3);
    left: 50%;
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: calc(10px * var(--ui-scale));
    width: max-content;
    max-width: calc(100% - var(--space-4));
    padding: calc(6px * var(--ui-scale)) calc(10px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--ui-scale));
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
    cursor: grab;
    touch-action: none;
  }

  /* Only bottom padding changes when Show Text opens, so the top row never shifts. */
  .bar.expanded {
    padding-bottom: calc(10px * var(--ui-scale));
  }

  .bar.placed {
    transform: none;
  }

  .bar.dragging {
    cursor: grabbing;
  }

  .bar:focus {
    outline: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--ui-scale));
  }

  .grip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: calc(var(--control-height) - 2px);
    padding: 0 calc(2px * var(--ui-scale));
    color: var(--text-tertiary);
    transition: color var(--duration-fast) var(--ease);
  }

  .grip:hover {
    color: var(--text-secondary);
  }

  .label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: calc(8px * var(--ui-scale));
    padding-right: calc(2px * var(--ui-scale));
    color: var(--text-secondary);
    font: var(--text-headline);
    white-space: nowrap;
  }

  .separator {
    width: 1px;
    height: 16px;
    background: var(--border);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--ui-scale));
  }

  .bar :global(button) {
    cursor: default;
  }

  .bar :global(.button) {
    height: calc(28px * var(--ui-scale));
    padding: 0 calc(12px * var(--ui-scale));
    border-radius: var(--radius-control);
  }

  /* Stack both states of a toggling label in one grid cell so the button
     keeps the wider label's width across locales and UI scales. */
  .stable-label {
    display: inline-grid;
    place-items: center;
  }

  .slot {
    grid-area: 1 / 1;
  }

  .slot.hidden {
    visibility: hidden;
  }

  .text {
    display: block;
    width: 100%;
    min-width: 0;
    height: min(calc(200px * var(--ui-scale)), 40vh);
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text);
    font: var(--text-body);
    white-space: pre-wrap;
    resize: none;
    scrollbar-width: thin;
    cursor: text;
    user-select: text;
    -webkit-user-select: text;
  }
</style>
