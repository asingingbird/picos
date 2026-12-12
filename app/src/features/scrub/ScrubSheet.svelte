<script lang="ts">
  import { MapPin } from '@lucide/svelte';
  import { save } from '@tauri-apps/plugin-dialog';

  import Button from '../../lib/design/Button.svelte';
  import ConfirmDialog from '../../lib/design/ConfirmDialog.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import { api, type OpenedImage, type ScrubOptions, type ScrubReport } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import { EXTENSIONS, FORMAT_NAMES, savingFormat } from '../edit/export';
  import { cleanPath, removesAnything, scrubRows } from './scrub';

  interface Props {
    open: boolean;
    /** The file shown, out of edit mode. */
    image: OpenedImage;
    /** A copy without the metadata was written to `path`. */
    oncopied: (path: string) => void;
    /** The metadata was removed from the file itself. */
    onremoved: () => void;
    /** The command's error, for the message to show; `original` when it was the file itself. */
    onfailed: (error: unknown, original: boolean) => void;
  }

  let { open = $bindable(), image, oncopied, onremoved, onfailed }: Props = $props();

  const uid = $props.id();
  let report = $state<ScrubReport | null>(null);
  let unreadable = $state(false);
  let keepColorProfile = $state(true);
  let keepOrientation = $state(true);
  let busy = $state(false);
  let confirming = $state(false);
  let body = $state<HTMLElement | null>(null);

  /**
   * Focus starts on the list, not the close button: the buttons change once the file is read,
   * and the close button's tooltip would cover the sheet.
   */
  function focusList(event: Event): void {
    event.preventDefault();
    body?.focus();
  }

  // What the file holds, read again if another file opens behind the sheet.
  $effect(() => {
    const id = image.id;
    let current = true;
    report = null;
    unreadable = false;
    api.scrubReport(id).then(
      (next) => {
        if (current) report = next;
      },
      () => {
        if (current) unreadable = true;
      },
    );
    return () => {
      current = false;
    };
  });

  const options = $derived<ScrubOptions>({ keepColorProfile, keepOrientation });
  const rows = $derived(report ? scrubRows(report, options, i18n.locale, t) : []);
  const removable = $derived(report !== null && report.supported && removesAnything(report, options));

  async function saveCopy(): Promise<void> {
    const format = savingFormat(image.info.format);
    if (!format) return;
    const path = await save({
      defaultPath: defaultSavePath(cleanPath(image.path, (stem) => t('scrub.cleanName', { stem }))),
      filters: [{ name: FORMAT_NAMES[format], extensions: [...EXTENSIONS[format]] }],
    });
    if (!path) return;
    rememberSavePath(path);
    busy = true;
    try {
      await api.scrubCopy(image.id, path, options);
      open = false;
      oncopied(path);
    } catch (error) {
      onfailed(error, false);
    } finally {
      busy = false;
    }
  }

  async function removeFromOriginal(): Promise<void> {
    busy = true;
    try {
      await api.scrubOriginal(image.id, options);
      open = false;
      onremoved();
    } catch (error) {
      onfailed(error, true);
    } finally {
      busy = false;
    }
  }
</script>

<!-- Remove Metadata (DESIGN.md §6.10): what the file holds, and a copy or the file itself without it. -->
<Sheet
  bind:open
  title={t('scrub.title')}
  closeLabel={t('scrub.cancel')}
  width="calc(480px * var(--ui-scale))"
  onOpenAutoFocus={focusList}
