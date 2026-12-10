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
    onopenrecent: (path: string) => void;
  }

  let { onopen, onopenrecent }: Props = $props();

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
  <ImagePlus size={40} strokeWidth={1.25} />
  <h1>{t('viewer.empty.title')}</h1>
  <p>
    {shortcut ? t('viewer.empty.hint', { shortcut }) : t('viewer.empty.hintNoShortcut')}
  </p>
  <Button variant="primary" onclick={onopen}>{t('viewer.open')}</Button>

  {#if recent.length > 0}
    <section class="recent" aria-labelledby="recent-heading">
      <header>
        <h2 id="recent-heading">{t('recent.title')}</h2>
        <button type="button" class="clear" onclick={clear}>{t('recent.clear')}</button>
      </header>
      <ul>
        {#each recent as file (file.path)}
          <li>
            <button type="button" class="file" title={file.path} onclick={() => onopenrecent(file.path)}>
              <span class="name">{file.name}</span>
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

  .recent {
    width: min(360px, 80vw);
    margin-top: var(--space-8);
    text-align: left;
  }

  .recent header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    padding: 0 var(--space-2) var(--space-1);
  }

  h2 {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-caption);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .clear {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent-text);
    font: var(--text-footnote);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .file {
    display: flex;
    flex-direction: column;
    width: 100%;
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease);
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
