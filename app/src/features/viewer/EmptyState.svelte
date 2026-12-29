<script lang="ts">
  import { ImagePlus } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, type RecentFile } from '../../lib/ipc/api';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel } from '../../lib/shortcuts';

  interface Props {
    onopen: () => void;
    onopenphotos?: () => void;
    pickingPhotos?: boolean;
    onopenrecent: (path: string) => void;
  }

  let { onopen, onopenphotos, pickingPhotos = false, onopenrecent }: Props = $props();

  /** Recent files shown under the Open button. */
  const SHOWN_RECENT = 5;

  let recent = $state<RecentFile[]>([]);
  const shortcut = $derived(shortcutLabel('open', settings.value.shortcuts));

  onMount(() => {
    api
      .recentFiles()
      .then((files) => (recent = files.slice(0, SHOWN_RECENT)))
      // Without the list, the empty state still offers Open.
      .catch(() => {});
  });

  function folderOf(path: string): string {
    const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
    return cut > 0 ? path.slice(0, cut) : path;
  }

  async function clear(): Promise<void> {
    await api.clearRecent();
    recent = [];
  }
</script>

<div class="empty">
  <div class="hero-icon">
    <ImagePlus size={28} strokeWidth={1.5} />
  </div>
  <h1>{t('viewer.empty.title')}</h1>
  <p>
    {shortcut ? t('viewer.empty.hint', { shortcut }) : t('viewer.empty.hintNoShortcut')}
  </p>
  <div class="actions">
    <Button variant="primary" onclick={onopen}>{t('viewer.open')}</Button>
    {#if onopenphotos}
      <Button variant="secondary" disabled={pickingPhotos} onclick={onopenphotos}>{t('viewer.openPhotos')}</Button>
    {/if}
  </div>

  {#if recent.length > 0}
    <section class="recent picos-card" aria-labelledby="recent-heading">
      <header>
        <h2 id="recent-heading" class="picos-section-title">{t('recent.title')}</h2>
        <button type="button" class="clear" onclick={clear}>{t('recent.clear')}</button>
      </header>
      <ul>
        {#each recent as file (file.path)}
          {@const ext = file.name.includes('.') ? file.name.slice(file.name.lastIndexOf('.') + 1).toUpperCase() : ''}
          <li>
            <button type="button" class="file" title={file.path} onclick={() => onopenrecent(file.path)}>
              <div class="file-main">
                <span class="name">{file.name}</span>
                {#if ext}<span class="picos-pill-badge">{ext}</span>{/if}
              </div>
              <span class="folder">{folderOf(file.path)}</span>
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-4);
    color: var(--text-tertiary);
    text-align: center;
  }

  .hero-icon {
    display: grid;
    place-items: center;
    width: calc(56px * var(--ui-scale));
    height: calc(56px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(14px * var(--ui-scale));
    background: var(--surface-card);
    box-shadow: var(--shadow-pill);
    color: var(--text-secondary);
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

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  .recent {
    width: min(calc(380px * var(--ui-scale)), 86vw);
    margin-top: var(--space-6);
    gap: var(--space-2);
    text-align: left;
  }

  .recent header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--space-1);
  }

  .clear {
    padding: 2px var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--accent-text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .clear:hover {
    background: var(--fill-hover);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .file {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: calc(6px * var(--ui-scale)) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .file-main {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-width: 0;
  }

  .file:hover {
    background: var(--fill-hover);
  }

  .file:active {
    background: var(--fill-pressed);
  }

  .name,
  .folder {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    color: var(--text);
    font: var(--text-body);
  }

  .folder {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }
</style>
