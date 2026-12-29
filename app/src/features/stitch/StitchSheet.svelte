<script lang="ts">
  import { ArrowLeft, ArrowRight, Maximize2, Plus, X } from '@lucide/svelte';
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import ColorChoice from '../../lib/design/ColorChoice.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import NumberField from '../../lib/design/NumberField.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import {
    api,
    type FolderEntry,
    type StitchAlign,
    type StitchOptions,
    type StitchPlan,
  } from '../../lib/ipc/api';
  import { displayUrl, thumbUrl } from '../../lib/ipc/protocol';
  import { defaultOpenDir, defaultSavePath, rememberOpenPath, rememberSavePath } from '../../lib/last-dirs';
  import { DEFAULT_QUALITY, EXTENSIONS, FORMAT_NAMES, fileName } from '../edit/export';
  import { BACKGROUNDS, folderOf, LARGE_OUTPUT, layoutOf, move, type LayoutKind } from './stitch';

  interface Props {
    open: boolean;
    /** The open folder's images, which can be stitched. */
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
  let layout = $state<LayoutKind>('horizontal');
  let columns = $state(2);
  let spacing = $state(0);
  let padding = $state(0);
  let background = $state<string>(BACKGROUNDS[0]);
  let align = $state<StitchAlign>('center');
  let match = $state(false);
  let format = $state<'png' | 'jpeg'>('png');
  let plan = $state<StitchPlan | null>(null);
  let busy = $state(false);
  let enlarged = $state(false);
  /** Thumbnails and display names for images added from outside the open folder. */
  let external = $state<Record<string, { name: string; src: string; largeSrc: string }>>({});
  let previewEl = $state<HTMLElement>();
  let previewSize = $state({ width: 280, height: 220 });
  let modalPreviewEl = $state<HTMLElement>();
  let modalPreviewSize = $state({ width: 840, height: 560 });

  const byPath = $derived(new Map(entries.map((entry) => [entry.path, entry])));

  function thumbFor(path: string, large = false): string | null {
    const ext = external[path];
    if (ext) return large ? ext.largeSrc : ext.src;
    const entry = byPath.get(path);
    return entry ? thumbUrl(entry.thumb) : null;
  }

  function nameFor(path: string): string {
    return byPath.get(path)?.name ?? external[path]?.name ?? fileName(path);
  }

  async function addImages(): Promise<void> {
    const VIDEO_EXTS = new Set(['mp4', 'm4v', 'mov', 'webm']);
    const extensions = (await api.supportedExtensions()).filter((ext) => !VIDEO_EXTS.has(ext));
    const list = await api.dialogOpenFiles({
      multiple: true,
      defaultPath: defaultOpenDir(),
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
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
            [path]: {
              name: opened.name,
              src: displayUrl(opened.id, 480, 480),
              largeSrc: displayUrl(opened.id, 1400, 1400),
            },
          };
        })
        .catch(() => {});
    }
  }

  $effect(() => {
    const el = previewEl;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) previewSize = { width, height };
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    const el = modalPreviewEl;
    if (!el || !enlarged) return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) modalPreviewSize = { width, height };
    });
    observer.observe(el);
    return () => observer.disconnect();
  });
  const backgrounds = $derived(
    BACKGROUNDS.map((color) => ({
      value: color,
      label: color === 'transparent' ? t('stitch.transparent') : t('colorPicker.color', { hex: color.toUpperCase() }),
    })),
  );
  const options = $derived<StitchOptions>({
    layout: layoutOf(layout, Math.max(1, Math.round(Number.isFinite(columns) ? columns : 2))),
    spacing: Math.max(0, Math.round(Number.isFinite(spacing) ? spacing : 0)),
    padding: Math.max(0, Math.round(Number.isFinite(padding) ? padding : 0)),
    background,
    align,
    match,
    filter: 'lanczos3',
  });

  // The plan from the sizes alone, for the preview; a newer request makes an older answer moot.
  let asked = 0;
  $effect(() => {
    const request = ++asked;
    const paths = [...chosen];
    const wanted = $state.snapshot(options) as StitchOptions;
    if (paths.length < 2) {
      plan = null;
      return;
    }
    api.stitchPlan(paths, wanted).then(
      (next) => {
        if (request === asked) plan = next;
      },
      () => {
        if (request === asked) plan = null;
      },
    );
  });

  /** The preview's scale: strictly fitted inside the live measured preview box. */
  const fit = $derived(
    plan
      ? Math.min(
          Math.max(40, previewSize.width - 24) / plan.width,
          Math.max(40, previewSize.height - 24) / plan.height,
          1,
        )
      : 0,
  );
  const modalFit = $derived(
    plan
      ? Math.min(
          Math.max(80, modalPreviewSize.width - 32) / plan.width,
          Math.max(80, modalPreviewSize.height - 32) / plan.height,
          1,
        )
      : 0,
  );

  const layouts = $derived(
    (['horizontal', 'vertical', 'grid'] as const).map((value) => ({ value, label: t(`stitch.layout.${value}`) })),
  );
  const aligns = $derived(
    (['start', 'center', 'end'] as const).map((value) => ({ value, label: t(`stitch.align.${value}`) })),
  );
  const formats = (['png', 'jpeg'] as const).map((value) => ({ value, label: FORMAT_NAMES[value] }));

  async function choosePath(): Promise<void> {
    const first = chosen[0];
    if (!plan || !first) return;
    const path = await api.dialogSaveFile({
      defaultPath: defaultSavePath(`${folderOf(first)}${t('stitch.fileName')}.${EXTENSIONS[format][0]}`),
      filters: [{ name: FORMAT_NAMES[format], extensions: [...EXTENSIONS[format]] }],
    });
    if (!path) return;
    rememberSavePath(path);
    busy = true;
    try {
      await api.stitchExport([...chosen], $state.snapshot(options) as StitchOptions, path, {
        format,
        quality: DEFAULT_QUALITY,
        keepMetadata: false,
      });
      open = false;
      onexported(path);
    } catch (error) {
      onfailed(error);
    } finally {
      busy = false;
    }
  }
