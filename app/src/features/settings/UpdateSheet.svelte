<script lang="ts">
  import { Channel } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { ExternalLink, RefreshCw } from '@lucide/svelte';
  import { onDestroy } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { i18n, t, type MessageKey } from '../../lib/i18n/index.svelte';
  import { api, errorKind, type AvailableUpdate, type CommandErrorKind, type DownloadProgress } from '../../lib/ipc/api';
  import { platform } from '../../lib/platform';
  import { formatFileSize } from '../inspector/format';
  import { RELEASES_PAGE } from './release';

  interface Props {
    open: boolean;
    update: AvailableUpdate;
    /** Whether an image has edits that installing would lose. */
    unsaved: boolean;
  }

  let { open = $bindable(), update, unsaved }: Props = $props();

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  /** Set while the download runs; null before it starts and after it fails. */
  let progress = $state<DownloadProgress | null>(null);
  /** Once the bundle is downloaded and checked: picos is about to close or restart. */
  let installing = $state(false);
  let failure = $state<CommandErrorKind | null>(null);
  const share = $derived(progress && progress.total > 0 ? progress.done / progress.total : 0);

  function failureMessage(kind: CommandErrorKind): MessageKey {
    switch (kind) {
      case 'offline':
      case 'damaged':
      case 'denied':
        return `update.error.${kind}`;
      default:
        return 'update.error.other';
    }
  }

  async function install(): Promise<void> {
    failure = null;
    progress = { done: 0, total: 0 };
    const channel = new Channel<DownloadProgress>();
    channel.onmessage = (next) => {
      if (!progress) return;
      progress = next;
      installing = Boolean(next.installing) || (next.total > 0 && next.done >= next.total);
    };
    try {
      // Resolves only if the install fails: on success picos exits or restarts.
      await api.updateInstall(channel);
    } catch (error) {
      const kind = errorKind(error);
      if (kind !== 'cancelled') failure = kind;
    }
    progress = null;
    installing = false;
  }

  function cancel(): void {
    void api.updateCancel();
  }

  // Reset stale errors on reopen; closing the sheet stops a download in progress.
  $effect(() => {
    if (open && !progress) failure = null;
    if (!open && progress && !installing) cancel();
  });
  onDestroy(() => {
    if (progress && !installing) cancel();
  });
</script>

<!-- Installs a newer picos (DESIGN.md §10.4). -->
<Sheet
  bind:open
  title={t('update.title', { version: update.version })}
  closeLabel={t('update.close')}
  dismissible={!installing}
  width="calc(440px * var(--ui-scale))"
>
  <div class="body">
    <div class="card picos-card">
      <div class="icon-badge"><RefreshCw size={24} strokeWidth={1.5} /></div>
      <p>{t(platform === 'windows' ? 'update.body.windows' : 'update.body')}</p>
      {#if unsaved}
        <p class="warning">{t('update.unsaved')}</p>
      {/if}
      {#if progress}
        <div
          class="picos-progress"
          role="progressbar"
          aria-label={t('update.downloading')}
          aria-valuemin={0}
          aria-valuemax={progress.total || undefined}
          aria-valuenow={progress.total ? progress.done : undefined}
          aria-valuetext={installing
            ? t('update.installing')
            : progress.total
              ? t('update.progress', { done: size(progress.done), total: size(progress.total) })
              : size(progress.done)}
        >
          <div class="picos-progress-fill fill" class:indeterminate={!progress.total} style:width="{share * 100}%"></div>
        </div>
        <span class="detail tabular">
          {#if installing}
            {t('update.installing')}
          {:else if progress.total}
            {t('update.progress', { done: size(progress.done), total: size(progress.total) })}
          {:else}
            {size(progress.done)}
          {/if}
        </span>
      {:else if failure}
        <p class="failure" role="alert">{t(failureMessage(failure))}</p>
        {#if failure !== 'offline' && failure !== 'damaged'}
          <Button size="sm" onclick={() => void openUrl(RELEASES_PAGE)}>
            <ExternalLink size={14} strokeWidth={1.5} />
            {t('update.releasePage')}
          </Button>
        {/if}
      {/if}
    </div>
  </div>
  <footer class="footer">
    {#if progress}
      <Button disabled={installing} onclick={cancel}>{t('update.cancel')}</Button>
    {:else}
      <Button onclick={() => (open = false)}>{t('update.later')}</Button>
      <Button variant="primary" onclick={() => void install()}>
        {t(failure ? 'update.tryAgain' : 'update.installNow')}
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

  .warning {
    color: var(--warning-text);
  }

  .failure {
    color: var(--danger-text);
  }

  /* The size is not known yet: a segment that sweeps the track. */
  .fill.indeterminate {
    width: 30% !important;
    animation: sweep 1.2s var(--ease) infinite;
  }

  @keyframes sweep {
    from {
      translate: -100% 0;
    }
    to {
      translate: calc(100% / 0.3) 0;
    }
  }

  :global(:root[data-reduce-motion]) .fill.indeterminate {
    width: 100% !important;
    opacity: 0.4;
    animation: none;
  }

  .detail {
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
