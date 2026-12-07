<script lang="ts">
  import { fly } from 'svelte/transition';

  import { toasts } from '../toast.svelte';

  /** Fly distance; reduced motion turns the movement into a fade (tokens.css). */
  const OFFSET_PX = -8;

  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
</script>

<div class="region" role="status" aria-live="polite">
  {#if toasts.current}
    {@const toast = toasts.current}
    {#key toast.id}
      <div class="toast" transition:fly={{ y: reduced ? 0 : OFFSET_PX, duration: 200 }}>
        <span>{toast.message}</span>
        {#if toast.action}
          <button
            type="button"
            onclick={() => {
              toast.action?.run();
              toasts.dismiss(toast.id);
            }}
          >
            {toast.action.label}
          </button>
        {/if}
      </div>
    {/key}
  {/if}
</div>

<style>
  .region {
    position: absolute;
    top: calc(var(--titlebar-height) + var(--space-3));
    left: 50%;
    z-index: 50;
    display: grid;
    transform: translateX(-50%);
    pointer-events: none;
  }

  .toast {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    grid-area: 1 / 1;
    max-width: min(480px, 80vw);
    padding: var(--space-2) var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    font: var(--text-body);
    white-space: nowrap;
    pointer-events: auto;
  }

  .toast span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  button {
    flex-shrink: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: var(--text-headline);
  }
</style>
