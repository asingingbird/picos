<script lang="ts">
  import {
    ArrowLeft,
    Circle,
    EyeOff,
    Hash,
    Highlighter,
    Italic,
    Minus,
    MousePointer2,
    MoveUpRight,
    Pencil,
    Redo2,
    Square,
    Trash2,
    TriangleAlert,
    Type,
    Undo2,
    ZoomIn,
  } from '@lucide/svelte';
  import type { Component } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import ColorChoice from '../../lib/design/ColorChoice.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { RedactMode } from '../../lib/ipc/api';
  import { COLORS, MAGNIFIER_ZOOMS, strokeWidth, type Range } from './annotate';
  import { KINDS, type AnnotateKind, type AnnotateTool } from './annotate-tool.svelte';
  import { fontCatalog } from './fonts.svelte';

  interface Props {
    tool: AnnotateTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    /** The shortcut shown for undo and redo, which step through the drawing here. */
    shortcut: (id: 'undo' | 'redo') => string | undefined;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, shortcut, onapply, oncancel }: Props = $props();

  const uid = $props.id();
  const icon = { size: 16, strokeWidth: 1.5 };

  const ICONS: Record<AnnotateKind, Component<{ size?: number; strokeWidth?: number }>> = {
    select: MousePointer2,
    arrow: MoveUpRight,
    line: Minus,
    rect: Square,
    ellipse: Circle,
    pen: Pencil,
    highlighter: Highlighter,
    text: Type,
    badge: Hash,
    redact: EyeOff,
    magnifier: ZoomIn,
  };

  const COLOR_NAMES = ['red', 'orange', 'yellow', 'green', 'blue', 'purple', 'black', 'white'] as const;

  const kind = $derived(tool.styleKind);
  const colors = $derived(
    COLORS.map((color, index) => ({ value: color, label: t(`annotate.color.${COLOR_NAMES[index]!}`) })),
  );
  const hasColor = $derived(kind !== 'redact' && kind !== 'select');
  const hasWidth = $derived(['line', 'arrow', 'rect', 'ellipse', 'pen', 'highlighter', 'magnifier'].includes(kind));
  const hasTextSize = $derived(kind === 'text' || kind === 'badge');
  const hasTextFont = $derived(kind === 'text' || tool.editing !== null);
  const hasFill = $derived(kind === 'rect' || kind === 'ellipse');

  $effect(() => {
    if (hasTextFont) fontCatalog.ensure();
  });

  const fontOptions = $derived(fontCatalog.families.map((family) => ({ value: family, label: family })));

  /** The line as wide as it is drawn in the image's pixels; a highlighter is five times the pen. */
  const widthFactor = $derived(kind === 'highlighter' ? strokeWidth(1, 'highlighter') : 1);
  const widthText = $derived(t('annotate.pixels', { pixels: tool.shownWidth * widthFactor }));
  const textSizeText = $derived(t('annotate.pixels', { pixels: tool.shownTextSize }));
  const zoomText = $derived(`${Number(tool.shownZoom.toFixed(1))}×`);
  const modes = $derived(
    (['solid', 'pixelate', 'blur'] as const).map((mode) => ({ value: mode, label: t(`annotate.redact.${mode}`) })),
  );
</script>

<!-- A style slider with its name and value above it. A drag is live, one step of the tool's undo
     however long it lasts; a value typed after a right-click on the number is a step of its own.
     `factor` turns the slider's value into the one shown, as for the highlighter's width. -->
{#snippet slider(
  name: string,
  id: string,
  value: number,
  range: Range,
  text: string,
  change: (value: number, live: boolean) => void,
  factor: number = 1,
)}
  <div class="option">
    <div class="row">
      <span id="{uid}-{id}">{name}</span>
      <span class="value tabular">
        <SliderValue
          {text}
          value={value * factor}
          min={range.min * factor}
          max={range.max * factor}
          step={range.step * factor}
          label={name}
          onValueChange={(typed) => change(typed / factor, false)}
        />
      </span>
    </div>
    <div class="slider">
      <Slider
        {value}
        min={range.min}
        max={range.max}
        step={range.step}
        onReset={() => change(range.initial, false)}
        onValueChange={(next) => change(next, true)}
        labelledby="{uid}-{id}"
        valuetext={text}
      />
    </div>
  </div>
{/snippet}

<!-- The edit panel while the annotate tool is open (DESIGN.md §6.4): what
     to draw, how it looks, and the way out. -->
<header>
  <div class="crumb">
    <button type="button" class="crumb-back" aria-label={t('edit.cancel')} onclick={oncancel}>
      <ArrowLeft size={15} strokeWidth={1.5} />
    </button>
    <h2 id={titleId}>{t('annotate.title')}</h2>
  </div>
  <div class="tools">
    <IconButton
      label={t('action.undo')}
      shortcut={shortcut('undo')}
      disabled={!tool.canUndo}
      onclick={() => tool.undo()}
    >
      <Undo2 {...icon} />
    </IconButton>
    <IconButton
      label={t('action.redo')}
      shortcut={shortcut('redo')}
      disabled={!tool.canRedo}
      onclick={() => tool.redo()}
    >
      <Redo2 {...icon} />
    </IconButton>
  </div>
