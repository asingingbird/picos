<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    /** ID of the label; the control names itself with `aria-labelledby`. The detail gets `{id}-detail`. */
    id: string;
    label: string;
    detail?: string;
    /** The control. */
    children: Snippet;
  }

  let { id, label, detail, children }: Props = $props();
</script>

<div class="row">
  <div class="text">
    <span class="label" {id}>{label}</span>
    {#if detail}<span class="detail" id="{id}-detail">{detail}</span>{/if}
  </div>
  <div class="control">{@render children()}</div>
</div>

<style>
  /* A label on the left and its control on the right, wrapping below when narrow. */
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    min-height: calc(var(--control-height) + 2 * var(--space-3));
    padding: var(--space-3) var(--space-4);
  }

  .row:not(:first-child) {
    border-top: 1px solid var(--border);
  }

  .text {
    display: flex;
    flex: 1 1 calc(180px * var(--ui-scale));
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .detail {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .control {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-left: auto;
  }
</style>
