<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { onMount, tick } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, CAPTURE_COUNTDOWN } from '../../lib/ipc/api';

  /** Room around the panel for its shadow, in CSS pixels. */
  const MARGIN = 20;

  /** Seconds left before the screen is captured; null until Rust says. */
  let seconds = $state<number | null>(null);
  /** Whether Rust has sized and placed the window, which the panel waits for. */
  let placed = $state(false);
  let panel = $state<HTMLElement>();

  onMount(() => {
    const stop = listen<number>(CAPTURE_COUNTDOWN, ({ payload }) => {
      if (payload > 0) seconds = payload;
    });
    // Asked after listening, so a second that passes in between is not missed.
    void stop
      .then(() => api.countdownSeconds())
      .then(async (left) => {
        seconds ??= left;
        await tick();
        if (!panel) return;
        // The panel at its widest, with the most seconds it will show.
        const { width, height } = panel.getBoundingClientRect();
        await api.placeCountdown(Math.ceil(width) + 2 * MARGIN, Math.ceil(height) + 2 * MARGIN);
        placed = true;
      })
      .catch((error: unknown) => console.error('picos: could not place the countdown', error));
    return () => void stop.then((unlisten) => unlisten());
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    void api.cancelCapture();
  }
</script>

<svelte:window {onkeydown} />

<!-- The screenshot delay (DESIGN.md §6.5), in a window of its own that Rust
     keeps in front on the screen the pointer is on (`countdown.rs`). Rust
     closes it a moment before the screen is captured. -->
{#if seconds !== null}
  <div class="countdown" class:placed role="status" bind:this={panel}>
    <span class="seconds tabular" aria-hidden="true">{seconds}</span>
    <span class="label">{t('capture.countdown', { seconds })}</span>
    <Button onclick={() => void api.cancelCapture()}>{t('capture.cancel')}</Button>
  </div>
{/if}

<style>
  :global(html.countdown-window),
  :global(html.countdown-window body) {
    overflow: hidden;
    background: transparent;
  }

  /* Its own size whatever the window's, which is 1 × 1 until Rust sizes it to this. */
  .countdown {
    position: fixed;
    top: 50%;
    left: 50%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    width: max-content;
    min-width: calc(180px * var(--ui-scale));
    padding: var(--space-5) var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    transform: translate(-50%, -50%);
    visibility: hidden;
  }

  .countdown.placed {
    visibility: visible;
  }

  .seconds {
    font: var(--text-title2);
    font-size: calc(48px * var(--ui-scale));
    line-height: 1;
  }

  .label {
    color: var(--text-secondary);
    font: var(--text-body);
  }
</style>
