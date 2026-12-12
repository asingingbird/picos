<script lang="ts">
  import { ArrowDown, ArrowUp, GripVertical, Plus, X } from '@lucide/svelte';
  import { open as openDialog, save } from '@tauri-apps/plugin-dialog';
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import {
    api,
    type FolderEntry,
    type PdfMargin,
    type PdfOptions,
    type PdfOrientation,
    type PdfPage,
    type PdfPageSize,
  } from '../../lib/ipc/api';
  import { displayUrl, thumbUrl } from '../../lib/ipc/protocol';
  import { defaultOpenDir, defaultSavePath, rememberOpenPath, rememberSavePath } from '../../lib/last-dirs';
  import { fileName } from '../edit/export';
  import { move } from '../stitch/stitch';
  import { drawPage, dropIndex, MARGINS, ORIENTATIONS, PAGE_SIZES, pageDimensions, pdfPathFor } from './pdf';

  interface Props {
    open: boolean;
    /** The open folder's images, which can go into the PDF. */
    entries: readonly FolderEntry[];
    /** The image showing when the sheet opened, which it starts with. */
    current: FolderEntry | null;
    onexported: (path: string) => void;
    onfailed: (error: unknown) => void;
  }

  let { open = $bindable(), entries, current, onexported, onfailed }: Props = $props();

  const uid = $props.id();
  // The sheet is made each time it opens, so it starts from the image showing then.
  let chosen = $state<string[]>(untrack(() => (current ? [current.path] : [])));
  /** The image whose page the preview shows. */
  let selected = $state<string | null>(null);
  let pageSize = $state<PdfPageSize>('a4');
  let orientation = $state<PdfOrientation>('auto');
  let margin = $state<PdfMargin>('small');
  /** Each chosen image's page, by path, from the last plan. */
  let pages = $state.raw<ReadonlyMap<string, PdfPage>>(new Map());
  let busy = $state(false);
  /** Thumbnails and names for images added from outside the open folder. */
  let external = $state<Record<string, { name: string; src: string }>>({});

  const byPath = $derived(new Map(entries.map((entry) => [entry.path, entry])));
  const options = $derived<PdfOptions>({ pageSize, orientation, margin });
  const shown = $derived(selected !== null && chosen.includes(selected) ? selected : (chosen[0] ?? null));
  const shownThumb = $derived(shown === null ? null : thumbFor(shown));
  const shownPage = $derived(shown === null ? undefined : pages.get(shown));

  function thumbFor(path: string): string | null {
    const ext = external[path];
    if (ext) return ext.src;
    const entry = byPath.get(path);
    return entry ? thumbUrl(entry.thumb) : null;
  }

  function nameFor(path: string): string {
    return byPath.get(path)?.name ?? external[path]?.name ?? fileName(path);
  }

  async function addImages(): Promise<void> {
    const extensions = await api.supportedExtensions();
    const picked = await openDialog({
      multiple: true,
      directory: false,
      defaultPath: defaultOpenDir(),
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    const list = Array.isArray(picked) ? picked : typeof picked === 'string' ? [picked] : [];
    if (list.length === 0) return;
    rememberOpenPath(list[0]!);
    const added = list.filter((p) => !chosen.includes(p));
    if (added.length === 0) return;
    chosen = [...chosen, ...added];
    for (const path of added) {
      if (byPath.has(path) || external[path]) continue;
      api
        .openImage(path)
        .then((opened) => {
          external = {
            ...external,
            [path]: { name: opened.name, src: displayUrl(opened.id, 480, 480) },
          };
        })
        .catch(() => {});
    }
  }

  // Each page from the files' sizes alone; a newer request makes an older answer moot.
  let asked = 0;
  $effect(() => {
    const request = ++asked;
    const paths = [...chosen];
    const wanted = $state.snapshot(options) as PdfOptions;
    if (paths.length === 0) {
      pages = new Map();
      return;
    }
    api.pdfPlan(paths, wanted).then(
      (planned) => {
        if (request === asked) pages = new Map(paths.map((path, index) => [path, planned[index]!]));
      },
      () => {
        if (request === asked) pages = new Map();
      },
    );
  });

  /** The box the page preview fits in. */
  const PREVIEW = { width: 200, height: 220 };
  const drawn = $derived(shownPage ? drawPage(shownPage, PREVIEW.width, PREVIEW.height) : null);
  const dimensions = $derived(shownPage ? pageDimensions(shownPage, pageSize) : null);

  const pageSizes = $derived(PAGE_SIZES.map((value) => ({ value, label: t(`pdf.size.${value}`) })));
  const orientations = $derived(ORIENTATIONS.map((value) => ({ value, label: t(`pdf.orientation.${value}`) })));
  const margins = $derived(MARGINS.map((value) => ({ value, label: t(`pdf.margin.${value}`) })));

  // Reordering by dragging a row's grip. The rows stay put while a line
  // shows where the dragged one will land.
  let list = $state<HTMLOListElement>();
  let drag = $state<{ from: number; to: number; pointer: number } | null>(null);

  function ongripdown(event: PointerEvent, index: number): void {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { from: index, to: index, pointer: event.pointerId };
  }

  function ongripmove(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointer || !list) return;
    const middles = [...list.children].map((row) => {
      const box = row.getBoundingClientRect();
      return box.top + box.height / 2;
    });
    drag.to = dropIndex(middles, drag.from, event.clientY);
  }

  function ongripup(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointer) return;
    chosen = move(chosen, drag.from, drag.to - drag.from);
    drag = null;
  }

  async function choosePath(): Promise<void> {
    const first = chosen[0];
    if (!first || busy) return;
    const path = await save({
      defaultPath: defaultSavePath(pdfPathFor(first)),
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!path) return;
    rememberSavePath(path);
    busy = true;
    try {
      await api.pdfExport([...chosen], $state.snapshot(options) as PdfOptions, path);
      open = false;
      onexported(path);
    } catch (error) {
      onfailed(error);
    } finally {
      busy = false;
    }
  }
</script>

<!-- Make PDF (DESIGN.md §6.10): images of the open folder, one per page. -->
<Sheet
  bind:open
  title={t('pdf.title')}
  subtitle={t('pdf.subtitle')}
  closeLabel={t('pdf.cancel')}
  width="calc(740px * var(--ui-scale))"
>
  <div class="body">
    <div class="controls-pane">
      <section class="picos-card" aria-labelledby="{uid}-chosen">
        <div class="sec-hd">
          <div class="sec-title">
            <h3 id="{uid}-chosen" class="picos-section-title">{t('pdf.images')}</h3>
            <span class="picos-pill-badge tabular">{chosen.length}</span>
          </div>
          <Button size="sm" onclick={() => void addImages()}>
            <Plus size={14} strokeWidth={1.75} />
            {t('pdf.add')}
          </Button>
        </div>
        <ol class="chosen" bind:this={list}>
          {#each chosen as path, index (path)}
            {@const thumb = thumbFor(path)}
            <li
              class:dragging={drag?.from === index}
              class:drop-before={drag !== null && drag.to < drag.from && drag.to === index}
              class:drop-after={drag !== null && drag.to > drag.from && drag.to === index}
            >
              <span
                class="grip"
                aria-hidden="true"
                onpointerdown={(event) => ongripdown(event, index)}
                onpointermove={ongripmove}
                onpointerup={ongripup}
                onpointercancel={() => (drag = null)}
              >
                <GripVertical size={14} />
              </span>
              <span class="order tabular">{index + 1}</span>
              <button type="button" class="pick" aria-pressed={path === shown} onclick={() => (selected = path)}>
                {#if thumb}<img src={thumb} alt="" draggable="false" />{/if}
                <span class="name" title={path}>{nameFor(path)}</span>
              </button>
              <IconButton label={t('pdf.earlier')} disabled={index === 0} onclick={() => (chosen = move(chosen, index, -1))}>
                <ArrowUp size={14} />
              </IconButton>
              <IconButton
                label={t('pdf.later')}
                disabled={index === chosen.length - 1}
                onclick={() => (chosen = move(chosen, index, 1))}
              >
                <ArrowDown size={14} />
              </IconButton>
              <IconButton label={t('pdf.remove')} onclick={() => (chosen = chosen.filter((other) => other !== path))}>
                <X size={14} />
              </IconButton>
            </li>
          {/each}
        </ol>
      </section>

      <section class="picos-card" aria-labelledby="{uid}-page">
        <h3 id="{uid}-page" class="picos-section-title">{t('pdf.page')}</h3>
        <div class="row">
          <span id="{uid}-size">{t('pdf.pageSize')}</span>
          <div class="select-wrap">
            <Select
              value={pageSize}
              options={pageSizes}
              onValueChange={(value) => (pageSize = value as PdfPageSize)}
              labelledby="{uid}-size"
            />
          </div>
        </div>
        <div class="row">
          <span id="{uid}-orientation">{t('pdf.orientation')}</span>
          {#if pageSize === 'image'}
            <span class="note">{t('pdf.orientation.followsImage')}</span>
          {:else}
            <SegmentedControl
              value={orientation}
              options={orientations}
              onValueChange={(value) => (orientation = value as PdfOrientation)}
              labelledby="{uid}-orientation"
            />
          {/if}
        </div>
        <div class="row">
          <span id="{uid}-margin">{t('pdf.margin')}</span>
          <SegmentedControl
            value={margin}
            options={margins}
            onValueChange={(value) => (margin = value as PdfMargin)}
            labelledby="{uid}-margin"
          />
        </div>
      </section>
    </div>

    <figure class="preview picos-card" aria-label={t('pdf.preview')}>
      <div class="sec-hd">
        <span class="picos-section-title">{t('pdf.preview')}</span>
        {#if dimensions && shown !== null}
          <span class="picos-pill-badge accent tabular">
            {t('pdf.pageOf', { index: chosen.indexOf(shown) + 1, total: chosen.length })}
          </span>
        {/if}
      </div>
      <div class="stage" style:min-height="{PREVIEW.height}px">
        {#if drawn && shownThumb}
          <div class="paper" style:width="{drawn.width}px" style:height="{drawn.height}px">
            {#if drawn.room.x > 0}
              <div
                class="room"
                style:left="{drawn.room.x}px"
                style:top="{drawn.room.y}px"
                style:width="{drawn.room.width}px"
                style:height="{drawn.room.height}px"
              ></div>
            {/if}
            <img
              src={shownThumb}
              alt=""
              draggable="false"
              style:left="{drawn.image.x}px"
              style:top="{drawn.image.y}px"
              style:width="{drawn.image.width}px"
              style:height="{drawn.image.height}px"
            />
          </div>
        {:else if chosen.length === 0}
          <p class="note">{t('pdf.choose')}</p>
        {/if}
      </div>
      {#if dimensions && shown !== null}
        <figcaption class="note tabular">
          {t(dimensions.unit === 'in' ? 'pdf.sizeIn' : 'pdf.sizeMm', {
            width: dimensions.width,
            height: dimensions.height,
          })}
        </figcaption>
      {/if}
    </figure>
  </div>

  <footer>
    <span class="count tabular">
      {t(chosen.length === 1 ? 'pdf.onePage' : 'pdf.pages', { count: chosen.length })}
    </span>
    <span class="spacer"></span>
    <Button onclick={() => (open = false)}>{t('pdf.cancel')}</Button>
    <Button variant="primary" disabled={chosen.length === 0 || busy} onclick={() => void choosePath()}>
      {t(busy ? 'pdf.making' : 'pdf.export')}
    </Button>
  </footer>
</Sheet>

<style>
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1.1fr) minmax(0, 0.9fr);
    align-items: stretch;
    gap: var(--space-4);
    min-height: 0;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  @container picos-sheet (max-width: 620px) {
    .body {
      grid-template-columns: 1fr;
    }
  }

  .controls-pane {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
  }

  .sec-hd {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .sec-title {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .select-wrap {
    min-width: calc(140px * var(--ui-scale));
  }

  .chosen {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    max-height: calc(200px * var(--ui-scale));
    margin: 0;
    padding: 0;
    overflow-y: auto;
    scrollbar-gutter: stable;
    list-style: none;
  }

  .chosen li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text);
    font: var(--text-footnote);
  }

  .chosen li {
    /* Room for the line that shows where a dragged row lands. */
    border-block: 2px solid transparent;
  }

  .chosen li.dragging {
    opacity: 0.5;
  }

  .chosen li.drop-before {
    border-top-color: var(--accent);
  }

  .chosen li.drop-after {
    border-bottom-color: var(--accent);
  }

  .grip {
    display: flex;
    color: var(--text-tertiary);
    cursor: grab;
    touch-action: none;
  }

  .pick {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    padding: 2px var(--space-1);
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }

  .pick:hover {
    background: var(--fill-hover);
  }

  .pick[aria-pressed='true'] {
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }

  .chosen img {
    width: 32px;
    height: 24px;
    object-fit: cover;
    border-radius: 3px;
  }

  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .order {
    width: 1.5em;
    color: var(--text-secondary);
    text-align: right;
  }


  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: var(--control-height);
    color: var(--text);
    font: var(--text-footnote);
  }

  .row > span:first-child {
    white-space: nowrap;
  }

  .preview {
    position: sticky;
    top: 0;
    margin: 0;
  }

  .stage {
    display: grid;
    flex: 1;
    place-items: center;
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--canvas);
  }

  .paper {
    position: relative;
    background: var(--surface-raised);
    box-shadow:
      0 0 0 1px var(--border),
      var(--shadow-floating);
  }

  .room {
    position: absolute;
    border: 1px dashed var(--text-tertiary);
  }

  .paper img {
    position: absolute;
    object-fit: fill;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  figcaption {
    margin-top: var(--space-2);
    text-align: center;
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .count {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .spacer {
    flex: 1;
  }
</style>
