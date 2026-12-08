<script lang="ts">
  import { ScanText } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';

  interface Props {
    /** Still recognizing: the bar says so and offers only Done. */
    reading: boolean;
    oncopyall: () => void;
    ondone: () => void;
  }

  let { reading, oncopyall, ondone }: Props = $props();
</script>

<!-- Floats over the image while its text layer shows (DESIGN.md §6.9). -->
<div class="bar" role="toolbar" aria-label={t('ocr.title')}>
  <span class="label" aria-live="polite">
    <ScanText size={16} strokeWidth={1.5} />
    {t(reading ? 'ocr.reading' : 'ocr.title')}
  </span>
  {#if !reading}
    <Button onclick={oncopyall}>{t('ocr.copyAll')}</Button>
  {/if}
  <Button variant="primary" onclick={ondone}>{t('ocr.done')}</Button>
</div>

<style>
  .bar {
    position: absolute;
    top: var(--space-3);
    left: 50%;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-1) var(--space-1) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
  }

  .label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-right: var(--space-1);
    color: var(--text-secondary);
    font: var(--text-headline);
    white-space: nowrap;
  }
</style>
