<script lang="ts">
  import { t } from '../../lib/i18n/index.svelte';
  import type { Point, Shape } from '../../lib/ipc/api';
  import { displayUrl } from '../../lib/ipc/protocol';
  import { isMac } from '../../lib/platform';
  import {
    badgeRadius,
    bounds,
    distance,
    dragHandle,
    extendPath,
    fontFamilyFor,
    FONT_WEIGHT,
    handles,
    hitTest,
    isEffect,
    layerSvg,
    LINE_HEIGHT,
    shapeFromDrag,
    strokeWidth,
    translate,
    type HandleId,
    type MeasureText,
  } from './annotate';
  import { drawEffects } from './annotate-preview';
  import type { AnnotateTool } from './annotate-tool.svelte';

  interface Props {
    tool: AnnotateTool;
  }

  let { tool }: Props = $props();

  /** Space around the image, so handles at its edges can be grabbed. */
  const PADDING = 32;
  /** How near the pointer must be to pick a shape, in CSS pixels. */
  const SLACK = 6;
  /** How near the pointer must be to grab a handle, in CSS pixels. */
  const HANDLE_REACH = 10;
  /** Drags shorter than this, in CSS pixels, are clicks. */
  const LEAST = 3;

  let stage: HTMLDivElement;
  let canvas = $state<HTMLCanvasElement>();
  let stageSize = $state({ width: 0, height: 0 });
  let dpr = $state(window.devicePixelRatio || 1);
  /** The displayed image once loaded, which the effects canvas draws from. */
  let picture = $state<HTMLImageElement | null>(null);
  /** The shape being drawn, before it is added. */
  let draft = $state<Shape | null>(null);

  type Gesture =
    | { type: 'draw'; kind: 'line' | 'arrow' | 'rect' | 'ellipse' | 'redact' | 'magnifier'; start: Point }
    | { type: 'path' }
    | { type: 'move'; index: number; start: Point; original: Shape }
    | { type: 'handle'; index: number; handle: HandleId; original: Shape };
  let gesture: (Gesture & { pointerId: number }) | null = null;

  /**
   * The image fitted inside the padding, never enlarged past one CSS pixel per pixel; `scale` is
   * CSS pixels per image pixel. Its corner sits on a whole device pixel: centered on a half one,
   * the canvas would be resampled across pixels and come out blurred.
   */
  const box = $derived.by(() => {
    const { width, height } = tool.size;
    const fit = Math.min((stageSize.width - 2 * PADDING) / width, (stageSize.height - 2 * PADDING) / height);
    const scale = Math.max(0, Math.min(fit, 1));
    const [w, h] = [width * scale, height * scale];
    const snap = (value: number) => Math.round(value * dpr) / dpr;
    return { x: snap((stageSize.width - w) / 2), y: snap((stageSize.height - h) / 2), width: w, height: h, scale };
  });

  const src = $derived(box.scale > 0 ? displayUrl(tool.image.id, box.width * dpr, box.height * dpr) : '');

  /** What is drawn: the shapes but the text being typed, and the shape being drawn. */
  const visible = $derived.by(() => {
    const editing = tool.editing?.index ?? null;
    const shapes = tool.shapes.filter((_, index) => index !== editing);
    return draft ? [...shapes, draft] : shapes;
  });
  const svg = $derived(layerSvg(visible, tool.size));
  /** The redactions and magnifiers as text, so the canvas is redrawn only when one of them changes. */
  const effects = $derived(JSON.stringify(visible.filter(isEffect)));

  const measureContext = document.createElement('canvas').getContext('2d');
  const measureFor = (font?: string, italic = false): MeasureText => (line, size) => {
    if (!measureContext) return line.length * size * 0.6;
    measureContext.font = `${italic ? 'italic ' : ''}${FONT_WEIGHT} ${size}px ${fontFamilyFor(font)}`;
    return measureContext.measureText(line).width;
  };
  const measure: MeasureText = measureFor();

  const selectedShape = $derived(tool.selected === null ? undefined : tool.shapes[tool.selected]);
  const selection = $derived.by(() => {
    if (!selectedShape || tool.editing) return null;
    const m =
      selectedShape.kind === 'text' ? measureFor(selectedShape.font, Boolean(selectedShape.italic)) : measure;
    const rect = bounds(selectedShape, m);
    return {
      rect: toScreenRect(rect),
      handles: handles(selectedShape).map((handle) => ({ ...handle, at: toScreen(handle.at) })),
    };
  });

  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) stageSize = { width: entry.contentRect.width, height: entry.contentRect.height };
    });
    observer.observe(stage);
    return () => observer.disconnect();
  });

  $effect(() => {
    const query = matchMedia(`(resolution: ${dpr}dppx)`);
    const update = () => (dpr = window.devicePixelRatio || 1);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });

  // Keep showing the last picture until the next size has loaded.
  $effect(() => {
    if (!src) return;
    let live = true;
    const next = new Image();
    next.decoding = 'async';
    // Redactions read the canvas's pixels, which a picture from another origin would forbid.
    next.crossOrigin = 'anonymous';
    next.onload = () => {
      if (live) picture = next;
    };
    next.src = src;
    return () => {
      live = false;
    };
  });

  // The selection box measures text, which needs the font.
  $effect(() => {
    void document.fonts.load(`${FONT_WEIGHT} 16px Inter`);
  });

  $effect(() => {
    if (!canvas || !picture || box.scale === 0) return;
    const [width, height] = [Math.round(box.width * dpr), Math.round(box.height * dpr)];
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    drawEffects(canvas, picture, tool.size, JSON.parse(effects));
  });

  function toScreen({ x, y }: Point): Point {
    return { x: box.x + x * box.scale, y: box.y + y * box.scale };
  }

  function toScreenRect(rect: { x: number; y: number; width: number; height: number }) {
    const { x, y } = toScreen(rect);
    return { x, y, width: rect.width * box.scale, height: rect.height * box.scale };
  }

  function toImage(event: PointerEvent | MouseEvent): Point {
    const frame = stage.getBoundingClientRect();
    return {
      x: (event.clientX - frame.left - box.x) / box.scale,
      y: (event.clientY - frame.top - box.y) / box.scale,
    };
  }

  /** The topmost shape under `point`, of `only` that kind if given. */
  function topmost(point: Point, only?: Shape['kind']): number | null {
    const slack = SLACK / box.scale;
    for (let index = tool.shapes.length - 1; index >= 0; index--) {
      const shape = tool.shapes[index]!;
      if ((!only || shape.kind === only) && hitTest(shape, point, slack, measure)) return index;
    }
    return null;
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.button !== 0 || gesture || box.scale === 0) return;
    event.preventDefault();
    // A click outside the text being typed ends it.
    if (tool.editing) {
      finishText();
      return;
    }
    const point = toImage(event);
    const begin = (next: Gesture) => {
      gesture = { ...next, pointerId: event.pointerId };
      stage.setPointerCapture(event.pointerId);
    };

    // The selected shape's handles work whatever is chosen.
    const selected = tool.selected;
    if (selected !== null && selectedShape) {
      const reach = HANDLE_REACH / box.scale;
      const handle = handles(selectedShape).find((candidate) => distance(candidate.at, point) <= reach);
      if (handle) {
        tool.begin();
        begin({ type: 'handle', index: selected, handle: handle.id, original: selectedShape });
        return;
      }
    }

    const { style, size } = tool;
    switch (tool.kind) {
      case 'select': {
        const index = topmost(point);
        tool.selected = index;
        if (index !== null) {
          tool.begin();
          begin({ type: 'move', index, start: point, original: tool.shapes[index]! });
        }
        return;
      }
      case 'text': {
        const index = topmost(point, 'text');
        if (index !== null) editText(index);
        else {
          tool.selected = null;
          tool.editing = {
            index: null,
            at: point,
            text: '',
            color: style.color,
            size: style.textSize,
            ...(style.font && style.font !== 'Inter' ? { font: style.font } : {}),
            ...(style.italic ? { italic: true } : {}),
          };
        }
        return;
      }
      case 'badge':
        tool.add({
          kind: 'badge',
          center: point,
          number: tool.nextBadge,
          color: style.color,
          radius: badgeRadius(style.textSize),
        });
        return;
      case 'pen':
      case 'highlighter':
        tool.selected = null;
        draft = { kind: tool.kind, points: [point], color: style.color, stroke: strokeWidth(style.width, tool.kind) };
        begin({ type: 'path' });
        return;
      default:
        tool.selected = null;
        begin({ type: 'draw', kind: tool.kind, start: point });
    }
  }

  function onpointermove(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    const point = toImage(event);
    switch (gesture.type) {
      case 'draw':
        draft = shapeFromDrag(gesture.kind, gesture.start, point, tool.style, tool.size, event.shiftKey, LEAST / box.scale);
        return;
      case 'path':
        if (draft?.kind === 'pen' || draft?.kind === 'highlighter') {
          draft = { ...draft, points: extendPath(draft.points, point, 1 / box.scale) };
        }
        return;
      case 'move':
        tool.set(gesture.index, translate(gesture.original, point.x - gesture.start.x, point.y - gesture.start.y));
        return;
      case 'handle':
        tool.set(gesture.index, dragHandle(gesture.original, gesture.handle, point, event.shiftKey));
    }
  }

  function onpointerup(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    const ended = gesture;
    gesture = null;
    if (ended.type === 'draw') {
      const shape = shapeFromDrag(
        ended.kind,
        ended.start,
        toImage(event),
        tool.style,
        tool.size,
        event.shiftKey,
        LEAST / box.scale,
      );
      if (shape) tool.add(shape);
    } else if (ended.type === 'path') {
      if (draft) tool.add(draft);
    } else {
      tool.end();
    }
    draft = null;
  }

  function onpointercancel(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    gesture = null;
    draft = null;
    tool.end();
  }

  function ondblclick(event: MouseEvent): void {
    if (tool.kind !== 'select' || tool.editing) return;
    const index = topmost(toImage(event), 'text');
    if (index !== null) editText(index);
  }

  function editText(index: number): void {
    const shape = tool.shapes[index];
    if (shape?.kind !== 'text') return;
    tool.selected = null;
    tool.editing = {
      index,
      at: shape.at,
      text: shape.text,
      color: shape.color,
      size: shape.size,
      font: shape.font,
      italic: shape.italic,
    };
  }

  /** Adds or changes the text typed; a text emptied is removed. */
  function finishText(): void {
    const editing = tool.editing;
    if (!editing) return;
    tool.editing = null;
    const { index, at, text, color, size, font, italic } = editing;
    const empty = text.trim() === '';
    const extra = {
      ...(font && font !== 'Inter' ? { font } : {}),
      ...(italic ? { italic: true } : {}),
    };
    if (index === null) {
      if (!empty) tool.add({ kind: 'text', at, text, color, size, ...extra });
      return;
    }
    if (empty) return tool.remove(index);
    const old = tool.shapes[index];
    if (
      old?.kind === 'text' &&
      old.text === text &&
      old.color === color &&
      old.size === size &&
      old.font === extra.font &&
      Boolean(old.italic) === Boolean(extra.italic)
    ) {
      return;
    }
    tool.commit(
      tool.shapes.map((shape, pos) =>
        pos === index && shape.kind === 'text'
          ? { kind: 'text', at: shape.at, text, color, size, ...extra }
          : shape,
      ),
    );
  }

  function onTextBlur(event: FocusEvent): void {
    const next = event.relatedTarget;
    // Keep typing open when focus moves to style controls in `.panel-body`
    // (or a portalled Select/ColorChoice popover), so clicking Font, Italic,
    // Color, or Size edits the active text live rather than discarding/committing it (#50).
    if (
      next instanceof Element &&
      ((next.closest('.panel-body') && !next.closest('.kinds')) ||
        next.closest('[data-bits-floating-content-wrapper], [role="listbox"], [role="dialog"]'))
    ) {
      return;
    }
    finishText();
  }

  function ontextkeydown(event: KeyboardEvent): void {
    // Escape, or Mod+Enter, ends typing; Enter alone starts a new line. While an input method
    // composes (Pinyin, say), its keys are its own: Escape cancels the composition, not the text.
    if (event.isComposing) return;
    const mod = isMac ? event.metaKey : event.ctrlKey;
    if (event.key === 'Escape' || (event.key === 'Enter' && mod)) {
      event.preventDefault();
      finishText();
    }
  }

  const editor = $derived.by(() => {
    const editing = tool.editing;
    if (!editing) return null;
    const { x, y } = toScreen(editing.at);
    const size = editing.size * box.scale;
    const lines = editing.text.split('\n');
    const m = measureFor(editing.font, Boolean(editing.italic));
    const width = Math.max(size, ...lines.map((line) => m(line, editing.size) * box.scale)) + size;
    return { x, y, size, width, height: lines.length * LINE_HEIGHT * size };
  });

  /** Typing starts at the end of the text. */
  function focus(node: HTMLTextAreaElement) {
    node.focus();
    node.setSelectionRange(node.value.length, node.value.length);
  }