</header>

<div class="panel-body">
  <section class="picos-card" aria-labelledby="{uid}-kinds">
    <div class="row">
      <h3 id="{uid}-kinds" class="picos-section-title">{t('edit.tools')}</h3>
      <span class="picos-pill-badge accent">{t(`annotate.kind.${tool.kind}`)}</span>
    </div>
    <div class="kinds" role="group" aria-labelledby="{uid}-kinds">
      {#each KINDS as entry (entry.kind)}
        {@const Icon = ICONS[entry.kind]}
        <IconButton
          label={t(`annotate.kind.${entry.kind}`)}
          shortcut={entry.key}
          pressed={tool.kind === entry.kind}
          tooltipSide="top"
          onclick={() => tool.choose(entry.kind)}
        >
          <Icon {...icon} />
        </IconButton>
      {/each}
    </div>
  </section>

  <section class="picos-card" aria-labelledby="{uid}-style">
    <h3 id="{uid}-style" class="picos-section-title">{t('annotate.style')}</h3>
    {#if kind === 'select'}
      <p class="note">{t('annotate.selectHint')}</p>
    {/if}

    {#if hasColor}
      <ColorChoice
        value={tool.shownColor}
        presets={colors}
        label={t('annotate.color')}
        onchange={(color, live) => tool.setStyle({ color }, live)}
      />
    {/if}

    {#if hasWidth}
      {@render slider(
        t('annotate.width'),
        'width',
        tool.shownWidth,
        tool.widths,
        widthText,
        (width, live) => tool.setStyle({ width }, live),
        widthFactor,
      )}
    {/if}

    {#if kind === 'magnifier'}
      {@render slider(t('annotate.zoom'), 'zoom', tool.shownZoom, MAGNIFIER_ZOOMS, zoomText, (zoom, live) =>
        tool.setStyle({ zoom }, live),
      )}
    {/if}

    {#if hasTextSize}
      {@render slider(t('annotate.size'), 'size', tool.shownTextSize, tool.textSizes, textSizeText, (textSize, live) =>
        tool.setStyle({ textSize }, live),
      )}
    {/if}

    {#if hasTextFont}
      <div class="font-row">
        <span id="{uid}-font" class="field-label">{t('text.font')}</span>
        <div class="font-controls">
          <div class="font-select">
            <Select
              value={tool.shownFont}
              options={fontOptions}
              onValueChange={(font) => tool.setStyle({ font })}
              labelledby="{uid}-font"
            />
          </div>
          <IconButton
            label={t('text.italic')}
            pressed={tool.shownItalic}
            onclick={() => tool.setStyle({ italic: !tool.shownItalic })}
          >
            <Italic {...icon} />
          </IconButton>
        </div>
      </div>
    {/if}

    {#if hasFill}
      <div class="row">
        <span id="{uid}-fill" class="field-label">{t('annotate.fill')}</span>
        <Switch
          checked={tool.shownFill}
          onCheckedChange={(fill) => tool.setStyle({ fill })}
          labelledby="{uid}-fill"
        />
      </div>
    {/if}

    {#if kind === 'redact'}
      <SegmentedControl
        value={tool.shownRedactMode}
        options={modes}
        onValueChange={(value) => tool.setStyle({ redactMode: value as RedactMode })}
        labelledby="{uid}-style"
        fullWidth
      />
      {#if tool.shownRedactMode === 'solid'}
        <p class="note">{t('annotate.redact.solidNote')}</p>
      {:else}
        <div class="picos-callout warning">
          <TriangleAlert size={15} strokeWidth={1.5} />
          <span>{t('annotate.redact.warning')}</span>
        </div>
      {/if}
    {/if}

    {#if tool.selected !== null}
      <div class="delete-row">
        <Button variant="destructive" size="sm" onclick={() => tool.selected !== null && tool.remove(tool.selected)}>
          <Trash2 size={14} strokeWidth={1.5} />
          {t('annotate.delete')}
        </Button>
      </div>
    {/if}
  </section>
</div>

<footer>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" disabled={!tool.changed} onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  .kinds {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: calc(5px * var(--ui-scale));
  }

  .kinds :global(.icon-button) {
    width: 100%;
    height: calc(32px * var(--ui-scale));
    border: 1px solid var(--border-subtle);
    background: var(--surface);
  }

  .kinds :global(.icon-button:hover:not(:disabled)) {
    border-color: var(--border-strong);
  }

  .kinds :global(.icon-button.pressed) {
    border-color: color-mix(in srgb, var(--accent) 28%, transparent);
    background: var(--accent-soft);
  }

  .option {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .field-label,
  .option .row span:first-child {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .slider {
    --slider-width: 100%;
    display: flex;
  }

  .font-row {
    display: flex;
    flex-direction: column;
    gap: calc(5px * var(--ui-scale));
  }

  .font-controls {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--ui-scale));
  }

  .font-select {
    flex: 1;
    min-width: 0;
  }

  .delete-row {
    display: flex;
    padding-top: var(--space-1);
    border-top: 1px solid var(--border-subtle);
  }

  .delete-row :global(.button) {
    flex: 1;
  }
</style>
