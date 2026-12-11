<script lang="ts">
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
  <h2 id={titleId}>{t('edit.crop')}</h2>
</header>

<section aria-labelledby="{uid}-aspect">
  <h3 id="{uid}-aspect">{t('edit.aspect')}</h3>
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
    <div class="orientation">
      <SegmentedControl
        value={tool.portrait ? 'portrait' : 'landscape'}
        options={orientations}
        onValueChange={(value) => tool.setPortrait(value === 'portrait')}
        labelledby="{uid}-aspect"
      />
    </div>
  {/if}
</section>

<section aria-labelledby="{uid}-straighten">
  <div class="row">
    <h3 id="{uid}-straighten">{t('edit.straighten')}</h3>
    <span class="value tabular">
      <SliderValue
        text={formatDegrees(tool.tenths)}
        value={tool.tenths / 10}
        min={-MAX_DEGREES}
        max={MAX_DEGREES}
        step={0.1}
        label={t('edit.straighten')}
        onValueChange={(degrees) => (tool.tenths = Math.round(degrees * 10))}
      />
    </span>
  </div>
  <div class="slider">
    <Slider
      value={tool.tenths / 10}
      min={-MAX_DEGREES}
      max={MAX_DEGREES}
      step={0.1}
      onValueChange={(degrees) => (tool.tenths = Math.round(degrees * 10))}
      labelledby="{uid}-straighten"
      valuetext={formatDegrees(tool.tenths)}
    />
  </div>
  <p class="note tabular">{t('edit.result', { ...tool.outputSize })}</p>
</section>

<footer>
  <Button onclick={() => tool.reset()}>{t('edit.reset')}</Button>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  :global(.presets) {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  :global(.presets .preset) {
    height: calc(var(--control-height) - 4px);
    padding: 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text);
    font: var(--text-footnote);
    transition: background-color var(--duration-fast) var(--ease);
  }

  :global(.presets .preset:hover:not([data-state='checked'])) {
    background: var(--fill-hover);
  }

  :global(.presets .preset[data-state='checked']) {
    border-color: var(--accent-fill);
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  .orientation {
    display: flex;
    margin-top: var(--space-3);
  }

  .slider {
    --slider-width: 100%;
    display: flex;
    margin-top: var(--space-1);
  }

  .value {
    color: var(--text-secondary);
    font: var(--text-body);
  }
</style>
