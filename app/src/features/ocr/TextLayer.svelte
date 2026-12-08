<script lang="ts">
  import { Copy } from '@lucide/svelte';
  import { onDestroy } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import type { OcrDocument } from '../../lib/ipc/api';
  import { blockBounds, drawOrder, groupPieces, lineBox } from './text-layer';

  interface Props {
    /** What OCR read, in pixels of the image the viewer shows. */
    result: OcrDocument;
    /** The image's CSS transform, so the text sits on it at every zoom and turn. */
    transform: string;
    /** CSS pixels per image pixel, to keep the copy button its own size. */
    scale: number;
    /** Copies text grouped by block (`text-layer.ts`: `groupPieces`, then `copiedText`). */
    oncopy: (blocks: string[][]) => void;
  }

  let { result, transform, scale, oncopy }: Props = $props();

  /** The font size, as a share of a line's box: the box has room above and below the text. */
  const FONT_SHARE = 0.78;
  /** How long the copy button stays after the pointer leaves a block, to reach it. */
  const LINGER_MS = 500;

  let root: HTMLDivElement;
  const spans: HTMLSpanElement[] = [];
  let hovered = $state<number | null>(null);
  let lingering: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(lingering));

  const order = $derived(drawOrder(result));
  const boxes = $derived(result.lines.map(lineBox));
  const family = getComputedStyle(document.documentElement).getPropertyValue('--font-ui');
  const measure = document.createElement('canvas').getContext('2d');

  /** How much to stretch a line's text along it so it spans its box. */
  const stretches = $derived(
    result.lines.map((line, index) => {
      const box = boxes[index]!;
      if (!measure || box.height <= 0) return 1;
      measure.font = `400 ${box.height * FONT_SHARE}px ${family}`;
      const width = measure.measureText(line.text).width;
      return width > 0 ? box.length / width : 1;
    }),
  );

  const bounds = $derived(hovered === null ? null : blockBounds(result, hovered));

  function enter(block: number): void {
    clearTimeout(lingering);
    if (block >= 0) hovered = block;
  }

  function leave(): void {
    clearTimeout(lingering);
    lingering = setTimeout(() => (hovered = null), LINGER_MS);
  }

  /** The selected part of each drawn line's text, or null for lines outside the selection. */
  function selectedPieces(): (string | null)[] | null {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
    const range = selection.getRangeAt(0);
    if (!root.contains(range.commonAncestorContainer)) return null;
    return order.map((_, index) => {
      const span = spans[index];
      const text = span?.firstChild;
      if (!span || !text || !range.intersectsNode(span)) return null;
      const content = text.textContent ?? '';
      const start = range.startContainer === text ? range.startOffset : 0;
      const end = range.endContainer === text ? range.endOffset : content.length;
      return content.slice(start, end);
    });
  }

  function oncopyevent(event: ClipboardEvent): void {
    const pieces = selectedPieces();
    if (!pieces) return;
    event.preventDefault();
    oncopy(groupPieces(order, pieces));
  }

  function copyBlock(block: number): void {
    const lines = result.blocks[block]?.lines ?? [];
    oncopy([lines.map((line) => result.lines[line]?.text ?? '')]);
  }

  /** Lines and the copy button take the pointer; dragging elsewhere still pans. */
  function keep(event: Event): void {
    event.stopPropagation();
  }
</script>

<svelte:window oncopy={oncopyevent} />

<!-- OCR's lines as invisible, selectable text over the image (DESIGN.md §6.9). -->
<div
  bind:this={root}
  class="layer"
  style:width="{result.width}px"
  style:height="{result.height}px"
  style:transform
  style:--line-font={family}
>
  {#if bounds}
    <div
      class="block"
      style:left="{bounds.x}px"
      style:top="{bounds.y}px"
      style:width="{bounds.width}px"
      style:height="{bounds.height}px"
      style:--hairline="{1.5 / scale}px"
    ></div>
  {/if}
  {#each order as drawn, index (drawn.line)}
    {@const box = boxes[drawn.line]!}
    <span
      bind:this={spans[index]}
      class="line"
      style:left="{box.x}px"
      style:top="{box.y}px"
      style:height="{box.height}px"
      style:font-size="{box.height * FONT_SHARE}px"
      style:line-height="{box.height}px"
      style:transform="rotate({box.degrees}deg) scaleX({stretches[drawn.line]})"
      role="presentation"
      onpointerenter={() => enter(drawn.block)}
      onpointerleave={leave}
      onpointerdown={keep}
      ondblclick={keep}>{result.lines[drawn.line]!.text}</span
    >
  {/each}
  {#if bounds && hovered !== null}
    {@const block = hovered}
    <button
      type="button"
      class="copy"
      style:right="{result.width - bounds.x - bounds.width}px"
      style:bottom="{result.height - bounds.y}px"
      style:transform="scale({1 / scale}) translateY(-4px)"
      aria-label={t('ocr.copyBlock')}
      title={t('ocr.copyBlock')}
      onpointerenter={() => enter(block)}
      onpointerleave={leave}
      onpointerdown={keep}
      ondblclick={keep}
      onclick={() => copyBlock(block)}
    >
      <Copy size={14} strokeWidth={1.75} />
    </button>
  {/if}
</div>

<style>
  .layer {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
    pointer-events: none;
  }

  .line {
    position: absolute;
    border-radius: 2px;
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    color: transparent;
    font-family: var(--line-font);
    font-weight: 400;
    white-space: pre;
    transform-origin: 0 0;
    cursor: text;
    pointer-events: auto;
    user-select: text;
    -webkit-user-select: text;
  }

  .line::selection {
    background: color-mix(in srgb, var(--accent) 45%, transparent);
    color: transparent;
  }

  .block {
    position: absolute;
    border: var(--hairline) solid color-mix(in srgb, var(--accent) 70%, transparent);
    border-radius: calc(4 * var(--hairline));
    pointer-events: none;
  }

  .copy {
    position: absolute;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    transform-origin: 100% 100%;
    pointer-events: auto;
  }

  .copy:hover {
    color: var(--accent);
  }
</style>
