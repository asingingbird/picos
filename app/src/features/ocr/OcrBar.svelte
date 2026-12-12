<script module lang="ts">
  /** Where the bar was dragged and whether its text showed, kept for the rest of the session. */
  let lastPlace: { x: number; y: number } | null = null;
  let lastShowText = false;
</script>

<script lang="ts">
  import { GripVertical, ScanText } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import { Copied } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { OcrDocument } from '../../lib/ipc/api';
  import { allText, copiedText } from './text-layer';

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
    if (await oncopy(copiedText(allText(document)))) copied.show('all');
  }

  let bar: HTMLDivElement;
  /** The bar's top-left in the canvas area once dragged; null while it sits centered at the top. */
  let place = $state.raw(lastPlace);
  let showText = $state(lastShowText);
  let dragging = $state(false);
  /** Where in the bar the pointer took hold. */
  let grip = { id: -1, x: 0, y: 0 };

  const text = $derived(result && showText ? copiedText(allText(result)) : '');

  /** `x, y` moved as little as keeps the whole bar inside the canvas area. */
  function inside(x: number, y: number): { x: number; y: number } {
    const frame = bar.offsetParent;
    if (!(frame instanceof HTMLElement)) return { x, y };
    return {
      x: Math.min(Math.max(x, 0), Math.max(0, frame.clientWidth - bar.offsetWidth)),
      y: Math.min(Math.max(y, 0), Math.max(0, frame.clientHeight - bar.offsetHeight)),
    };
  }

  // A smaller window, a panel opening beside, or the text showing keeps the bar inside.
  onMount(() => {
    const observer = new ResizeObserver(() => {
      if (!place) return;
      const kept = inside(place.x, place.y);
      if (kept.x !== place.x || kept.y !== place.y) place = kept;
    });
    observer.observe(bar);
    if (bar.offsetParent) observer.observe(bar.offsetParent);
    return () => observer.disconnect();
  });

  /** A press on the bar, off its buttons and text, takes hold of it. */
  function ondown(event: PointerEvent): void {
    if (event.button !== 0 || (event.target instanceof Element && event.target.closest('button, textarea'))) return;
    const box = bar.getBoundingClientRect();
    grip = { id: event.pointerId, x: event.clientX - box.left, y: event.clientY - box.top };
    bar.setPointerCapture(event.pointerId);
    dragging = true;
    event.preventDefault();
  }

  function onmove(event: PointerEvent): void {
    const frame = bar.offsetParent;
    if (!dragging || event.pointerId !== grip.id || !(frame instanceof HTMLElement)) return;
    const origin = frame.getBoundingClientRect();
    place = inside(
      event.clientX - grip.x - origin.left - frame.clientLeft,
      event.clientY - grip.y - origin.top - frame.clientTop,
    );
  }

  function onup(event: PointerEvent): void {
    if (!dragging || event.pointerId !== grip.id) return;
    dragging = false;
    lastPlace = place;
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
>
  <div class="row">
    <span class="grip" aria-hidden="true"><GripVertical size={14} strokeWidth={1.5} /></span>
    <span class="label" aria-live="polite">
      <ScanText size={15} strokeWidth={1.5} />
      <span>{t(result ? 'ocr.title' : 'ocr.reading')}</span>
      {#if result}
        <span class="picos-pill-badge accent tabular">{result.lines.length}</span>
      {/if}
    </span>
    {#if result}
      {@const document = result}
      <Button size="sm" aria-expanded={showText} aria-controls="ocr-text" onclick={toggleText}>
        {t(showText ? 'ocr.hideText' : 'ocr.showText')}
      </Button>
      <Button size="sm" onclick={() => void copyAll(document)}>
        <CopyIcon copied={copied.is('all')} size={14} strokeWidth={1.75} />
        {t(copied.is('all') ? 'copy.copied' : 'ocr.copyAll')}
      </Button>
    {/if}
    <Button variant="primary" size="sm" onclick={ondone}>{t('ocr.done')}</Button>
  </div>
  {#if result && showText}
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
    gap: var(--space-2);
    width: max-content;
    max-width: calc(100% - var(--space-4));
    padding: calc(5px * var(--ui-scale)) var(--space-2);
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--ui-scale));
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
    cursor: grab;
    touch-action: none;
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
    gap: var(--space-2);
  }

  .grip {
    display: grid;
    place-items: center;
    margin-right: calc(var(--space-1) * -1);
    color: var(--text-tertiary);
  }

  .label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    padding-right: var(--space-1);
    color: var(--text-secondary);
    font: var(--text-headline);
    white-space: nowrap;
  }

  .bar :global(button) {
    cursor: default;
  }

  .text {
    display: block;
    width: 100%;
    min-width: min(calc(320px * var(--ui-scale)), calc(100vw - var(--space-8)));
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
