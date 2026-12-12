<script lang="ts">
  import { ArrowLeft, RotateCcw } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { formatSetting, LIMITS, type Setting } from './adjust';
  import type { AdjustTool } from './adjust-tool.svelte';

  interface Props {
    tool: AdjustTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, onapply, oncancel }: Props = $props();

  const uid = $props.id();
  const LIGHT: readonly Setting[] = ['exposure', 'contrast'];
  const COLOR: readonly Setting[] = ['saturation', 'temperature', 'tint'];

  const TRACK_GRADIENTS: Partial<Record<Setting, string>> = {
    temperature: 'linear-gradient(90deg, #60a5fa, var(--fill-pressed) 50%, #fbbf24)',
    tint: 'linear-gradient(90deg, #4ade80, var(--fill-pressed) 50%, #e879f9)',
  };
</script>

{#snippet control(setting: Setting)}
  {@const value = tool.settings[setting]}
  {@const name = t(`adjust.${setting}`)}
  <!-- Exposure shows in stops, hundredths of the stored value. -->
  {@const shown = setting === 'exposure' ? 0.01 : 1}
  <div class="setting">
    <div class="row">
      <span id="{uid}-{setting}" class="name">{name}</span>
      <span class="end">
        {#if value !== 0}
          <IconButton label={t('adjust.reset', { setting: name })} tooltipSide="left" onclick={() => tool.reset(setting)}>
            <RotateCcw size={13} strokeWidth={1.5} />
          </IconButton>
        {/if}
        <SliderValue
          text={formatSetting(setting, value)}
          value={value * shown}
          min={-LIMITS[setting] * shown}
          max={LIMITS[setting] * shown}
          step={shown}
          label={name}
          onValueChange={(typed) => tool.set(setting, Math.round(typed / shown))}
        />
      </span>
    </div>
    <div class="slider">
      <Slider
        {value}
        min={-LIMITS[setting]}
        max={LIMITS[setting]}
        centerZero
        trackGradient={TRACK_GRADIENTS[setting]}
        onReset={() => tool.reset(setting)}
        onValueChange={(next) => tool.set(setting, next)}
        labelledby="{uid}-{setting}"
        valuetext={formatSetting(setting, value)}
      />
    </div>
  </div>
{/snippet}

<!-- The edit panel while the adjust tool is open (DESIGN.md §6.10); the viewer shows its preview. -->
<header>
  <div class="crumb">
    <button type="button" class="crumb-back" aria-label={t('edit.cancel')} onclick={oncancel}>
      <ArrowLeft size={15} strokeWidth={1.5} />
    </button>
    <h2 id={titleId}>{t('adjust.title')}</h2>
  </div>
  <Button variant="plain" size="sm" disabled={tool.op === null} onclick={() => tool.resetAll()}>
    {t('adjust.resetAll')}
  </Button>
</header>

<div class="panel-body">
  <section class="picos-card">
    {#each LIGHT as setting (setting)}{@render control(setting)}{/each}
  </section>
  <section class="picos-card">
    {#each COLOR as setting (setting)}{@render control(setting)}{/each}
  </section>
  <p class="note hint">{t('adjust.hint')}</p>
</div>

<footer>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  .setting {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .name {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .end {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .end :global(.icon-button) {
    width: calc(22px * var(--ui-scale));
    height: calc(22px * var(--ui-scale));
  }

  .slider {
    --slider-width: 100%;
    display: flex;
  }

  .hint {
    text-align: center;
  }
</style>
