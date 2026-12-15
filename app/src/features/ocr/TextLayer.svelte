<script lang="ts">
  import { onDestroy } from 'svelte';

  import { Copied } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { OcrDocument } from '../../lib/ipc/api';
  import { transformPoint, type Matrix } from '../viewer/orientation';
  import type { View } from '../viewer/zoom';
  import {
    blockText,
    bounds,
    copiedText,
    drawOrder,
    freeSpace,
    groupPieces,
    keptLineBlocks,
    lineBox,
    outlineCorners,
    OUTLINE_INFLATE,
    OUTLINE_LOOSEN,
    OUTLINE_LOOSEN_ENDS,
    OUTLINE_RADIUS,
    revealDelay,
    roundedPath,
    standOff,
    type Point,
  } from './text-layer';

  interface Props {
    /** What OCR read, in pixels of the image the viewer shows. */
    result: OcrDocument;
    /** The image's CSS transform, so the selectable text sits on it at every zoom and turn. */
    transform: string;
    /** The image's turn and flip (`orientationMatrix`) and the view, to draw outlines on screen. */
    matrix: Matrix;
    view: View;
    /**
     * Copies formatted OCR text (`text-layer.ts`: paragraphs joined per block,
     * blocks a blank line apart); `announce` tells it in a toast, for a copy
     * with the keyboard that no button shows. Resolves whether it copied.
     */
    oncopy: (text: string, announce: boolean) => Promise<boolean>;
  }

  let { result, transform, matrix, view, oncopy }: Props = $props();

  /** The font size, as a share of a line's box: the box has room above and below the text. */
  const FONT_SHARE = 0.78;
  /** How long the copy button stays after the pointer leaves a block, to reach it. */
  const LINGER_MS = 500;
  /** The copy button's size and its gap above the block, in CSS pixels. */
  const BUTTON = 26;
  const BUTTON_GAP = 6;

  let root: HTMLDivElement;
  const spans: HTMLSpanElement[] = [];
  let hovered = $state<number | null>(null);
  let lingering: ReturnType<typeof setTimeout> | undefined;
  /** The block whose copy button shows the check. */
  const copied = new Copied<number>();
  onDestroy(() => clearTimeout(lingering));

  const order = $derived(drawOrder(result));
  const boxes = $derived(result.lines.map(lineBox));
  const keptBlocks = $derived(keptLineBlocks(result, boxes));
  const delays = $derived(result.lines.map((line) => revealDelay(line, result.height)));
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

  /** An image pixel on screen, in the viewer's CSS pixels. */
  function project(point: Point): Point {
    const turned = transformPoint(matrix, point);
    return { x: view.x + turned.x * view.scale, y: view.y + turned.y * view.scale };
  }

  /** Room around each line before its neighbours, in image pixels. */
  const free = $derived(freeSpace(result.lines));

  /**
   * Each line's outline on screen, along its slant: loosened by a share of
   * its height (in image pixels, so it keeps off the text at every zoom) as
   * far as half the room to the line above or below allows, then stood off
   * by a few CSS pixels at a constant width. Loosening never makes stacked
   * lines' outlines cross; lines closer than two stand-offs touch as buddy's
   * do.
   */
  const rings = $derived(
    result.lines.map((line, index) => {
      const height = boxes[index]!.height;
      // What the on-screen stand-off takes of the room, in image pixels.
      const standing = OUTLINE_INFLATE / view.scale;
      const room = (gap: number) => Math.max(0, Math.min(OUTLINE_LOOSEN * height, gap / 2 - standing));
      const space = free[index]!;
      const loose = standOff(
        line.corners.map(([x, y]) => ({ x, y })),
        { ends: OUTLINE_LOOSEN_ENDS * height, above: room(space.above), below: room(space.below) },
      );
      return loose && outlineCorners(loose.map(project), OUTLINE_INFLATE);
    }),
  );
  const outlines = $derived(rings.map((ring) => (ring ? roundedPath(ring, OUTLINE_RADIUS) : '')));

  /** The hovered block on screen, a little outside its lines' outlines. */
  const block = $derived.by(() => {
    if (hovered === null) return null;
    const points = (result.blocks[hovered]?.lines ?? []).flatMap((line) => rings[line] ?? []);
    const box = bounds(points);
    if (!box) return null;
    const pad = OUTLINE_INFLATE;
    const [left, top] = [box.x - pad, box.y - pad];
    const [right, bottom] = [box.x + box.width + pad, box.y + box.height + pad];
    return {
      path: roundedPath(
        [
          { x: left, y: top },
          { x: right, y: top },
          { x: right, y: bottom },
          { x: left, y: bottom },
        ],
        2 * OUTLINE_RADIUS,
      ),
      button: { x: right - BUTTON, y: Math.max(top - BUTTON - BUTTON_GAP, BUTTON_GAP) },
    };
  });

  function enter(index: number): void {
    clearTimeout(lingering);
    if (index >= 0) hovered = index;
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
      // Intersect on the Text node (not its wrapper span) so a selection ending
      // at `(nextSpan, 0)` does not copy the entire next line (#53).
      if (!span || !text || !range.intersectsNode(text)) return null;
      const content = text.textContent ?? '';
      const start = range.startContainer === text ? range.startOffset : 0;
      const end = range.endContainer === text ? range.endOffset : content.length;
      if (end <= start) return null;
      return content.slice(start, end);
    });
  }

  function oncopyevent(event: ClipboardEvent): void {
    const pieces = selectedPieces();
    if (!pieces) return;
    event.preventDefault();
    void oncopy(copiedText(groupPieces(order, pieces), keptBlocks), true);
  }

  async function copyBlock(index: number): Promise<void> {
    const lines = (result.blocks[index]?.lines ?? []).map((line) => result.lines[line]?.text ?? '');
    if (await oncopy(blockText(lines, keptBlocks.has(index)), false)) copied.show(index);
  }

  /** Lines and the copy button take the pointer; dragging elsewhere still pans. */
  function keep(event: Event): void {
    event.stopPropagation();
  }

  /**
   * A press anywhere off the lines drops the selection. The rest of the app
   * is not selectable, and a press there leaves a selection as it was.
   */
  function ondown(event: PointerEvent): void {
    if (event.button !== 0) return;
    const target = event.target;
    if (target instanceof Node && spans.some((span) => span?.contains(target))) return;
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount === 0) return;
    if (root.contains(selection.getRangeAt(0).commonAncestorContainer)) selection.removeAllRanges();
  }