>
  <div class="body" tabindex="-1" bind:this={body}>
    {#if unreadable}
      <p class="note">{t('scrub.readFailed')}</p>
    {:else if !report}
      <p class="note">{t('scrub.reading')}</p>
    {:else if !report.supported}
      <p class="note">{t('scrub.unsupported', { format: image.info.format.toUpperCase() })}</p>
    {:else}
      {#if rows.length > 0}
        <section class="picos-card" aria-labelledby="{uid}-holds">
          <h3 id="{uid}-holds" class="picos-section-title">{t('scrub.holds')}</h3>
          <dl class="rows">
            {#each rows as row (row.id)}
              <div class="row" class:location={row.location}>
                <dt>
                  {#if row.location}<MapPin size={13} strokeWidth={2} aria-hidden="true" />{/if}
                  {row.label}
                </dt>
                <dd class="value" title={row.value ?? undefined}>{row.value ?? ''}</dd>
                <dd class="status">
                  <span class="picos-pill-badge" class:warning={row.removed} class:success={!row.removed}>
                    {row.removed ? t('scrub.removed') : t('scrub.kept')}
                  </span>
                </dd>
              </div>
            {/each}
          </dl>
        </section>
      {/if}
      {#if !removable}
        <p class="note">{t('scrub.nothing')}</p>
      {/if}
      {#if report.colorProfile || report.orientation !== null}
        <section class="keep picos-card">
          <div class="field">
            <div class="text">
              <span class="label" id="{uid}-profile">{t('scrub.keepProfile')}</span>
              <p class="detail" id="{uid}-profile-detail">{t('scrub.keepProfileDetail')}</p>
            </div>
            <Switch
              checked={keepColorProfile}
              disabled={!report.colorProfile}
              onCheckedChange={(checked) => (keepColorProfile = checked)}
              labelledby="{uid}-profile"
              describedby="{uid}-profile-detail"
            />
          </div>
          <div class="divider"></div>
          <div class="field">
            <div class="text">
              <span class="label" id="{uid}-orientation">{t('scrub.keepOrientation')}</span>
              <p class="detail" id="{uid}-orientation-detail">{t('scrub.keepOrientationDetail')}</p>
            </div>
            <Switch
              checked={keepOrientation}
              disabled={report.orientation === null}
              onCheckedChange={(checked) => (keepOrientation = checked)}
              labelledby="{uid}-orientation"
              describedby="{uid}-orientation-detail"
            />
          </div>
        </section>
      {/if}
    {/if}
  </div>

  <footer>
    {#if removable}
      <Button variant="destructive" disabled={busy} onclick={() => (confirming = true)}>{t('scrub.removeOriginal')}</Button>
      <span class="spacer"></span>
      <Button onclick={() => (open = false)}>{t('scrub.cancel')}</Button>
      <Button variant="primary" disabled={busy} onclick={() => void saveCopy()}>{t('scrub.saveCopy')}</Button>
    {:else}
      <span class="spacer"></span>
      <Button variant="primary" onclick={() => (open = false)}>{t('scrub.done')}</Button>
    {/if}
  </footer>
</Sheet>

<ConfirmDialog
  bind:open={confirming}
  title={t('scrub.confirmTitle', { name: image.name })}
  description={t('scrub.confirmBody')}
  confirmLabel={t('scrub.confirm')}
  cancelLabel={t('scrub.cancel')}
  destructive
  onconfirm={() => void removeFromOriginal()}
/>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .divider {
    height: 1px;
    background: var(--border-subtle);
  }

  /* Focused only so the sheet starts with nothing selected. */
  .body:focus {
    outline: none;
  }

  h3 {
    margin: 0 0 var(--space-2);
    color: var(--text);
    font: var(--text-headline);
  }

  .rows {
    display: flex;
    flex-direction: column;
    margin: 0;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 9em) minmax(0, 1fr) auto;
    align-items: baseline;
    gap: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-control);
    font: var(--text-footnote);
  }

  .row + .row {
    border-top: 1px solid var(--border);
  }

  /* Where the image was taken is what most people want gone: shown first, marked. */
  .row.location {
    background: color-mix(in srgb, var(--warning) 14%, transparent);
  }

  .row.location + .row {
    border-top-color: transparent;
  }

  dt {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--text-secondary);
  }

  .location dt {
    color: var(--text);
  }

  dd {
    margin: 0;
  }

  .value {
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status {
    display: flex;
    justify-content: flex-end;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .keep {
    gap: var(--space-2);
  }

  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .label {
    color: var(--text);
    font: var(--text-body);
  }

  .detail {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .spacer {
    flex: 1;
  }
</style>
