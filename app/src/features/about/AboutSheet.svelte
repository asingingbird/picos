<script lang="ts">
  import { ChevronLeft, Search } from '@lucide/svelte';
  import { getVersion } from '@tauri-apps/api/app';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { tick } from 'svelte';

  import icon from '../../../icon.svg';
  import Button from '../../lib/design/Button.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { offersOcr, offersUpscale } from '../../lib/platform';
  import {
    COPYRIGHT,
    filterNotices,
    LICENSE,
    loadNotices,
    NOTICE_KINDS,
    REPOSITORY,
    type Notice,
    type Notices,
  } from './about';

  interface Props {
    open: boolean;
  }

  let { open = $bindable() }: Props = $props();

  let view = $state<'about' | 'notices'>('about');
  /** The version Tauri reports, the workspace's `Cargo.toml` version. */
  let version = $state('');
  /** The notices once loaded, `failed` if they could not be. */
  let notices = $state.raw<Notices | 'failed' | null>(null);
  let query = $state('');
  /** The component last chosen in the list. */
  let chosen = $state.raw<Notice | null>(null);
  let content = $state<HTMLElement | null>(null);
  let search = $state<HTMLInputElement | null>(null);
  let list = $state<HTMLElement | null>(null);
  let text = $state<HTMLElement | null>(null);

  getVersion()
    .then((value) => (version = value))
    .catch(() => {});

  /** The components found, grouped by kind in the order the list shows them. */
  const groups = $derived.by(() => {
    if (!notices || notices === 'failed') return [];
    const found = filterNotices(notices.components, query);
    return NOTICE_KINDS.map((kind) => ({ kind, items: found.filter((item) => item.kind === kind) })).filter(
      (group) => group.items.length > 0,
    );
  });
  const ordered = $derived(groups.flatMap((group) => group.items));
  /** The component whose license shows: the one chosen while the search keeps it, else the first found. */
  const shown = $derived(chosen && ordered.includes(chosen) ? chosen : (ordered[0] ?? null));

  // Another component's license starts at its top.
  $effect(() => {
    if (shown) text?.scrollTo({ top: 0 });
  });

  async function showNotices(): Promise<void> {
    view = 'notices';
    if (notices === null || notices === 'failed') {
      notices = null;
      notices = await loadNotices().catch(() => 'failed' as const);
    }
    await tick();
    search?.focus();
  }

  async function showAbout(): Promise<void> {
    view = 'about';
    await tick();
    content?.querySelector<HTMLElement>('[data-notices]')?.focus();
  }

  async function choose(component: Notice | undefined): Promise<void> {
    if (!component) return;
    chosen = component;
    await tick();
    list?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }

  /** Arrow keys, Home, and End move through the list, as in a list box. */
  function onListKeydown(event: KeyboardEvent): void {
    const at = shown ? ordered.indexOf(shown) : -1;
    const last = ordered.length - 1;
    const next =
      event.key === 'ArrowDown'
        ? Math.min(at + 1, last)
        : event.key === 'ArrowUp'
          ? Math.max(at - 1, 0)
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? last
              : null;
    if (next === null) return;
    event.preventDefault();
    void choose(ordered[next]);
  }
</script>

<!-- About picos and its third-party notices (DESIGN.md §10.5). -->
<Sheet
  bind:open
  title={view === 'about' ? t('about.title') : t('about.notices')}
  closeLabel={t('about.close')}
  width={view === 'about' ? 'calc(420px * var(--ui-scale))' : 'calc(840px * var(--ui-scale))'}
  height={view === 'about' ? undefined : 'calc(600px * var(--ui-scale))'}
