<script lang="ts">
  import { ArrowLeft } from '@lucide/svelte';
  import { RadioGroup } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { MAX_DEGREES, PRESETS, type PresetId } from './crop';
  import type { CropTool } from './crop-tool.svelte';
  import { formatDegrees } from './ops';

  interface Props {
    tool: CropTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, onapply, oncancel }: Props = $props();

  const uid = $props.id();

  function presetLabel(preset: PresetId): string {
    switch (preset) {
      case 'free':
      case 'original':
      case 'square':
        return t(`edit.preset.${preset}`);
      default:
        return preset;
    }
  }

  const orientations = $derived([
    { value: 'landscape', label: t('edit.landscape') },
    { value: 'portrait', label: t('edit.portrait') },
  ]);
</script>

<!-- The edit panel while the crop tool is open (DESIGN.md §6.2). -->
<header>
  <div class="crumb">
    <button type="button" class="crumb-back" aria-label={t('edit.cancel')} onclick={oncancel}>
      <ArrowLeft size={15} strokeWidth={1.5} />
    </button>
    <h2 id={titleId}>{t('edit.crop')}</h2>
  </div>
  <Button variant="plain" size="sm" onclick={() => tool.reset()}>{t('edit.reset')}</Button>
</header>

<div class="panel-body">
  <section class="picos-card" aria-labelledby="{uid}-aspect">
    <h3 id="{uid}-aspect" class="picos-section-title">{t('edit.aspect')}</h3>
    <RadioGroup.Root
      value={tool.preset}
      onValueChange={(value) => tool.choose(value as PresetId)}
      orientation="horizontal"
      aria-labelledby="{uid}-aspect"
      class="presets"
    >
      {#each PRESETS as preset (preset)}
        <RadioGroup.Item value={preset} class="preset">{presetLabel(preset)}</RadioGroup.Item>
      {/each}
    </RadioGroup.Root>
    {#if tool.preset !== 'free' && tool.preset !== 'square'}
      <SegmentedControl
        value={tool.portrait ? 'portrait' : 'landscape'}
        options={orientations}
        onValueChange={(value) => tool.setPortrait(value === 'portrait')}
        labelledby="{uid}-aspect"
        fullWidth
      />
    {/if}
  </section>

  <section class="picos-card" aria-labelledby="{uid}-straighten">
    <div class="row">
      <h3 id="{uid}-straighten" class="picos-section-title">{t('edit.straighten')}</h3>
      <SliderValue
        text={formatDegrees(tool.tenths)}
        value={tool.tenths / 10}
        min={-MAX_DEGREES}
        max={MAX_DEGREES}
        step={0.1}
        label={t('edit.straighten')}
        onValueChange={(degrees) => (tool.tenths = Math.round(degrees * 10))}
      />
    </div>
    <div class="slider">
      <Slider
        value={tool.tenths / 10}
        min={-MAX_DEGREES}
        max={MAX_DEGREES}
        step={0.1}
        centerZero
        onReset={() => (tool.tenths = 0)}
        onValueChange={(degrees) => (tool.tenths = Math.round(degrees * 10))}
        labelledby="{uid}-straighten"
        valuetext={formatDegrees(tool.tenths)}
      />
    </div>
    <div class="ruler tabular" aria-hidden="true">
      <span>−45°</span>
      <span>−15°</span>
      <span>0°</span>
      <span>+15°</span>
      <span>+45°</span>
    </div>
  </section>

  <div class="result-bar tabular">
    <span class="result-text">{t('edit.result', { ...tool.outputSize })}</span>
  </div>
</div>

<footer>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  :global(.presets) {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: calc(5px * var(--ui-scale));
  }

  :global(.presets .preset) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: calc(26px * var(--ui-scale));
    padding: 0 var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text);
    font: var(--text-caption);
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  :global(.presets .preset:hover:not([data-state='checked'])) {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  :global(.presets .preset[data-state='checked']) {
    border-color: var(--accent-fill);
    background: var(--accent-fill);
    color: var(--on-accent);
    font-weight: 600;
  }

  .slider {
    --slider-width: 100%;
    display: flex;
  }

  .ruler {
    display: flex;
    justify-content: space-between;
    margin-top: calc(-4px * var(--ui-scale));
    color: var(--text-tertiary);
    font: var(--text-caption);
  }

  .result-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: calc(7px * var(--ui-scale)) var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface-card);
    color: var(--text-secondary);
    font: var(--text-footnote);
    font-weight: 500;
  }
</style>
