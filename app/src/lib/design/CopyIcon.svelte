<script lang="ts">
  import { Check, Copy } from '@lucide/svelte';
  import type { Component } from 'svelte';
  import { scale } from 'svelte/transition';

  import { reducedMotion } from '../motion';

  interface Props {
    /** Whether its button just copied (`Copied`): a green check, else the icon. */
    copied: boolean;
    /** The icon at rest; the clipboard's by default. */
    icon?: Component<{ size?: number; strokeWidth?: number }>;
    size?: number;
    strokeWidth?: number;
  }

  let { copied, icon: Icon = Copy, size = 16, strokeWidth = 1.5 }: Props = $props();

  /** The icon swapped in grows into place, as in buddy. */
  const pop = (node: Element) => scale(node, { duration: reducedMotion() ? 0 : 150, start: 0.4 });
</script>

<!-- A copy button's icon (DESIGN.md §7.4): a green check for a moment after a copy, then the icon again. -->
{#key copied}
  <span class="icon" class:copied in:pop>
    {#if copied}<Check {size} strokeWidth={strokeWidth + 0.5} />{:else}<Icon {size} {strokeWidth} />{/if}
  </span>
{/key}

<style>
  .icon {
    display: inline-grid;
    place-items: center;
  }

  .copied {
    color: var(--success-text);
  }
</style>
