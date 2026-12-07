<script lang="ts">
  import { Tooltip } from 'bits-ui';

  interface Props {
    text: string;
    /** Shortcut hint shown after the text, e.g. `⌘O`. */
    shortcut?: string;
    side?: 'top' | 'bottom' | 'left' | 'right';
  }

  let { text, shortcut, side = 'bottom' }: Props = $props();
</script>

<Tooltip.Portal>
  <Tooltip.Content class="picos-tooltip" {side} sideOffset={6}>
    <span>{text}</span>
    {#if shortcut}<kbd>{shortcut}</kbd>{/if}
  </Tooltip.Content>
</Tooltip.Portal>

<style>
  :global(.picos-tooltip) {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    font: var(--text-footnote);
    white-space: nowrap;
    z-index: 100;
    animation: tooltip-in var(--duration-medium) var(--ease);
  }

  :global(.picos-tooltip kbd) {
    color: var(--text-secondary);
  }

  @keyframes tooltip-in {
    from {
      opacity: 0;
    }
  }
</style>