</script>

<svelte:window oncopy={oncopyevent} onpointerdowncapture={ondown} />

<!-- Each line OCR found, outlined along its slant as buddy outlines them (DESIGN.md §6.9). -->
<svg class="outlines" aria-hidden="true">
  {#each order as drawn (drawn.line)}
    <path class="line-outline" d={outlines[drawn.line]} style:animation-delay="{delays[drawn.line]}ms" />
  {/each}
  {#if block}<path class="block-outline" d={block.path} />{/if}
</svg>

<!-- The lines as invisible, selectable text over the image, turned and stretched to their boxes. -->
<div
  bind:this={root}
  class="layer"
  style:width="{result.width}px"
  style:height="{result.height}px"
  style:transform
  style:--line-font={family}
>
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
</div>

{#if block && hovered !== null}
  {@const index = hovered}
  <button
    type="button"
    class="copy"
    style:left="{block.button.x}px"
    style:top="{block.button.y}px"
    aria-label={copied.is(index) ? t('copy.copied') : t('ocr.copyBlock')}
    title={copied.is(index) ? t('copy.copied') : t('ocr.copyBlock')}
    onpointerenter={() => enter(index)}
    onpointerleave={leave}
    onpointerdown={keep}
    ondblclick={keep}
    onclick={() => void copyBlock(index)}
  >
    <CopyIcon copied={copied.is(index)} size={14} strokeWidth={1.75} />
  </button>
{/if}

<style>
  .outlines {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    pointer-events: none;
  }

  .line-outline {
    fill: none;
    stroke: var(--accent);
    stroke-opacity: 0.85;
    stroke-width: 1.5;
    stroke-linejoin: round;
    animation: outline-in 300ms cubic-bezier(0.33, 1, 0.68, 1) both;
  }

  .block-outline {
    fill: none;
    stroke: var(--accent);
    stroke-opacity: 0.5;
    stroke-width: 1;
    stroke-dasharray: 4 3;
  }

  @keyframes outline-in {
    from {
      opacity: 0;
    }
  }

  :global(:root[data-reduce-motion]) .line-outline {
    animation: none;
  }

  .layer {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
    pointer-events: none;
  }

  .line {
    position: absolute;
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
    background: color-mix(in srgb, var(--accent) 35%, transparent);
    color: transparent;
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
  }

  .copy:hover {
    color: var(--accent-text);
  }
</style>
