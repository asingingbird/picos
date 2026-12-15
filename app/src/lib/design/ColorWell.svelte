<script lang="ts">
  import { Popover } from 'bits-ui';

  import { t } from '../i18n/index.svelte';
  import ColorPicker from './ColorPicker.svelte';
  import { rememberColor } from './recent-colors.svelte';

  interface Props {
    /** The color the picker opens at and changes, `#rrggbb`. */
    value: string;
    /** Each change while the picker is open. */
    oninput: (color: string) => void;
    /**
     * `swatch` shows `value`, as a well on its own does; `other` ends a row of
     * presets (ColorChoice) as a color wheel, with `value` inside it while
     * that is the chosen color (`checked`).
     */
    variant?: 'swatch' | 'other';
    checked?: boolean;
    label?: string;
    /** The ID of the element that names the well. */
    labelledby?: string;
    disabled?: boolean;
  }

  let { value, oninput, variant = 'swatch', checked = false, label, labelledby, disabled = false }: Props = $props();

  /** The color and checked state when the picker opened; a change when it closes joins recent colors. */
  let opened = '';
  let openedChecked = false;

  function onOpenChange(open: boolean): void {
    if (open) {
      opened = value;
      openedChecked = checked;
    } else if (value !== opened || (!openedChecked && checked)) {
      rememberColor(value);
    }
  }
</script>

<!-- A button that opens the color picker in a popover (DESIGN.md §7.4). -->
<Popover.Root {onOpenChange}>
  <Popover.Trigger
    class="picos-color-well {variant}"
    data-checked={checked ? '' : undefined}
    style="--well: {value}"
    aria-label={label}
    aria-labelledby={labelledby}
    {disabled}
  />
  <Popover.Portal>
    <Popover.Content class="picos-color-popover" sideOffset={6} collisionPadding={8} aria-label={t('colorPicker.title')}>
      <ColorPicker {value} {oninput} />
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>

<style>
  :global(.picos-color-well) {
    flex: none;
    padding: 0;
    border: 1px solid var(--border-strong);
    cursor: pointer;
    transition: transform var(--duration-fast) var(--ease);
  }

  :global(.picos-color-well:hover:not(:disabled)) {
    transform: scale(1.06);
  }

  :global(.picos-color-well:disabled) {
    opacity: 0.4;
    cursor: default;
  }

  :global(.picos-color-well.swatch) {
    width: calc(28px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    border-radius: calc(5px * var(--ui-scale));
    background: var(--well);
  }

  /* A color wheel, as Apple's apps offer more colors after their presets. */
  :global(.picos-color-well.other) {
    --wheel: conic-gradient(#ff3b30, #ff9500, #ffcc00, #34c759, #5ac8fa, #007aff, #af52de, #ff2d55, #ff3b30);
    width: calc(21px * var(--ui-scale));
    height: calc(21px * var(--ui-scale));
    border-radius: 50%;
    background: var(--wheel);
  }

  /* The chosen color inside the wheel, ringed as a chosen preset is. */
  :global(.picos-color-well.other[data-checked]) {
    background:
      radial-gradient(closest-side, var(--well) 60%, #ffffff 61% 74%, transparent 75%),
      var(--wheel);
    box-shadow:
      0 0 0 2px var(--swatch-gap, var(--surface-card)),
      0 0 0 4px var(--accent);
  }

  :global(.picos-color-popover) {
    z-index: 90;
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    outline: none;
  }
</style>
