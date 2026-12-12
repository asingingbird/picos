<script lang="ts">
  import { ChevronsUpDown } from '@lucide/svelte';
  import { Select } from 'bits-ui';

  interface Option {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    options: readonly Option[];
    onValueChange: (value: string) => void;
    /** The ID of the element that names the control. */
    labelledby?: string;
  }

  let { value, options, onValueChange, labelledby }: Props = $props();

  const selected = $derived(options.find((option) => option.value === value)?.label ?? '');
</script>

<!-- A pop-up list of options, like a macOS pop-up button. -->
<Select.Root type="single" {value} {onValueChange}>
  <Select.Trigger class="picos-select" aria-labelledby={labelledby}>
    <span class="label">{selected}</span>
    <ChevronsUpDown size={14} strokeWidth={1.5} />
  </Select.Trigger>
  <Select.Portal>
    <Select.Content class="picos-select-list" sideOffset={4}>
      <Select.Viewport>
        {#each options as option (option.value)}
          <Select.Item value={option.value} label={option.label} class="picos-select-item">
            {option.label}
          </Select.Item>
        {/each}
      </Select.Viewport>
    </Select.Content>
  </Select.Portal>
</Select.Root>

<style>
  :global(.picos-select) {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    height: var(--control-height);
    padding: 0 var(--space-2) 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    color: var(--text);
    font: var(--text-body);
    transition: background-color var(--duration-fast) var(--ease);
  }

  :global(.picos-select:hover) {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  :global(.picos-select svg) {
    display: block;
    flex: none;
    color: var(--text-secondary);
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.picos-select-list) {
    z-index: 90;
    min-width: var(--bits-select-anchor-width);
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    outline: none;
  }

  :global(.picos-select-item) {
    display: flex;
    align-items: center;
    height: calc(var(--control-height) - var(--space-1));
    padding: 0 var(--space-2);
    border-radius: calc(var(--radius-control) - 2px);
    color: var(--text);
    font: var(--text-body);
    outline: none;
    white-space: nowrap;
  }

  :global(.picos-select-item[data-selected]) {
    font-weight: 600;
  }

  :global(.picos-select-item[data-highlighted]) {
    background: var(--accent-fill);
    color: var(--on-accent);
  }
</style>