</script>

<!-- The annotate tool's canvas (DESIGN.md §6.4): the image with what Rust
     will do to its pixels, the SVG of every other shape, and the handles of
     the selected one. -->
<div
  bind:this={stage}
  class="stage"
  data-kind={tool.kind}
  role="presentation"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  {onpointercancel}
  {ondblclick}
>
  {#if box.scale > 0}
    <canvas
      bind:this={canvas}
      class="picture"
      style:left="{box.x}px"
      style:top="{box.y}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
    ></canvas>
    <div
      class="layer"
      style:left="{box.x}px"
      style:top="{box.y}px"
      style:width="{box.width}px"
      style:height="{box.height}px"
    >
      <!-- Built by `layerSvg`, which escapes every text it puts in. -->
      {@html svg}
    </div>
    {#if selection}
      <svg class="selection" aria-hidden="true">
        <rect
          x={selection.rect.x - 3}
          y={selection.rect.y - 3}
          width={selection.rect.width + 6}
          height={selection.rect.height + 6}
        />
        {#each selection.handles as handle (handle.id)}
          <circle cx={handle.at.x} cy={handle.at.y} r="5" />
        {/each}
      </svg>
    {/if}
    {#if tool.editing && editor}
      <textarea
        class="text-field"
        aria-label={t('annotate.kind.text')}
        spellcheck="false"
        bind:value={tool.editing.text}
        style:left="{editor.x}px"
        style:top="{editor.y}px"
        style:width="{editor.width}px"
        style:height="{editor.height}px"
        style:font-size="{editor.size}px"
        style:color={tool.editing.color}
        onpointerdown={(event) => event.stopPropagation()}
        onkeydown={ontextkeydown}
        onblur={onTextBlur}
        style:font-family={fontFamilyFor(tool.editing.font)}
        style:font-weight={FONT_WEIGHT}
        style:font-style={tool.editing.italic ? 'italic' : 'normal'}
        {@attach focus}
      ></textarea>
    {/if}
  {/if}
</div>

<style>
  /* The face the SVG names, from the file Rust embeds, so both draw the same glyphs. */
  @font-face {
    font-family: 'Inter';
    font-style: normal;
    font-weight: 600;
    font-display: block;
    src: url('../../../../crates/picos-core/assets/fonts/Inter-SemiBold.ttf') format('truetype');
  }

  .stage {
    position: absolute;
    inset: 0;
    z-index: 1;
    overflow: hidden;
    background: var(--canvas);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
  }

  .stage[data-kind='select'] {
    cursor: default;
  }

  .stage[data-kind='text'] {
    cursor: text;
  }

  .picture,
  .layer {
    position: absolute;
    pointer-events: none;
  }

  .layer :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
    overflow: hidden;
  }

  .selection {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    pointer-events: none;
  }

  .selection rect {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1;
    stroke-dasharray: 4 3;
  }

  .selection circle {
    fill: #ffffff;
    stroke: var(--accent);
    stroke-width: 1.5;
  }

  .text-field {
    position: absolute;
    box-sizing: content-box;
    margin: 0;
    padding: 0;
    border: 0;
    outline: 1px dashed var(--accent);
    outline-offset: 2px;
    background: transparent;
    line-height: 1.25;
    white-space: pre;
    overflow: hidden;
    resize: none;
    caret-color: var(--accent);
  }
</style>
