<script lang="ts">
  import { ScanText } from '@lucide/svelte';
  import { onDestroy } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import { formatFileSize } from '../inspector/format';
  import { failureMessage, ocrModels } from './ocr-models.svelte';

  interface Props {
    open: boolean;
    /** Called once everything is downloaded, as the sheet closes. */
    ondownloaded: () => void;
  }

  let { open = $bindable(), ondownloaded }: Props = $props();

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const progress = $derived(ocrModels.progress);
  const share = $derived(progress && progress.total > 0 ? progress.done / progress.total : 0);

  async function download(): Promise<void> {
    if ((await ocrModels.download()) && open) {
      open = false;
      ondownloaded();
    }
  }

  // Closing the sheet stops the download; the next one resumes it.
  $effect(() => {
    if (!open) ocrModels.cancel();
  });
  onDestroy(() => ocrModels.cancel());
</script>

<!-- Asks before OCR's first download, then shows it (DESIGN.md §6.8). -->
<Sheet bind:open title={t('ocr.downloadTitle')} closeLabel={t('ocr.close')} width="calc(440px * var(--ui-scale))">
  <div class="body">
    <div class="card picos-card">
      <div class="icon-badge"><ScanText size={24} strokeWidth={1.5} /></div>
      <p>{t('ocr.downloadBody', { size: size(ocrModels.remaining) })}</p>
      {#if progress}
        <div
          class="picos-progress"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={progress.total}
          aria-valuenow={progress.done}
          aria-valuetext={t('ocr.progress', { done: size(progress.done), total: size(progress.total) })}
        >
          <div class="picos-progress-fill" style:width="{share * 100}%"></div>
        </div>
        <span class="detail tabular">{t('ocr.progress', { done: size(progress.done), total: size(progress.total) })}</span>
      {:else if ocrModels.failure}
        <p class="failure" role="alert">{t(failureMessage(ocrModels.failure))}</p>
      {/if}
    </div>
  </div>
  <footer class="footer">
    {#if progress}
      <Button onclick={() => ocrModels.cancel()}>{t('ocr.cancel')}</Button>
    {:else}
      <Button onclick={() => (open = false)}>{t('ocr.cancel')}</Button>
      <Button variant="primary" onclick={() => void download()}>
        {t(ocrModels.failure ? 'ocr.tryAgain' : 'ocr.download')}
      </Button>
    {/if}
  </footer>
</Sheet>

<style>
  .body {
    padding: var(--space-4) var(--space-5);
  }

  .card {
    align-items: center;
    padding: var(--space-5) var(--space-4);
    text-align: center;
  }

  .icon-badge {
    display: grid;
    place-items: center;
    width: calc(48px * var(--ui-scale));
    height: calc(48px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--ui-scale));
    background: var(--surface);
    color: var(--accent-text);
  }

  p {
    margin: 0;
    color: var(--text);
    font: var(--text-body);
  }

  .failure {
    color: var(--danger-text);
  }

  .detail {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }
</style>
