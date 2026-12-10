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
    if (await ocrModels.download()) {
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
    <ScanText size={32} strokeWidth={1.25} />
    <p>{t('ocr.downloadBody', { size: size(ocrModels.remaining) })}</p>
    {#if progress}
      <div
        class="track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={progress.total}
        aria-valuenow={progress.done}
        aria-valuetext={t('ocr.progress', { done: size(progress.done), total: size(progress.total) })}
      >
        <div class="fill" style:width="{share * 100}%"></div>
      </div>
      <span class="detail tabular">{t('ocr.progress', { done: size(progress.done), total: size(progress.total) })}</span>
    {:else if ocrModels.failure}
      <p class="failure" role="alert">{t(failureMessage(ocrModels.failure))}</p>
    {/if}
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
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-5) var(--space-4);
    color: var(--text-secondary);
    text-align: center;
  }

  p {
    margin: 0;
    color: var(--text);
    font: var(--text-body);
  }

  .failure {
    color: var(--danger-text);
  }

  .track {
    width: 100%;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--fill-hover);
  }

  .fill {
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width var(--duration-fast) linear;
  }

  .detail {
    font: var(--text-footnote);
  }

  .footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4) var(--space-4);
  }
</style>
