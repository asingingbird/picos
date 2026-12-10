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

    <section aria-labelledby="{uid}-tools">
      <h3 id="{uid}-tools">{t('edit.tools')}</h3>
      <div class="buttons">
        <Button onclick={() => onaction('crop')}>
          <Crop {...icon} />
          {t('action.crop')}
        </Button>
        <Button onclick={() => onaction('resize')}>
          <Scaling {...icon} />
          {t('action.resize')}
        </Button>
        <Button onclick={() => onaction('annotate')}>
          <Pencil {...icon} />
          {t('action.annotate')}
        </Button>
        <Button onclick={() => onaction('adjust')}>
          <SlidersHorizontal {...icon} />
          {t('action.adjust')}
        </Button>
        <Button onclick={() => onaction('watermark')}>
          <Stamp {...icon} />
          {t('action.watermark')}
        </Button>
      </div>
      <div class="tools turns">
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

    <section aria-labelledby="{uid}-history">
      <h3 id="{uid}-history">{t('edit.history')}</h3>
      <ol class="history">
        <li>{t('edit.original')}</li>
        {#each state.ops as op, index (index)}
          <li>{opLabel(op, t)}</li>
        {/each}
      </ol>
      <p class="note">{t('edit.note')}</p>
    </section>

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
  /* The layout every view of the panel shares, the tools' own included. */
  .panel {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-4);
    width: var(--inspector-width);
    height: 100%;
    overflow-y: auto;
    padding: var(--space-4);
    border-left: 1px solid var(--border);
    background: var(--surface);
    scrollbar-width: thin;
  }

  .panel :global(header),
  .panel :global(.tools),
  .panel :global(.row) {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .panel :global(header),
  .panel :global(.row) {
    justify-content: space-between;
  }

  .panel :global(h2),
  .panel :global(h3) {
    margin: 0;
    color: var(--text);
    font: var(--text-headline);
  }

  .panel :global(h3) {
    margin-bottom: var(--space-2);
  }

  .panel :global(.row h3) {
    margin-bottom: 0;
  }

  .panel :global(section + section) {
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }

  .panel :global(.note) {
    margin: var(--space-3) 0 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .panel :global(footer) {
    display: flex;
    gap: var(--space-2);
    margin-top: auto;
  }

  .panel :global(.spacer) {
    flex: 1;
  }

  .buttons {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
  }

  .buttons :global(.button) {
    justify-content: flex-start;
  }

  .turns {
    margin-top: var(--space-3);
  }

  /* Export and Save above the way out of edit mode. */
  .file {
    flex-direction: column;
  }

  .line {
    display: flex;
    gap: var(--space-2);
  }

  .line:first-child :global(.button) {
    flex: 1;
  }

  .history {
    margin: 0;
    padding-left: var(--space-5);
    color: var(--text);
    font: var(--text-footnote);
  }

  .history li + li {
    margin-top: var(--space-1);
  }

  /* The newest change in effect. */
  .history li:last-child {
    color: var(--accent-text);
  }
</style>
