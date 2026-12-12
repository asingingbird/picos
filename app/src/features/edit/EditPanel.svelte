<script lang="ts">
  import {
    CaretsToAxisDashedHorizontal,
    CaretsToAxisDashedVertical,
    Crop,
    Pencil,
    Redo2,
    RotateCcw,
    RotateCw,
    Scaling,
    SlidersHorizontal,
    Stamp,
    Undo2,
  } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { EditState } from '../../lib/ipc/api';
  import type { ActionId } from '../../lib/shortcuts';
  import AdjustControls from './AdjustControls.svelte';
  import AnnotateControls from './AnnotateControls.svelte';
  import CropControls from './CropControls.svelte';
  import { opLabel } from './ops';
  import ResizeControls from './ResizeControls.svelte';
  import type { EditTool } from './tools';
  import WatermarkControls from './WatermarkControls.svelte';

  interface Props {
    state: EditState;
    /** The tool open over the image, which takes over the panel. */
    tool: EditTool | null;
    /** The shortcut shown for an action, if it has one. */
    shortcut: (id: ActionId) => string | undefined;
    /** Runs an action: undo, redo, a tool, or a turn or flip, which edit mode adds as an operation. */
    onaction: (id: ActionId) => void;
    onrevert: () => void;
    ondone: () => void;
    /** Applies or cancels the open tool. */
    onapply: () => void;
    oncancel: () => void;
  }

  let { state, tool, shortcut, onaction, onrevert, ondone, onapply, oncancel }: Props = $props();

  const uid = $props.id();
  const icon = { size: 16, strokeWidth: 1.5 };
</script>

