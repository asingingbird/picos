<script lang="ts">
  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';

  interface Props {
    /** Seconds left before the screen is captured. */
    seconds: number;
    oncancel: () => void;
  }

  let { seconds, oncancel }: Props = $props();
</script>

<!-- The screenshot delay (DESIGN.md §6.5). It leaves without a transition:
     the screen is captured a moment after it goes, and it must be gone. -->
<div class="countdown" role="status">
  <span class="seconds tabular" aria-hidden="true">{seconds}</span>
  <span class="label">{t('capture.countdown', { seconds })}</span>
  <Button onclick={oncancel}>{t('capture.cancel')}</Button>
</div>

<style>
  .countdown {
    position: absolute;
    top: 50%;
    left: 50%;
    z-index: 60;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    min-width: calc(180px * var(--ui-scale));
    padding: var(--space-5) var(--space-6);
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface-raised);
    box-shadow: var(--shadow-modal);
    color: var(--text);
    transform: translate(-50%, -50%);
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
