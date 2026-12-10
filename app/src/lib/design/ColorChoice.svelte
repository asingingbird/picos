<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { RadioGroup } from 'bits-ui';

  import { t } from '../i18n/index.svelte';
  import { onAccentColor } from '../settings.svelte';
  import ColorWell from './ColorWell.svelte';
  import { isHex } from './hsv';
  import { recentColors } from './recent-colors.svelte';

  interface Preset {
    /** `#rrggbb`, or `transparent`. */
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    presets: readonly Preset[];
    /** A preset chosen (`live` false), or the picker's color as it changes (`live` true). */
    onchange: (value: string, live: boolean) => void;
    label?: string;
    /** The ID of the element that names the choice. */
    labelledby?: string;
  }

  let { value, presets, onchange, label, labelledby }: Props = $props();

  const custom = $derived(!presets.some((preset) => preset.value === value));
  /** Where the picker opens: the chosen color, else (transparency) the last color picked, else white. */
  const picked = $derived(isHex(value) ? value : (recentColors[0] ?? '#ffffff'));
</script>

<!-- The presets as filled circles, ringed and checked when chosen, then the
     color wheel, which opens the picker for any other color (DESIGN.md §7.4). -->
<div class="choice">
  <RadioGroup.Root
    value={custom ? '' : value}
    onValueChange={(next) => onchange(next, false)}
    orientation="horizontal"
    aria-label={label}
    aria-labelledby={labelledby}
    class="picos-color-presets"
  >
    {#each presets as preset (preset.value)}
      {@const solid = isHex(preset.value)}
      <RadioGroup.Item
        value={preset.value}
        aria-label={preset.label}
        class="picos-color-preset"
        data-transparent={solid ? undefined : ''}
        style="--swatch: {preset.value}; --on-swatch: {onAccentColor(solid ? preset.value : '#ffffff')}"
      >
        {#snippet children({ checked })}
          {#if checked}<Check size={12} strokeWidth={3} />{/if}
        {/snippet}
      </RadioGroup.Item>
    {/each}
  </RadioGroup.Root>
  <ColorWell
    variant="other"
    value={picked}
    checked={custom}
    label={custom ? t('colorPicker.otherChosen', { hex: value.toUpperCase() }) : t('colorPicker.other')}
    oninput={(color) => onchange(color, true)}
  />
</div>

<style>
  .choice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  :global(.picos-color-presets) {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  :global(.picos-color-preset) {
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

  /* Transparency as a checkerboard. */
  :global(.picos-color-preset[data-transparent]) {
    background: repeating-conic-gradient(#d1d1d6 0% 25%, #ffffff 0% 50%) 50% / 10px 10px;
  }

  :global(.picos-color-preset[data-state='checked']) {
    box-shadow:
      0 0 0 2px var(--swatch-gap, var(--surface)),
      0 0 0 4px var(--accent);
  }

  :global(.picos-color-preset svg) {
    width: calc(12px * var(--ui-scale));
    height: calc(12px * var(--ui-scale));
  }
</style>
