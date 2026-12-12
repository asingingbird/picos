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
    width: calc(21px * var(--ui-scale));
    height: calc(21px * var(--ui-scale));
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: 50%;
    background: var(--swatch);
    color: var(--on-swatch);
    transition: transform var(--duration-fast) var(--ease);
  }

  :global(.picos-color-preset:hover) {
    transform: scale(1.08);
  }

  /* Dark-mode-safe transparency checkerboard. */
  :global(.picos-color-preset[data-transparent]) {
    background: repeating-conic-gradient(var(--checker-a) 0% 25%, var(--checker-b) 0% 50%) 50% / 10px 10px;
  }

  :global(.picos-color-preset[data-state='checked']) {
    border-color: transparent;
    box-shadow:
      0 0 0 2px var(--swatch-gap, var(--surface-card)),
      0 0 0 4px var(--accent);
  }

  :global(.picos-color-preset svg) {
    width: calc(12px * var(--ui-scale));
    height: calc(12px * var(--ui-scale));
  }
</style>
