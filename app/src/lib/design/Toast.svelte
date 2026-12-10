<script lang="ts">
  import { fly, type FlyParams } from 'svelte/transition';

  import { milliseconds } from '../motion';
  import { toasts } from '../toast.svelte';

  /** Fly distance, scaled by `--motion`. */
  const OFFSET_PX = -8;

  /**
   * The fly, read from the motion tokens each time it plays, so the OS
   * "reduce motion" setting (tokens.css) leaves only a short fade, even when
   * it changes while picos runs.
   */
  function motion(): FlyParams {
    const root = getComputedStyle(document.documentElement);
    return {
      y: OFFSET_PX * Number(root.getPropertyValue('--motion')),
      duration: milliseconds(root.getPropertyValue('--duration-medium')),
    };
  }
</script>

<div class="region" role="status" aria-live="polite">
  {#if toasts.current}
    {@const toast = toasts.current}
    {#key toast.id}
      <!-- Global: a local transition plays only when its own block comes
           and goes, so the first toast, which comes with the `if`, and the
           last, which goes with it, would not move. -->
      <div class="toast" transition:fly|global={motion()}>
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
    color: var(--accent-text);
    font: var(--text-headline);
  }
</style>
