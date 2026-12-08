<script lang="ts">
  import {
    Check,
    Circle,
    EyeOff,
    Hash,
    Highlighter,
    Minus,
    MousePointer2,
    MoveUpRight,
    Pencil,
    Redo2,
    Square,
    Type,
    Undo2,
    ZoomIn,
  } from '@lucide/svelte';
  import { RadioGroup } from 'bits-ui';
  import type { Component } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { RedactMode } from '../../lib/ipc/api';
  import { onAccentColor } from '../../lib/settings.svelte';
  import { COLORS, LEVELS, type Level } from './annotate';
  import { KINDS, type AnnotateKind, type AnnotateTool } from './annotate-tool.svelte';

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
  const hasColor = $derived(kind !== 'redact' && kind !== 'select');
  const hasWidth = $derived(['line', 'arrow', 'rect', 'ellipse', 'pen', 'highlighter', 'magnifier'].includes(kind));
  const hasTextSize = $derived(kind === 'text' || kind === 'badge');
  const hasFill = $derived(kind === 'rect' || kind === 'ellipse');

  const levels = $derived(LEVELS.map((level) => ({ value: level, label: t(`annotate.level.${level}`) })));
  const modes = $derived(
    (['solid', 'pixelate', 'blur'] as const).map((mode) => ({ value: mode, label: t(`annotate.redact.${mode}`) })),
  );
</script>

<!-- The edit panel while the annotate tool is open (DESIGN.md §6.4): what
     to draw, how it looks, and the way out. -->
<header>
  <h2 id={titleId}>{t('annotate.title')}</h2>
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

<section aria-labelledby="{uid}-kinds">
  <h3 id="{uid}-kinds">{t('edit.tools')}</h3>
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

<section aria-labelledby="{uid}-style">
  <h3 id="{uid}-style">{t('annotate.style')}</h3>
  {#if kind === 'select'}
    <p class="note">{t('annotate.selectHint')}</p>
  {/if}

  {#if hasColor}
    <RadioGroup.Root
      value={tool.color}
      onValueChange={(value) => tool.setStyle({ color: value })}
      orientation="horizontal"
      aria-label={t('annotate.color')}
      class="colors"
    >
      {#each COLORS as color, index (color)}
        <RadioGroup.Item
          value={color}
          aria-label={t(`annotate.color.${COLOR_NAMES[index]!}`)}
          class="color"
          style="--swatch: {color}; --on-swatch: {onAccentColor(color)}"
        >
          {#snippet children({ checked })}
            {#if checked}<Check size={12} strokeWidth={3} />{/if}
          {/snippet}
        </RadioGroup.Item>
      {/each}
    </RadioGroup.Root>
  {/if}

  {#if hasWidth}
    <div class="row option">
      <span id="{uid}-width">{t('annotate.width')}</span>
      <SegmentedControl
        value={tool.width}
        options={levels}
        onValueChange={(value) => tool.setStyle({ width: value as Level })}
        labelledby="{uid}-width"
      />
    </div>
  {/if}

  {#if hasTextSize}
    <div class="row option">
      <span id="{uid}-size">{t('annotate.size')}</span>
      <SegmentedControl
        value={tool.textSize}
        options={levels}
        onValueChange={(value) => tool.setStyle({ textSize: value as Level })}
        labelledby="{uid}-size"
      />
    </div>
  {/if}

  {#if hasFill}
    <div class="row option">
      <span id="{uid}-fill">{t('annotate.fill')}</span>
      <Switch
        checked={tool.fill}
        onCheckedChange={(fill) => tool.setStyle({ fill })}
        labelledby="{uid}-fill"
      />
    </div>
  {/if}

  {#if kind === 'redact'}
    <div class="option">
      <SegmentedControl
        value={tool.redactMode}
        options={modes}
        onValueChange={(value) => tool.setStyle({ redactMode: value as RedactMode })}
        labelledby="{uid}-style"
      />
    </div>
    <p class="note">{t(tool.redactMode === 'solid' ? 'annotate.redact.solidNote' : 'annotate.redact.warning')}</p>
  {/if}

  {#if tool.selected !== null}
    <div class="option">
      <Button onclick={() => tool.selected !== null && tool.remove(tool.selected)}>{t('annotate.delete')}</Button>
    </div>
  {/if}
</section>

<footer>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" disabled={!tool.changed} onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  .kinds {
    display: grid;
    grid-template-columns: repeat(6, max-content);
    gap: var(--space-1);
  }

  :global(.colors) {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  /* A filled circle, ringed and checked when chosen, as the accent colors are in Settings. */
  :global(.colors .color) {
    display: grid;
    place-items: center;
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.12);
    border-radius: 50%;
    background: var(--swatch);
    color: var(--on-swatch);
  }

  :global(.colors .color[data-state='checked']) {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--swatch);
  }

  :global(.colors .color svg) {
    width: calc(12px * var(--ui-scale));
    height: calc(12px * var(--ui-scale));
  }

  .option {
    margin-top: var(--space-3);
  }

  .row.option span {
    color: var(--text);
    font: var(--text-footnote);
  }
</style>
