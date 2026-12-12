<script lang="ts">
  import { ArrowLeft, Link2, Unlink2 } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import NumberField from '../../lib/design/NumberField.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { ResizeFilter } from '../../lib/ipc/api';
  import { MAX_SIDE, RESIZE_MODES, type ResizeMode } from './resize';
  import type { ResizeTool } from './resize-tool.svelte';

  interface Props {
    tool: ResizeTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, onapply, oncancel }: Props = $props();

  const uid = $props.id();
  const FILTERS: readonly ResizeFilter[] = ['lanczos3', 'catmullRom', 'bilinear', 'nearest'];

  const modes = $derived(RESIZE_MODES.map((mode) => ({ value: mode, label: t(`edit.resize.${mode}`) })));
  const filters = $derived(FILTERS.map((filter) => ({ value: filter, label: t(`edit.filter.${filter}`) })));
  const target = $derived(tool.target);

  function onsubmit(event: SubmitEvent): void {
    event.preventDefault();
    onapply();
  }
</script>

<!-- The edit panel while the resize tool is open (DESIGN.md §6.3). -->
<form class="form" {onsubmit}>
  <header>
    <div class="crumb">
      <button type="button" class="crumb-back" aria-label={t('edit.cancel')} onclick={oncancel}>
        <ArrowLeft size={15} strokeWidth={1.5} />
      </button>
      <h2 id={titleId}>{t('edit.resize')}</h2>
    </div>
  </header>

  <div class="panel-body">
    <section class="picos-card">
      <SegmentedControl
        value={tool.mode}
        options={modes}
        onValueChange={(mode) => (tool.mode = mode as ResizeMode)}
        labelledby={titleId}
        fullWidth
      />

      {#if tool.mode === 'pixels'}
        <div class="sides">
          <label class="side">
            <span class="caption">{t('edit.width')}</span>
            <NumberField
              value={tool.width}
              onValueChange={(width) => tool.setWidth(width)}
              label={t('edit.width')}
              unit="px"
              min={1}
              max={MAX_SIDE}
            />
          </label>
          <div class="lock">
            <IconButton
              label={t('edit.lockAspect')}
              pressed={tool.locked}
              tooltipSide="top"
              onclick={() => tool.setLocked(!tool.locked)}
            >
              {#if tool.locked}<Link2 size={16} strokeWidth={1.5} />{:else}<Unlink2 size={16} strokeWidth={1.5} />{/if}
            </IconButton>
          </div>
          <label class="side">
            <span class="caption">{t('edit.height')}</span>
            <NumberField
              value={tool.height}
              onValueChange={(height) => tool.setHeight(height)}
              label={t('edit.height')}
              unit="px"
              min={1}
              max={MAX_SIDE}
            />
          </label>
        </div>
      {:else if tool.mode === 'percent'}
        <label class="single">
          <span class="caption">{t('edit.scale')}</span>
          <NumberField
            value={tool.percent}
            onValueChange={(percent) => (tool.percent = percent)}
            label={t('edit.scale')}
            unit="%"
            min={1}
            step="any"
          />
        </label>
      {:else}
        <label class="single">
          <span class="caption">{t('edit.resize.longEdge')}</span>
          <NumberField
            value={tool.longEdge}
            onValueChange={(longEdge) => (tool.longEdge = longEdge)}
            label={t('edit.resize.longEdge')}
            unit="px"
            min={1}
            max={MAX_SIDE}
          />
        </label>
      {/if}

      <div class="result-bar tabular" class:invalid={target === null} aria-live="polite">
        {target ? t('edit.result', { ...target }) : t('edit.resizeInvalid')}
      </div>
    </section>

    <section class="picos-card" aria-labelledby="{uid}-filter">
      <h3 id="{uid}-filter" class="picos-section-title">{t('edit.filter')}</h3>
      <Select
        value={tool.filter}
        options={filters}
        onValueChange={(filter) => (tool.filter = filter as ResizeFilter)}
        labelledby="{uid}-filter"
      />
    </section>
  </div>

  <footer>
    <span class="spacer"></span>
    <Button onclick={oncancel}>{t('edit.cancel')}</Button>
    <Button type="submit" variant="primary" disabled={tool.op === null}>{t('edit.apply')}</Button>
  </footer>
</form>

<style>
  .form {
    display: contents;
  }

  .sides {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: end;
    gap: calc(6px * var(--ui-scale));
  }

  .side,
  .single {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .caption {
    color: var(--text-secondary);
    font: var(--text-caption);
    font-weight: 500;
  }

  .result-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: calc(6px * var(--ui-scale)) var(--space-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text-secondary);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .result-bar.invalid {
    border-color: color-mix(in srgb, var(--danger) 28%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger-text);
  }
</style>
