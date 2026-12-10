<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { Checkbox } from 'bits-ui';

  interface Props {
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    label: string;
  }

  let { checked, onCheckedChange, label }: Props = $props();

  const uid = $props.id();
</script>

<!-- A macOS-style check box with its label beside it. -->
<span class="option">
  <Checkbox.Root id={uid} {checked} {onCheckedChange} class="picos-checkbox">
    {#snippet children({ checked })}
      {#if checked}<Check size={12} strokeWidth={3} />{/if}
    {/snippet}
  </Checkbox.Root>
  <label for={uid}>{label}</label>
</span>

<style>
  .option {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  :global(.picos-checkbox) {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: calc(16px * var(--ui-scale));
    height: calc(16px * var(--ui-scale));
    padding: 0;
    border: 1px solid var(--border-control);
    border-radius: calc(4px * var(--ui-scale));
    background: var(--bg);
    color: var(--on-accent);
  }

  :global(.picos-checkbox[data-state='checked']) {
    border-color: var(--accent);
    background: var(--accent);
  }

  label {
    color: var(--text);
    font: var(--text-body);
  }
</style>
