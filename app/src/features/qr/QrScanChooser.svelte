<script lang="ts">
  import { ClipboardPaste, ScanLine, ScanQrCode } from '@lucide/svelte';

  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';

  interface Props {
    open: boolean;
    /** Whether an image is currently open to scan. */
    hasImage: boolean;
    onimage: () => void;
    onscreen: () => void;
    onclipboard: () => void;
  }

  let { open = $bindable(false), hasImage, onimage, onscreen, onclipboard }: Props = $props();

  function choose(action: () => void): void {
    open = false;
    action();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!open) return;
    if (event.key === '1' && hasImage) {
      event.preventDefault();
      choose(onimage);
    } else if (event.key === '2') {
      event.preventDefault();
      choose(onscreen);
    } else if (event.key === '3') {
      event.preventDefault();
      choose(onclipboard);
    }
  }
</script>

<svelte:window {onkeydown} />

<Sheet bind:open title={t('action.scanQr')} closeLabel={t('qr.close')} width="calc(360px * var(--ui-scale))">
  <div class="body">
    <p class="hint">{t('qr.chooser.hint')}</p>
    <div class="options" role="group" aria-label={t('action.scanQr')}>
      <button type="button" class="option" disabled={!hasImage} onclick={() => choose(onimage)}>
        <span class="icon"><ScanQrCode size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('qr.chooser.image')}</span>
          <span class="desc">{t(hasImage ? 'qr.chooser.imageDetail' : 'qr.chooser.noImage')}</span>
        </span>
        <kbd>1</kbd>
      </button>
      <button type="button" class="option" onclick={() => choose(onscreen)}>
        <span class="icon"><ScanLine size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('qr.chooser.screen')}</span>
          <span class="desc">{t('qr.chooser.screenDetail')}</span>
        </span>
        <kbd>2</kbd>
      </button>
      <button type="button" class="option" onclick={() => choose(onclipboard)}>
        <span class="icon"><ClipboardPaste size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('qr.chooser.clipboard')}</span>
          <span class="desc">{t('qr.chooser.clipboardDetail')}</span>
        </span>
        <kbd>3</kbd>
      </button>
    </div>
  </div>
</Sheet>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5) var(--space-5);
  }

  .hint {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .options {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .option {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: calc(10px * var(--ui-scale)) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: var(--surface-card);
    color: var(--text);
    text-align: left;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease);
  }

  .option:hover:not(:disabled) {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  .option:active:not(:disabled) {
    background: var(--fill-pressed);
  }

  .option:disabled {
    opacity: 0.45;
  }

  .icon {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: calc(34px * var(--ui-scale));
    height: calc(34px * var(--ui-scale));
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--accent-text);
  }

  .copy {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .name {
    font: var(--text-body);
    font-weight: 500;
  }

  .desc {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  kbd {
    flex-shrink: 0;
    padding: 2px calc(6px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(4px * var(--ui-scale));
    background: var(--surface);
    color: var(--text-secondary);
    font: var(--text-caption);
  }
</style>
