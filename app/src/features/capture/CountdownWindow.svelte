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
  let totalSeconds = $state<number>(1);
  /** Whether Rust has sized and placed the window, which the panel waits for. */
  let placed = $state(false);
  let panel = $state<HTMLElement>();

  const RING_R = 26;
  const RING_C = 2 * Math.PI * RING_R;
  const dashOffset = $derived(
    seconds !== null ? RING_C * (1 - Math.max(0, Math.min(1, seconds / Math.max(totalSeconds, 1)))) : 0,
  );

  onMount(() => {
    const stop = listen<number>(CAPTURE_COUNTDOWN, ({ payload }) => {
      if (payload > 0) {
        seconds = payload;
        if (payload > totalSeconds) totalSeconds = payload;
      }
    });
    // Asked after listening, so a second that passes in between is not missed.
    void stop
      .then(() => api.countdownSeconds())
      .then(async (left) => {
        seconds ??= left;
        totalSeconds = Math.max(totalSeconds, left);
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
    <div class="ring-wrap" aria-hidden="true">
      <svg class="ring" viewBox="0 0 64 64">
        <circle class="ring-track" cx="32" cy="32" r={RING_R} />
        <circle
          class="ring-fill"
          cx="32"
          cy="32"
          r={RING_R}
          stroke-dasharray={RING_C}
          stroke-dashoffset={dashOffset}
        />
      </svg>
      <span class="seconds tabular">{seconds}</span>
    </div>
    <span class="label">{t('capture.countdown', { seconds })}</span>
    <Button size="sm" onclick={() => void api.cancelCapture()}>{t('capture.cancel')}</Button>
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
    gap: var(--space-3);
    width: max-content;
    min-width: calc(188px * var(--ui-scale));
    padding: var(--space-5) var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface-raised);
    box-shadow: var(--shadow-modal);
    color: var(--text);
    transform: translate(-50%, -50%);
    visibility: hidden;
  }

  .countdown.placed {
    visibility: visible;
  }

  .ring-wrap {
    position: relative;
    display: grid;
    place-items: center;
    width: calc(64px * var(--ui-scale));
    height: calc(64px * var(--ui-scale));
  }

  .ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  .ring-track {
    fill: none;
    stroke: var(--surface-well);
    stroke-width: 4;
  }

  .ring-fill {
    fill: none;
    stroke: var(--accent);
    stroke-width: 4;
    stroke-linecap: round;
    transition: stroke-dashoffset var(--duration-slow) var(--ease);
  }

  .seconds {
    font: var(--text-title2);
    font-size: calc(28px * var(--ui-scale));
    line-height: 1;
  }

  .label {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }
</style>
