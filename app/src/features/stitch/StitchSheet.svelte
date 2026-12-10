<script lang="ts">
  import { ArrowLeft, ArrowRight, Plus, X } from '@lucide/svelte';
  import { save } from '@tauri-apps/plugin-dialog';
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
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
  import { thumbUrl } from '../../lib/ipc/protocol';
  import { DEFAULT_QUALITY, EXTENSIONS, FORMAT_NAMES } from '../edit/export';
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

  const byPath = $derived(new Map(entries.map((entry) => [entry.path, entry])));
  const others = $derived(entries.filter((entry) => !chosen.includes(entry.path)));
  const options = $derived<StitchOptions>({
    layout: layoutOf(layout, columns),
    spacing: Number.isFinite(spacing) ? spacing : 0,
    padding: Number.isFinite(padding) ? padding : 0,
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

  /** The preview's scale: the plan fitted in its box. */
  const PREVIEW = { width: 560, height: 220 };
  const fit = $derived(plan ? Math.min(PREVIEW.width / plan.width, PREVIEW.height / plan.height, 1) : 0);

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
    const path = await save({
      defaultPath: `${folderOf(first)}${t('stitch.fileName')}.${EXTENSIONS[format][0]}`,
      filters: [{ name: FORMAT_NAMES[format], extensions: [...EXTENSIONS[format]] }],
    });
    if (!path) return;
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
<Sheet bind:open title={t('stitch.title')} closeLabel={t('stitch.cancel')} width="calc(640px * var(--ui-scale))">
  <div class="body">
    <section aria-labelledby="{uid}-chosen">
      <h3 id="{uid}-chosen">{t('stitch.images')}</h3>
      <ol class="chosen">
        {#each chosen as path, index (path)}
          {@const entry = byPath.get(path)}
          <li>
            <span class="order tabular">{index + 1}</span>
            {#if entry}<img src={thumbUrl(entry.thumb)} alt="" />{/if}
            <span class="name">{entry?.name ?? path}</span>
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
      {#if others.length > 0}
        <details class="add">
          <summary>{t('stitch.add')}</summary>
          <ul>
            {#each others as entry (entry.path)}
              <li>
                <button type="button" onclick={() => (chosen = [...chosen, entry.path])}>
                  <Plus size={14} />
                  <img src={thumbUrl(entry.thumb)} alt="" />
                  <span class="name">{entry.name}</span>
                </button>
              </li>
            {/each}
          </ul>
        </details>
      {/if}
    </section>

    <section aria-labelledby="{uid}-layout">
      <h3 id="{uid}-layout">{t('stitch.layout')}</h3>
      <div class="row">
        <SegmentedControl value={layout} options={layouts} onValueChange={(value) => (layout = value as LayoutKind)} labelledby="{uid}-layout" />
        {#if layout === 'grid'}
          <label class="field">
            {t('stitch.columns')}
            <NumberField value={columns} min={1} max={64} label={t('stitch.columns')} onValueChange={(value) => (columns = value)} />
          </label>
        {/if}
      </div>
      <div class="row">
        <label class="field">
          {t('stitch.spacing')}
          <NumberField value={spacing} min={0} max={4096} unit="px" label={t('stitch.spacing')} onValueChange={(value) => (spacing = value)} />
        </label>
        <label class="field">
          {t('stitch.padding')}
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
      <div class="row">
        <span id="{uid}-background">{t('stitch.background')}</span>
        <div class="swatches" role="radiogroup" aria-labelledby="{uid}-background">
          {#each BACKGROUNDS as color (color)}
            <button
              type="button"
              role="radio"
              aria-checked={background === color}
              aria-label={t(color === 'transparent' ? 'stitch.transparent' : 'stitch.color', { color })}
              class="swatch"
              class:transparent={color === 'transparent'}
              style:--swatch={color}
              onclick={() => (background = color)}
            ></button>
          {/each}
        </div>
      </div>
    </section>

    <section aria-labelledby="{uid}-preview">
      <h3 id="{uid}-preview">{t('stitch.preview')}</h3>
      <div class="preview" style:height="{PREVIEW.height}px">
        {#if plan}
          <div
            class="canvas"
            class:transparent={background === 'transparent'}
            style:width="{plan.width * fit}px"
            style:height="{plan.height * fit}px"
            style:--background={background}
          >
            {#each plan.placements as place, index (index)}
              {@const entry = byPath.get(chosen[index] ?? '')}
              {#if entry}
                <img
                  src={thumbUrl(entry.thumb)}
                  alt=""
                  style:left="{place.x * fit}px"
                  style:top="{place.y * fit}px"
                  style:width="{place.width * fit}px"
                  style:height="{place.height * fit}px"
                />
              {/if}
            {/each}
          </div>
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

<style>
  .body {
    min-height: 0;
    padding: 0 var(--space-5) var(--space-4);
    overflow-y: auto;
  }

  section + section {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }

  h3 {
    margin: 0 0 var(--space-2);
    color: var(--text);
    font: var(--text-headline);
  }

  .chosen,
  .add ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .chosen li,
  .add button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text);
    font: var(--text-footnote);
  }

  .chosen img,
  .add img {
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

  .add {
    margin-top: var(--space-2);
  }

  .add summary {
    color: var(--accent-text);
    font: var(--text-footnote);
    cursor: default;
  }

  .add ul {
    max-height: 160px;
    margin-top: var(--space-2);
    overflow-y: auto;
  }

  .add button {
    width: 100%;
    padding: 2px var(--space-1);
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    text-align: left;
  }

  .add button:hover {
    background: var(--fill-hover);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-top: var(--space-2);
    color: var(--text);
    font: var(--text-footnote);
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .swatches {
    display: flex;
    gap: var(--space-2);
  }

  .swatch {
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.15);
    border-radius: 50%;
    background: var(--swatch);
  }

  .swatch[aria-checked='true'] {
    box-shadow:
      0 0 0 2px var(--surface-raised),
      0 0 0 4px var(--accent);
  }

  /* Transparency as a checkerboard. */
  .transparent {
    background: repeating-conic-gradient(#d1d1d6 0% 25%, #ffffff 0% 50%) 50% / 10px 10px;
  }

  .preview {
    display: grid;
    place-items: center;
    border-radius: var(--radius-control);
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
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--border);
  }

  .format {
    color: var(--text);
    font: var(--text-footnote);
  }

  .spacer {
    flex: 1;
  }
</style>
