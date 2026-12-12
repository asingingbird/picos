<script lang="ts">
  import { Slider } from 'bits-ui';

  import { t } from '../i18n/index.svelte';

  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    onValueChange: (value: number) => void;
    /** The ID of the element that names the slider. */
    labelledby?: string;
    /** The value as read aloud, when the number alone does not say it. */
    valuetext?: string;
    /** Fills symmetrically from zero (for bipolar ranges like -100..100 or -45..45). */
    centerZero?: boolean;
    /** Optional CSS gradient tint for semantic tracks (e.g. Temperature, Tint). */
    trackGradient?: string;
    /** Called on double-click to reset the slider to its default. */
    onReset?: () => void;
  }

  let {
    value,
    min,
    max,
    step = 1,
    onValueChange,
    labelledby,
    valuetext,
    centerZero = false,
    trackGradient,
    onReset,
  }: Props = $props();

  const span = $derived(Math.max(max - min, 1e-6));
  const zeroPct = $derived(((0 - min) / span) * 100);
  const valPct = $derived(Math.min(100, Math.max(0, ((value - min) / span) * 100)));
  const fillLeft = $derived(Math.min(zeroPct, valPct));
  const fillWidth = $derived(Math.abs(valPct - zeroPct));
</script>

<!-- Its width is `--slider-width`, 160 px by default. -->
<Slider.Root
  type="single"
  {value}
  {onValueChange}
  {min}
  {max}
  {step}
  class="picos-slider"
  title={onReset ? t('slider.resetHint') : undefined}
  ondblclick={onReset}
>
  <span class="track" class:semantic={Boolean(trackGradient)} style:--track-grad={trackGradient}>
    {#if centerZero}
      <span class="zero-tick" style:left="{zeroPct}%"></span>
      {#if !trackGradient}
        <span class="center-range" style:left="{fillLeft}%" style:width="{fillWidth}%"></span>
      {/if}
    {:else if !trackGradient}
      <Slider.Range class="range" />
    {/if}
  </span>
  <Slider.Thumb index={0} class="thumb" aria-labelledby={labelledby} aria-valuetext={valuetext} />
</Slider.Root>

<style>
  :global(.picos-slider) {
    position: relative;
    display: flex;
    align-items: center;
    width: var(--slider-width, calc(160px * var(--ui-scale)));
    height: calc(22px * var(--ui-scale));
    touch-action: none;
  }

  .track {
    position: relative;
    flex: 1;
    height: calc(4px * var(--ui-scale));
    border-radius: var(--radius-pill);
    background: var(--fill-pressed);
  }

  .track.semantic {
    background: var(--track-grad);
  }

  .zero-tick {
    position: absolute;
    top: -3px;
    bottom: -3px;
    width: 1px;
    background: var(--border-strong);
    pointer-events: none;
  }

  .center-range {
    position: absolute;
    top: 0;
    bottom: 0;
    border-radius: var(--radius-pill);
    background: var(--accent);
    pointer-events: none;
  }

  :global(.picos-slider .range) {
    position: absolute;
    height: 100%;
    border-radius: var(--radius-pill);
    background: var(--accent);
  }

  :global(.picos-slider .thumb) {
    display: block;
    width: calc(14px * var(--ui-scale));
    height: calc(14px * var(--ui-scale));
    border: 2px solid var(--accent);
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.22);
    transition: transform var(--duration-fast) var(--ease);
  }

  :global(.picos-slider .thumb:hover) {
    transform: scale(1.12);
  }

  :global(.picos-slider .thumb:active) {
    transform: scale(1.06);
  }
</style>
