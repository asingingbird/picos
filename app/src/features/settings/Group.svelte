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
  {#if title}<h3 class="picos-section-title">{title}</h3>{/if}
  <div class="box">{@render children()}</div>
</section>

<style>
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  :global(.group) + .group {
    margin-top: var(--space-5);
  }

  h3 {
    padding: var(--space-1) var(--space-1) 0;
  }

  .box {
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: var(--surface-card);
  }
</style>
