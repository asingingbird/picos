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
  }

  let { value = $bindable(), options, onValueChange, labelledby }: Props = $props();
</script>

<!-- One choice of a few, so it is a radio group (arrow keys move the choice). -->
<RadioGroup.Root
  bind:value
  {onValueChange}
  orientation="horizontal"
  aria-labelledby={labelledby}
  class="picos-segmented"
>
  {#each options as option (option.value)}
    <RadioGroup.Item value={option.value} class="picos-segment">{option.label}</RadioGroup.Item>
  {/each}
</RadioGroup.Root>

<style>
  /* Equal columns as wide as the widest label. */
  :global(.picos-segmented) {
    display: inline-grid;
    grid-auto-columns: 1fr;
    grid-auto-flow: column;
    flex-shrink: 0;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-control);
    background: var(--fill-hover);
  }

  :global(.picos-segment) {
    min-width: calc(var(--control-height) * 1.6);
    height: calc(var(--control-height) - 4px);
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: calc(var(--radius-control) - 2px);
    background: transparent;
    color: var(--text);
    font: var(--text-body);
    white-space: nowrap;
    transition: background-color var(--duration-fast) var(--ease);
  }

  :global(.picos-segment:hover:not([data-state='checked'])) {
    background: var(--fill-hover);
  }

  /* The outline marks the chosen segment at 3:1 (WCAG 1.4.11); the raised fill alone would not. */
  :global(.picos-segment[data-state='checked']) {
    border-color: var(--border-control);
    background: var(--surface-raised);
  }
</style>
