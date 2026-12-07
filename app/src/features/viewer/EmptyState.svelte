<script lang="ts">
  import { ImagePlus } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { modLabel } from '../../lib/shortcuts';

  let { onopen }: { onopen: () => void } = $props();
</script>

<div class="empty">
  <ImagePlus size={40} strokeWidth={1.25} />
  <h1>{t('viewer.empty.title')}</h1>
  <p>{t('viewer.empty.hint', { shortcut: modLabel('O') })}</p>
  <Button variant="primary" onclick={onopen}>{t('viewer.open')}</Button>
</div>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-tertiary);
    text-align: center;
  }

  h1 {
    margin: var(--space-2) 0 0;
    color: var(--text);
    font: var(--text-title3);
  }

  p {
    margin: 0 0 var(--space-3);
    color: var(--text-secondary);
    font: var(--text-body);
  }
</style>
