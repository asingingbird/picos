<script lang="ts">
  import { RadioGroup } from 'bits-ui';

  interface Option {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    options: readonly Option[];
    onValueChange?: (value: string) => void;
    /** The ID of the element that names the control. */
    labelledby?: string;
    /** Stretch across the container width with equal-share segments. */
    fullWidth?: boolean;
  }

  let { value = $bindable(), options, onValueChange, labelledby, fullWidth = false }: Props = $props();
</script>

<!-- One choice of a few, so it is a radio group (arrow keys move the choice). -->
<RadioGroup.Root
  bind:value
  {onValueChange}
  orientation="horizontal"
  aria-labelledby={labelledby}
  class={fullWidth ? 'picos-segmented full-width' : 'picos-segmented'}
>
  {#each options as option (option.value)}
    <RadioGroup.Item value={option.value} class="picos-segment">{option.label}</RadioGroup.Item>
  {/each}
</RadioGroup.Root>

<style>
  /* Soft recessed well with non-overlapping flex segments (Option A). */
  :global(.picos-segmented) {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    gap: 2px;
    padding: 3px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface-well);
  }

  :global(.picos-segmented.full-width) {
    display: flex;
    width: 100%;
  }

  :global(.picos-segment) {
    display: inline-flex;
    flex: 1 0 auto;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    height: calc(var(--control-height) - 6px);
    padding: 0 calc(10px * var(--ui-scale));
    border: 0;
    border-radius: calc(var(--radius-control) - 2px);
    background: transparent;
    color: var(--text-secondary);
    font: var(--text-footnote);
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease),
      box-shadow var(--duration-fast) var(--ease);
  }

  :global(.picos-segmented.full-width .picos-segment) {
    flex: 1 1 0;
    min-width: max-content;
    padding: 0 var(--space-2);
  }

  :global(.picos-segment:hover:not([data-state='checked'])) {
    color: var(--text);
  }

  :global(.picos-segment[data-state='checked']) {
    background: var(--surface-raised);
    box-shadow: var(--shadow-pill);
    color: var(--text);
    font-weight: 600;
  }
</style>