</script>

<!-- Stitch (DESIGN.md §6.7): images of the open folder joined into one new file. -->
<Sheet bind:open title={t('stitch.title')} closeLabel={t('stitch.cancel')} width="calc(760px * var(--ui-scale))">
  <div class="body">
    <div class="controls-pane">
      <section class="picos-card" aria-labelledby="{uid}-chosen">
        <div class="sec-hd">
          <div class="sec-title">
            <h3 id="{uid}-chosen" class="picos-section-title">{t('stitch.images')}</h3>
            <span class="picos-pill-badge tabular">{chosen.length}</span>
          </div>
          <Button size="sm" onclick={() => void addImages()}>
            <Plus size={14} strokeWidth={1.75} />
            {t('stitch.add')}
          </Button>
        </div>
        <ol class="chosen">
          {#each chosen as path, index (path)}
            {@const thumb = thumbFor(path)}
            <li>
              <span class="order tabular">{index + 1}</span>
              {#if thumb}<img src={thumb} alt="" />{/if}
              <span class="name" title={path}>{nameFor(path)}</span>
              <IconButton label={t('stitch.earlier')} disabled={index === 0} onclick={() => (chosen = move(chosen, index, -1))}>
                <ArrowLeft size={14} />
              </IconButton>
              <IconButton
                label={t('stitch.later')}
                disabled={index === chosen.length - 1}
                onclick={() => (chosen = move(chosen, index, 1))}
              >
                <ArrowRight size={14} />
              </IconButton>
              <IconButton label={t('stitch.remove')} onclick={() => (chosen = chosen.filter((other) => other !== path))}>
                <X size={14} />
              </IconButton>
            </li>
          {/each}
        </ol>
      </section>

      <section class="picos-card" aria-labelledby="{uid}-layout">
        <h3 id="{uid}-layout" class="picos-section-title">{t('stitch.layout')}</h3>
        <SegmentedControl
          value={layout}
          options={layouts}
          onValueChange={(value) => (layout = value as LayoutKind)}
          labelledby="{uid}-layout"
          fullWidth
        />
        {#if layout === 'grid'}
          <label class="field-row">
            <span>{t('stitch.columns')}</span>
            <NumberField value={columns} min={1} max={64} label={t('stitch.columns')} onValueChange={(value) => (columns = value)} />
          </label>
        {/if}
        <div class="pair-grid">
          <label class="field">
            <span>{t('stitch.spacing')}</span>
            <NumberField value={spacing} min={0} max={4096} unit="px" label={t('stitch.spacing')} onValueChange={(value) => (spacing = value)} />
          </label>
          <label class="field">
            <span>{t('stitch.padding')}</span>
            <NumberField value={padding} min={0} max={4096} unit="px" label={t('stitch.padding')} onValueChange={(value) => (padding = value)} />
          </label>
        </div>
        <div class="row">
          <span id="{uid}-align">{t('stitch.align')}</span>
          <SegmentedControl value={align} options={aligns} onValueChange={(value) => (align = value as StitchAlign)} labelledby="{uid}-align" />
        </div>
        <div class="row">
          <span id="{uid}-match">{t(layout === 'horizontal' ? 'stitch.matchHeights' : 'stitch.matchWidths')}</span>
          <Switch checked={match} onCheckedChange={(value) => (match = value)} labelledby="{uid}-match" />
        </div>
        <div class="row colors">
          <span id="{uid}-background">{t('stitch.background')}</span>
          <ColorChoice value={background} presets={backgrounds} labelledby="{uid}-background" onchange={(color) => (background = color)} />
        </div>
      </section>
    </div>

    <section class="preview-pane picos-card" aria-labelledby="{uid}-preview">
      <div class="sec-hd">
        <h3 id="{uid}-preview" class="picos-section-title">{t('stitch.preview')}</h3>
        {#if plan}
          <span class="picos-pill-badge tabular">{plan.width} × {plan.height}</span>
        {/if}
      </div>
      <div class="preview" bind:this={previewEl}>
        {#if plan}
          <button
            type="button"
            class="preview-trigger"
            title={t('stitch.enlargeHint')}
            aria-label={t('stitch.enlargeHint')}
            onclick={() => (enlarged = true)}
          >
            <div
              class="canvas"
              class:transparent={background === 'transparent'}
              style:width="{plan.width * fit}px"
              style:height="{plan.height * fit}px"
              style:--background={background}
            >
              {#each plan.placements as place, index (index)}
                {@const thumb = thumbFor(chosen[index] ?? '')}
                {#if thumb}
                  <img
                    src={thumb}
                    alt=""
                    style:left="{place.x * fit}px"
                    style:top="{place.y * fit}px"
                    style:width="{place.width * fit}px"
                    style:height="{place.height * fit}px"
                  />
                {/if}
              {/each}
            </div>
            <span class="zoom-badge" aria-hidden="true">
              <Maximize2 size={13} strokeWidth={1.6} />
              {t('stitch.enlarge')}
            </span>
          </button>
        {:else}
          <p class="note">{t('stitch.chooseTwo')}</p>
        {/if}
      </div>
      {#if plan}
        <p class="note tabular">
          {t('stitch.size', { width: plan.width, height: plan.height })}
          {#if plan.width * plan.height > LARGE_OUTPUT}<span class="warning">{t('stitch.large')}</span>{/if}
        </p>
      {/if}
    </section>
  </div>

  <footer>
    <span class="format" id="{uid}-format">{t('export.format')}</span>
    <SegmentedControl value={format} options={formats} onValueChange={(value) => (format = value as 'png' | 'jpeg')} labelledby="{uid}-format" />
    <span class="spacer"></span>
    <Button onclick={() => (open = false)}>{t('stitch.cancel')}</Button>
    <Button variant="primary" disabled={!plan || busy} onclick={() => void choosePath()}>{t('stitch.export')}</Button>
  </footer>
</Sheet>

{#if enlarged && plan}
  <Sheet
    bind:open={enlarged}
    title={t('stitch.previewTitle')}
    subtitle={t('stitch.size', { width: plan.width, height: plan.height })}
    closeLabel={t('qr.close')}
    width="min(92vw, 1020px)"
    height="min(86vh, 740px)"
  >
    <div class="modal-preview" bind:this={modalPreviewEl}>
      <div
        class="canvas"
        class:transparent={background === 'transparent'}
        style:width="{plan.width * modalFit}px"
        style:height="{plan.height * modalFit}px"
        style:--background={background}
      >
        {#each plan.placements as place, index (index)}
          {@const thumb = thumbFor(chosen[index] ?? '', true)}
          {#if thumb}
            <img
              src={thumb}
              alt=""
              style:left="{place.x * modalFit}px"
              style:top="{place.y * modalFit}px"
              style:width="{place.width * modalFit}px"
              style:height="{place.height * modalFit}px"
            />
          {/if}
        {/each}
      </div>
    </div>
    <footer>
      <span class="spacer"></span>
      <Button variant="primary" onclick={() => (enlarged = false)}>{t('qr.close')}</Button>
    </footer>
  </Sheet>
{/if}

<style>
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 0.95fr);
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

  .preview-pane {
    position: sticky;
    top: 0;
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

  .pair-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .field-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    color: var(--text);
    font: var(--text-footnote);
  }

  .chosen {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    max-height: calc(180px * var(--ui-scale));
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
    color: var(--text);
    font: var(--text-footnote);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .colors {
    --swatch-gap: var(--surface-card);
  }

  /* Dark-mode-safe transparency checkerboard. */
  .transparent {
    background: repeating-conic-gradient(var(--checker-a) 0% 25%, var(--checker-b) 0% 50%) 50% / 10px 10px;
  }

  .preview {
    position: relative;
    display: grid;
    flex: 1;
    place-items: center;
    min-height: calc(220px * var(--ui-scale));
    overflow: hidden;
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--canvas);
  }

  .preview-trigger {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: zoom-in;
  }

  .zoom-badge {
    position: absolute;
    right: 0;
    bottom: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-pill);
    color: var(--text);
    font: var(--text-caption);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .preview-trigger:hover .zoom-badge,
  .preview-trigger:focus-visible .zoom-badge {
    opacity: 1;
  }

  .modal-preview {
    display: grid;
    flex: 1;
    place-items: center;
    min-height: 0;
    overflow: hidden;
    padding: var(--space-4);
    background: var(--canvas);
  }

  .canvas {
    position: relative;
    background: var(--background);
    box-shadow: 0 0 0 1px var(--border);
  }

  .canvas img {
    position: absolute;
    object-fit: fill;
  }

  .note {
    margin: var(--space-2) 0 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .warning {
    margin-left: var(--space-2);
    color: var(--warning-text);
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .format {
    color: var(--text);
    font: var(--text-footnote);
  }

  .spacer {
    flex: 1;
  }
</style>