>
  {#if view === 'about'}
    <div class="about" bind:this={content}>
      <img class="icon" src={icon} alt="" />
      <p class="name">picos</p>
      {#if version}<p class="version picos-pill-badge tabular">{t('about.version', { version })}</p>{/if}
      <p class="legal">{t('about.license', { license: LICENSE })}<br />{COPYRIGHT}</p>
      {#if offersOcr || offersUpscale}<p class="note">{t('about.downloads')}</p>{/if}
      <div class="actions">
        <Button variant="plain" onclick={() => void openUrl(REPOSITORY)}>{t('about.repository')}</Button>
        <Button data-notices onclick={() => void showNotices()}>{t('about.notices')}</Button>
      </div>
    </div>
  {:else}
    <div class="notices">
      <div class="toolbar">
        <Button variant="plain" onclick={() => void showAbout()}>
          <ChevronLeft size={16} strokeWidth={1.5} />
          {t('about.back')}
        </Button>
        <label class="search">
          <Search size={16} strokeWidth={1.5} />
          <input
            bind:this={search}
            bind:value={query}
            type="search"
            placeholder={t('about.search')}
            aria-label={t('about.search')}
            spellcheck="false"
          />
        </label>
      </div>
      <div class="panes">
        <div class="list" bind:this={list}>
          {#if notices === null}
            <p class="status">{t('about.loading')}</p>
          {:else if notices === 'failed'}
            <p class="status">{t('about.loadFailed')}</p>
          {:else if ordered.length === 0}
            <p class="status">{t('about.noMatch', { query: query.trim() })}</p>
          {/if}
          <!-- Focus moves through the options; the list box is no tab stop itself. -->
          <div role="listbox" tabindex="-1" aria-label={t('about.components')} onkeydown={onListKeydown}>
            {#each groups as group (group.kind)}
              <div role="group" aria-labelledby="about-group-{group.kind}">
                <div class="group" id="about-group-{group.kind}">
                  {t('about.group', { kind: t(`about.kind.${group.kind}`), count: group.items.length })}
                </div>
                {#each group.items as component (component)}
                  {@const selected = component === shown}
                  <button
                    type="button"
                    class="option"
                    role="option"
                    aria-selected={selected}
                    tabindex={selected ? 0 : -1}
                    onclick={() => void choose(component)}
                  >
                    <span class="option-name">{component.name}</span>
                    <span class="option-detail">{component.version} · {component.license}</span>
                  </button>
                {/each}
              </div>
            {/each}
          </div>
        </div>
        <!-- A tab stop, so the keyboard can scroll a long license: WebKit does
             not make scrolling regions focusable on its own. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <section class="license" bind:this={text} tabindex="0" aria-labelledby="about-notice-title">
          {#if shown && notices && notices !== 'failed'}
            <h3 class="license-title" id="about-notice-title">{shown.name} {shown.version}</h3>
            <p class="license-expression">{shown.license}</p>
            {#each shown.texts as index (index)}
              <pre class="license-text">{notices.texts[index]}</pre>
            {/each}
          {/if}
        </section>
      </div>
    </div>
  {/if}
</Sheet>

<style>
  .about {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-5) var(--space-6) var(--space-6);
    text-align: center;
  }

  .icon {
    width: calc(96px * var(--ui-scale));
    height: calc(96px * var(--ui-scale));
  }

  p {
    margin: 0;
  }

  .name {
    margin-top: var(--space-2);
    color: var(--text);
    font: var(--text-title2);
  }

  .version,
  .legal,
  .note {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .legal {
    margin-top: var(--space-3);
    user-select: text;
  }

  .note {
    margin-top: var(--space-3);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }

  .notices {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-4) var(--space-3);
    border-bottom: 1px solid var(--border);
  }

  .search {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text-secondary);
  }

  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .search :global(svg) {
    flex-shrink: 0;
    width: var(--icon-size);
    height: var(--icon-size);
  }

  .search input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text);
    font: var(--text-body);
  }

  .search input::placeholder {
    color: var(--text-tertiary);
  }

  .panes {
    display: grid;
    flex: 1;
    /* Two thirds for the text, so most license lines (72 to 80 columns) fit unwrapped. */
    grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
    min-height: 0;
  }

  .list {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-2);
    border-right: 1px solid var(--border);
  }

  .status {
    padding: var(--space-4) var(--space-2);
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: center;
  }

  .group {
    padding: var(--space-3) var(--space-2) var(--space-1);
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .option {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .option:hover {
    background: var(--fill-hover);
  }

  .option[aria-selected='true'] {
    background: var(--fill-pressed);
  }

  /* Inside the scrolling list, so the ring is drawn within the row. */
  .option:focus-visible {
    outline-offset: -2px;
  }

  .option-name {
    max-width: 100%;
    overflow-wrap: anywhere;
    color: var(--text);
    font: var(--text-body);
  }

  .option-detail {
    max-width: 100%;
    overflow-wrap: anywhere;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .license {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-3) var(--space-4) var(--space-4);
    user-select: text;
  }

  .license:focus-visible {
    outline-offset: -2px;
  }

  .license-title {
    margin: 0;
    overflow-wrap: anywhere;
    color: var(--text);
    font: var(--text-headline);
  }

  .license-expression {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .license-text {
    margin: var(--space-3) 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--text);
    font: var(--text-footnote);
  }

  .license-text + .license-text {
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }
</style>
