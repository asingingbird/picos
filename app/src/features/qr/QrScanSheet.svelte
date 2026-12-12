<script lang="ts">
  import { onDestroy } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import { COPIED_MS } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, type QrFound } from '../../lib/ipc/api';
  import { copied, headline, opensInBrowser } from './qr';

  interface Props {
    open: boolean;
    /** The codes found, in the order Rust found them. */
    found: readonly QrFound[];
  }

  let { open = $bindable(), found }: Props = $props();

  /**
   * What the last action on a result did, told beside it: the sheet covers
   * the window's toasts.
   */
  let outcome = $state<{ index: number; copied: boolean; message?: string } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  function tell(next: NonNullable<typeof outcome>): void {
    clearTimeout(timer);
    outcome = next;
    if (next.copied) timer = setTimeout(() => (outcome = null), COPIED_MS);
  }

  async function copy(result: QrFound, index: number): Promise<void> {
    try {
      await api.copyText(copied(result.content, result.text));
      tell({ index, copied: true });
    } catch {
      tell({ index, copied: false, message: t('qr.copyFailed') });
    }
  }

  function openAddress(url: string, index: number): void {
    void api.openScannedUrl(url).catch(() => tell({ index, copied: false, message: t('qr.openFailed') }));
  }
</script>

<!-- What a scan found (DESIGN.md §6.6): each code's content, read as its type, and what to do with it. -->
<Sheet bind:open title={t('qr.scanTitle')} closeLabel={t('qr.close')}>
  <ol class="results">
    {#each found as result, index (index)}
      <li class="picos-card">
        <div class="head-row">
          <span class="picos-pill-badge accent">{t(`qr.kind.${result.content.kind}`)}</span>
        </div>
        <div class="headline">{headline(result.content)}</div>
        {#if result.content.kind === 'wifi'}
          <div class="detail">
            {t('qr.security', { security: t(`qr.security.${result.content.security}`) })}
            {#if result.content.hidden}· {t('qr.hidden')}{/if}
          </div>
        {:else if result.content.kind === 'vcard'}
          {#each [result.content.phone, result.content.email, result.content.organization, result.content.url] as line, at (at)}
            {#if line}<div class="detail">{line}</div>{/if}
          {/each}
        {:else if result.content.kind === 'email' && result.content.subject}
          <div class="detail">{result.content.subject}</div>
        {/if}
        <div class="actions">
          {#if opensInBrowser(result.content)}
            {@const url = result.content.url}
            <Button variant="primary" size="sm" onclick={() => openAddress(url, index)}>{t('qr.open')}</Button>
          {/if}
          <Button variant={opensInBrowser(result.content) ? 'secondary' : 'primary'} size="sm" onclick={() => void copy(result, index)}>
            {@const done = outcome?.index === index && outcome.copied}
            {@const password = result.content.kind === 'wifi' && result.content.password}
            <CopyIcon copied={done} size={14} strokeWidth={1.75} />
            {t(done ? (password ? 'qr.copiedPassword' : 'qr.copied') : password ? 'qr.copyPassword' : 'qr.copy')}
          </Button>
          <span class="status" role="status">
            {#if outcome?.index === index && outcome.message}{outcome.message}{/if}
          </span>
        </div>
      </li>
    {/each}
  </ol>
</Sheet>

<style>
  .results {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    margin: 0;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
    scrollbar-gutter: stable;
    list-style: none;
  }

  .head-row {
    display: flex;
    align-items: center;
  }

  .headline {
    overflow-wrap: anywhere;
    color: var(--text);
    font: var(--text-headline);
    user-select: text;
  }

  .detail {
    color: var(--text-secondary);
    font: var(--text-footnote);
    overflow-wrap: anywhere;
    user-select: text;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .status {
    color: var(--danger-text);
    font: var(--text-footnote);
  }
</style>