<!-- The inspector of edit mode (DESIGN.md §7.2): tools in context, the history, and the way out. -->
<aside class="panel" aria-labelledby="{uid}-title">
  {#if tool?.kind === 'crop'}
    <CropControls tool={tool.crop} titleId="{uid}-title" {onapply} {oncancel} />
  {:else if tool?.kind === 'resize'}
    <ResizeControls tool={tool.resize} titleId="{uid}-title" {onapply} {oncancel} />
  {:else if tool?.kind === 'annotate'}
    <AnnotateControls tool={tool.annotate} titleId="{uid}-title" {shortcut} {onapply} {oncancel} />
  {:else if tool?.kind === 'adjust'}
    <AdjustControls tool={tool.adjust} titleId="{uid}-title" {onapply} {oncancel} />
  {:else if tool?.kind === 'watermark'}
    <WatermarkControls tool={tool.watermark} titleId="{uid}-title" {onapply} {oncancel} />
  {:else}
    <header>
      <h2 id="{uid}-title">{t('edit.label')}</h2>
      <div class="tools">
        <IconButton
          label={t('action.undo')}
          shortcut={shortcut('undo')}
          disabled={!state.canUndo}
          onclick={() => onaction('undo')}
        >
          <Undo2 {...icon} />
        </IconButton>
        <IconButton
          label={t('action.redo')}
          shortcut={shortcut('redo')}
          disabled={!state.canRedo}
          onclick={() => onaction('redo')}
        >
          <Redo2 {...icon} />
        </IconButton>
      </div>
    </header>

    <div class="panel-body">
      <section class="picos-card" aria-labelledby="{uid}-tools">
        <h3 id="{uid}-tools" class="picos-section-title">{t('edit.tools')}</h3>
        <div class="tool-grid">
          <button type="button" class="tool-tile" onclick={() => onaction('crop')}>
            <Crop {...icon} />
            <span class="tile-label">{t('action.crop')}</span>
            {#if shortcut('crop')}<kbd>{shortcut('crop')}</kbd>{/if}
          </button>
          <button type="button" class="tool-tile" onclick={() => onaction('resize')}>
            <Scaling {...icon} />
            <span class="tile-label">{t('action.resize')}</span>
            {#if shortcut('resize')}<kbd>{shortcut('resize')}</kbd>{/if}
          </button>
          <button type="button" class="tool-tile" onclick={() => onaction('annotate')}>
            <Pencil {...icon} />
            <span class="tile-label">{t('action.annotate')}</span>
            {#if shortcut('annotate')}<kbd>{shortcut('annotate')}</kbd>{/if}
          </button>
          <button type="button" class="tool-tile" onclick={() => onaction('adjust')}>
            <SlidersHorizontal {...icon} />
            <span class="tile-label">{t('action.adjust')}</span>
            {#if shortcut('adjust')}<kbd>{shortcut('adjust')}</kbd>{/if}
          </button>
          <button type="button" class="tool-tile" onclick={() => onaction('watermark')}>
            <Stamp {...icon} />
            <span class="tile-label">{t('action.watermark')}</span>
            {#if shortcut('watermark')}<kbd>{shortcut('watermark')}</kbd>{/if}
          </button>
        </div>
        <div class="turns">
          <IconButton
            label={t('action.rotateLeft')}
            shortcut={shortcut('rotateLeft')}
            onclick={() => onaction('rotateLeft')}
          >
            <RotateCcw {...icon} />
          </IconButton>
          <IconButton
            label={t('action.rotateRight')}
            shortcut={shortcut('rotateRight')}
            onclick={() => onaction('rotateRight')}
          >
            <RotateCw {...icon} />
          </IconButton>
          <IconButton
            label={t('action.flipHorizontal')}
            shortcut={shortcut('flipHorizontal')}
            onclick={() => onaction('flipHorizontal')}
          >
            <!-- Mirrored left to right, across a vertical axis. -->
            <CaretsToAxisDashedVertical {...icon} />
          </IconButton>
          <IconButton
            label={t('action.flipVertical')}
            shortcut={shortcut('flipVertical')}
            onclick={() => onaction('flipVertical')}
          >
            <CaretsToAxisDashedHorizontal {...icon} />
          </IconButton>
        </div>
      </section>

      <section class="picos-card" aria-labelledby="{uid}-history">
        <div class="row">
          <h3 id="{uid}-history" class="picos-section-title">{t('edit.history')}</h3>
          <span class="picos-pill-badge tabular">{state.ops.length}</span>
        </div>
        <ol class="history">
          <li class:current={state.ops.length === 0}>
            <span class="dot"></span>
            <span>{t('edit.original')}</span>
          </li>
          {#each state.ops as op, index (index)}
            <li class:current={index === state.ops.length - 1}>
              <span class="dot"></span>
              <span>{opLabel(op, t)}</span>
            </li>
          {/each}
        </ol>
        <p class="note">{t('edit.note')}</p>
      </section>
    </div>

    <footer class="file">
      <div class="line">
        <Button onclick={() => onaction('export')}>{t('action.export')}</Button>
        <Button disabled={state.ops.length === 0} onclick={() => onaction('save')}>{t('action.save')}</Button>
      </div>
      <div class="line">
        <Button disabled={state.ops.length === 0} onclick={onrevert}>{t('edit.revert')}</Button>
        <span class="spacer"></span>
        <Button variant="primary" onclick={ondone}>{t('edit.done')}</Button>
      </div>
    </footer>
  {/if}
</aside>

<style>
  /* Sticky header + scrollable card body + sticky footer shared by edit mode and every edit tool. */
  .panel {
    display: flex;
    flex: none;
    flex-direction: column;
    width: var(--inspector-width);
    height: 100%;
    overflow: hidden;
    border-left: 1px solid var(--border);
    background: var(--surface);
  }

  .panel :global(header) {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: calc(44px * var(--ui-scale));
    padding: calc(10px * var(--ui-scale)) calc(14px * var(--ui-scale));
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .panel :global(.panel-body) {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: calc(10px * var(--ui-scale));
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-3);
    scrollbar-width: thin;
  }

  .panel :global(.tools),
  .panel :global(.row),
  .panel :global(.crumb) {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .panel :global(.row) {
    justify-content: space-between;
    gap: var(--space-2);
  }

  .panel :global(.crumb) {
    min-width: 0;
    gap: calc(6px * var(--ui-scale));
  }

  .panel :global(.crumb-back) {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    width: calc(24px * var(--ui-scale));
    height: calc(24px * var(--ui-scale));
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .panel :global(.crumb-back:hover) {
    background: var(--fill-hover);
    color: var(--text);
  }

  .panel :global(h2) {
    margin: 0;
    overflow: hidden;
    color: var(--text);
    font: var(--text-headline);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .panel :global(.note) {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .panel :global(footer) {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2);
    padding: calc(10px * var(--ui-scale)) calc(14px * var(--ui-scale));
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .panel :global(.spacer) {
    flex: 1;
  }

  .tool-grid {
    display: flex;
    flex-direction: column;
    gap: calc(5px * var(--ui-scale));
  }

  .tool-tile {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-width: 0;
    height: calc(32px * var(--ui-scale));
    padding: 0 calc(10px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    text-align: left;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease);
  }

  .tool-tile:hover {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  .tool-tile:active {
    background: var(--fill-pressed);
  }

  .tool-tile :global(svg) {
    display: block;
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .tile-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tool-tile kbd {
    flex-shrink: 0;
    padding: 1px 5px;
    border: 1px solid var(--border-subtle);
    border-radius: calc(4px * var(--ui-scale));
    background: var(--surface-card);
    color: var(--text-secondary);
  }

  .turns {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    justify-items: center;
    padding: 3px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
  }

  /* Export and Save above the way out of edit mode. */
  .panel footer.file {
    flex-direction: column;
    align-items: stretch;
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .line:first-child :global(.button) {
    flex: 1;
  }

  .history {
    display: flex;
    flex-direction: column;
    gap: calc(6px * var(--ui-scale));
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .history li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .history .dot {
    flex-shrink: 0;
    width: calc(6px * var(--ui-scale));
    height: calc(6px * var(--ui-scale));
    border-radius: 50%;
    background: var(--border-strong);
  }

  .history li.current {
    color: var(--text);
    font-weight: 600;
  }

  .history li.current .dot {
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
</style>
