<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title?: string;
    /** `Row`s. */
    children: Snippet;
  }

  let { title, children }: Props = $props();
</script>

<!-- Rows grouped in an inset box, as in macOS System Settings. -->
<section class="group">
  {#if title}<h3>{title}</h3>{/if}
  <div class="box">{@render children()}</div>
</section>

<style>
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  h3 {
    margin: 0;
    padding: 0 var(--space-1);
    color: var(--text-secondary);
    font: var(--text-headline);
  }

  .box {
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface);
  }
</style>
