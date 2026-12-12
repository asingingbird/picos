<script lang="ts">
  import { AppWindow, Monitor, Scan } from '@lucide/svelte';

  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { CapturePurpose } from '../../lib/ipc/api';

  interface Props {
    open?: boolean;
    onchoose: (purpose: Extract<CapturePurpose, 'screenshotWindow' | 'screenshotArea' | 'screenshotFullscreen'>) => void;
  }

  let { open = $bindable(false), onchoose }: Props = $props();

  function pick(purpose: Extract<CapturePurpose, 'screenshotWindow' | 'screenshotArea' | 'screenshotFullscreen'>): void {
    open = false;
    onchoose(purpose);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!open || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === '1') {
      event.preventDefault();
      pick('screenshotWindow');
    } else if (event.key === '2') {
      event.preventDefault();
      pick('screenshotArea');
    } else if (event.key === '3') {
      event.preventDefault();
      pick('screenshotFullscreen');
    }
  }
</script>

<svelte:window {onkeydown} />

<Sheet bind:open title={t('action.screenshot')} closeLabel={t('capture.cancel')} width="calc(380px * var(--ui-scale))">
  <div class="body">
    <p class="hint">{t('capture.chooser.hint')}</p>
    <div class="options">
      <button type="button" class="option" onclick={() => pick('screenshotWindow')}>
        <span class="icon" aria-hidden="true"><AppWindow size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('capture.chooser.window')}</span>
          <span class="detail">{t('capture.chooser.windowDetail')}</span>
        </span>
        <kbd>1</kbd>
      </button>
      <button type="button" class="option" onclick={() => pick('screenshotArea')}>
        <span class="icon" aria-hidden="true"><Scan size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('capture.chooser.area')}</span>
          <span class="detail">{t('capture.chooser.areaDetail')}</span>
        </span>
        <kbd>2</kbd>
      </button>
      <button type="button" class="option" onclick={() => pick('screenshotFullscreen')}>
        <span class="icon" aria-hidden="true"><Monitor size={18} strokeWidth={1.5} /></span>
        <span class="copy">
          <span class="name">{t('capture.chooser.fullscreen')}</span>
          <span class="detail">{t('capture.chooser.fullscreenDetail')}</span>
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
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    background: var(--surface-card);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease;
  }

  .option:hover {
    background: var(--fill-hover);
    border-color: var(--border-strong);
  }

  .option:active {
    background: var(--fill-pressed);
  }

  .icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: calc(34px * var(--ui-scale));
    height: calc(34px * var(--ui-scale));
    border-radius: var(--radius-control);
    background: var(--surface-well);
    color: var(--text);
  }

  .copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }

  .name {
    font: var(--text-body);
    font-weight: 500;
  }

  .detail {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: calc(22px * var(--ui-scale));
    height: calc(22px * var(--ui-scale));
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: calc(5px * var(--ui-scale));
    background: var(--surface-well);
    color: var(--text-secondary);
    font: var(--text-caption);
    font-weight: 600;
    line-height: 1;
  }
</style>
