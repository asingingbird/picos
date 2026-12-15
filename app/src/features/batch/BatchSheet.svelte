<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { Channel } from '@tauri-apps/api/core';
  import { onDestroy, tick, untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import Checkbox from '../../lib/design/Checkbox.svelte';
  import NumberField from '../../lib/design/NumberField.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import {
    api,
    type BatchConflict,
    type BatchEvent,
    type BatchItem,
    type BatchOptions,
    type BatchPlan,
    type BatchSummary,
    type FolderEntry,
  } from '../../lib/ipc/api';
  import { thumbUrl } from '../../lib/ipc/protocol';
  import { actionSpec } from '../../lib/shortcuts';
  import { DEFAULT_QUALITY, FORMAT_NAMES, fileName } from '../edit/export';
  import { defaultSaveDir, rememberSavePath } from '../../lib/last-dirs';
  import { folderOf } from '../stitch/stitch';
  import ConflictDialog from './ConflictDialog.svelte';
  import {
    DEFAULT_PATTERN,
    DEFAULT_RESIZE,
    FORMAT_CHOICES,
    RESIZE_MODES,
    TOKENS,
    canRun,
    existing,
    formatOf,
    insertToken,
    issueMessage,
    noteworthy,
    planErrorMessage,
    resizeOf,
    rowState,
    tally,
    toggle,
    whole,
    type FormatChoice,
    type Message,
    type ResizeFields,
    type ResizeMode,
  } from './batch';

  interface Props {
    open: boolean;
    /** The open folder's images, which the batch is chosen from. */
    entries: readonly FolderEntry[];
    /** Called after a run that wrote files, which may be in the open folder. */
    onwritten: () => void;
  }

  let { open = $bindable(), entries, onwritten }: Props = $props();

  const uid = $props.id();
  // The sheet is made each time it opens, so it starts with every image of the folder chosen.
  let chosen = $state<string[]>(untrack(() => entries.map((entry) => entry.path)));
  let formatChoice = $state<FormatChoice>('keep');
  let quality = $state(DEFAULT_QUALITY);
  let keepMetadata = $state(true);
  let resizeMode = $state<ResizeMode>('none');
  let fields = $state<ResizeFields>({ ...DEFAULT_RESIZE });
  let dontEnlarge = $state(true);
  let pattern = $state(DEFAULT_PATTERN);
  let first = $state(1);
  /** The folder chosen; null for `picos-batch` beside the files. */
  let folder = $state<string | null>(null);
  let plan = $state<BatchPlan | null>(null);
  /** A plan is on its way for options newer than `plan`'s. */
  let planning = $state(false);
  /** Bumped after a job, so the preview marks the files it wrote. */
  let revision = $state(0);
  let running = $state<{ dryRun: boolean; total: number; finished: number; stopping: boolean } | null>(null);
  let result = $state<{ dryRun: boolean; summary: BatchSummary; items: BatchItem[] } | null>(null);
  let failedToRun = $state(false);
  let asking = $state(false);
  let patternInput = $state<HTMLInputElement | null>(null);
  let filesEl = $state<HTMLUListElement | null>(null);
  let filesScrollTop = $state(0);
  let filesWidth = $state(440);
  let filesHeight = $state(176);
  let tableEl = $state<HTMLDivElement | null>(null);
  let tableScrollTop = $state(0);
  let tableHeight = $state(240);

  const VIRTUAL_GRID_MIN = 60;
  const VIRTUAL_TABLE_MIN = 80;

  $effect(() => {
    const el = filesEl;
    if (!el) return;
    const measure = () => {
      if (el.clientWidth > 0) filesWidth = el.clientWidth;
      if (el.clientHeight > 0) filesHeight = el.clientHeight;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    const el = tableEl;
    if (!el) return;
    const measure = () => {
      if (el.clientHeight > 0) tableHeight = el.clientHeight;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  });

  const fileWindow = $derived.by(() => {
    if (entries.length <= VIRTUAL_GRID_MIN) {
      return { items: entries, topPad: 0, bottomPad: 0 };
    }
    const minTile = 76;
    const gap = 8;
    const innerWidth = Math.max(minTile, filesWidth - 4);
    const cols = Math.max(1, Math.floor((innerWidth + gap) / (minTile + gap)));
    const tileWidth = (innerWidth - gap * (cols - 1)) / cols;
    const rowStride = Math.max(48, tileWidth * 0.75 + 20 + gap);
    const totalRows = Math.ceil(entries.length / cols);
    const overscan = 2;
    const startRow = Math.max(0, Math.floor(filesScrollTop / rowStride) - overscan);
    const endRow = Math.min(totalRows, Math.ceil((filesScrollTop + filesHeight) / rowStride) + overscan);
    return {
      items: entries.slice(startRow * cols, Math.min(entries.length, endRow * cols)),
      topPad: startRow * rowStride,
      bottomPad: Math.max(0, (totalRows - endRow) * rowStride),
    };
  });

  const previewWindow = $derived.by(() => {
    const items = plan?.items ?? [];
    if (items.length <= VIRTUAL_TABLE_MIN) {
      return { items, topPad: 0, bottomPad: 0 };
    }
    const rowHeight = 32;
    const overscan = 12;
    const start = Math.max(0, Math.floor(tableScrollTop / rowHeight) - overscan);
    const end = Math.min(items.length, Math.ceil((tableScrollTop + tableHeight) / rowHeight) + overscan);
    return {
      items: items.slice(start, end),
      topPad: start * rowHeight,
      bottomPad: Math.max(0, (items.length - end) * rowHeight),
    };
  });

  const chosenSet = $derived(new Set(chosen));
  const carriesMetadata = $derived(formatChoice !== 'tiff');
  const options = $derived<BatchOptions>({
    format: formatOf(formatChoice),
    quality,
    keepMetadata: keepMetadata && carriesMetadata,
    resize: resizeOf(resizeMode, fields),
    dontEnlarge,
    pattern,
    start: whole(first),
  });
  const ready = $derived(!planning && !running && canRun(plan));
  const taken = $derived(existing(plan));

  const formats = $derived(
    FORMAT_CHOICES.map((value) => ({
      value,
      label: value === 'keep' ? t('batch.format.keep') : FORMAT_NAMES[value],
    })),
  );
  const resizeModes = $derived(RESIZE_MODES.map((value) => ({ value, label: t(`batch.resize.${value}`) })));

  // The preview from the headers alone; debounced while typing/dragging, and a newer request makes an older answer moot.
  let asked = 0;
  $effect(() => {
    void revision;
    const request = ++asked;
    const paths = [...chosen];
    const wanted = $state.snapshot(options) as BatchOptions;
    const target = folder;
    if (paths.length === 0) {
      plan = null;
      planning = false;
      return;
    }
    planning = true;
    const delay = untrack(() => plan === null) ? 0 : 120;
    const timer = setTimeout(() => {
      api.batchPlan(paths, wanted, target).then(
        (next) => {
          if (request !== asked) return;
          plan = next;
          planning = false;
        },
        () => {
          if (request !== asked) return;
          plan = null;
          planning = false;
        },
      );
    }, delay);
    return () => clearTimeout(timer);
  });

  function say(message: Message): string {
    return t(message.key, message.params);
  }

  /** Puts `token` where the caret is in the name, and the caret after it. */
  async function insert(token: string): Promise<void> {
    const input = patternInput;
    const end = pattern.length;
    const next = insertToken(pattern, token, input?.selectionStart ?? end, input?.selectionEnd ?? end);
    pattern = next.text;
    await tick();
    input?.focus();
    input?.setSelectionRange(next.caret, next.caret);
  }

  async function chooseFolder(): Promise<void> {
    const start = chosen[0];
    const picked = await api.dialogOpenFolder({
      defaultPath: folder ?? defaultSaveDir(start ? folderOf(start) : undefined),
      forWrite: true,
    });
    if (picked) {
      folder = picked;
      rememberSavePath(picked, true);
    }
  }

  /** Convert: asks once first when any result's name is taken in the folder. */
  function convert(): void {
    if (!ready) return;
    if (taken > 0) asking = true;
    else void begin(false, 'skip');
  }

  async function begin(dryRun: boolean, conflict: BatchConflict): Promise<void> {
    if (!canRun(plan) || running) return;
    const items = plan.items;
    const paths = [...chosen];
    running = { dryRun, total: paths.length, finished: 0, stopping: false };
    failedToRun = false;
    const channel = new Channel<BatchEvent>();
    channel.onmessage = (event) => {
      if (running && event.kind === 'finished') running.finished = event.index + 1;
    };
    try {
      const summary = await api.batchRun(paths, $state.snapshot(options) as BatchOptions, folder, conflict, dryRun, channel);
      result = { dryRun, summary, items };
      if (summary.outcomes.some((outcome) => outcome?.kind === 'done')) onwritten();
    } catch {
      failedToRun = true;
    } finally {
      running = null;
      revision += 1;
    }
  }

  function stop(): void {
    if (!running) return;
    running.stopping = true;
    void api.batchCancel();
  }

  // Closing the sheet stops the job after the file it is on.
  $effect(() => {
    if (!open && untrack(() => running)) void api.batchCancel();
  });
  onDestroy(() => {
    if (running) void api.batchCancel();
  });

  const progress = $derived.by(() => {
    if (!running) return '';
    if (running.stopping) return t('batch.stopping');
    const done = Math.min(running.finished + 1, running.total);
    return t(running.dryRun ? 'batch.checking' : 'batch.converting', { done, total: running.total });
  });
</script>

<!-- Batch (DESIGN.md §6.10): images of the open folder converted, resized, and renamed into new files. -->
<Sheet bind:open title={t('batch.title')} closeLabel={t('batch.close')} width="calc(860px * var(--ui-scale))">
  <div class="body" class:split={!result} inert={running !== null}>
    {#if result}
      {@const counts = tally(result.summary)}
      {@const notes = noteworthy(result.summary, result.items)}
      <section class="picos-card" aria-labelledby="{uid}-summary">
        <h3 id="{uid}-summary" class="picos-section-title">
          {t(result.dryRun ? 'batch.summary.dryRun' : result.summary.cancelled ? 'batch.summary.stopped' : 'batch.summary.done')}
        </h3>
        <ul class="counts tabular">
          {#if result.dryRun}
            <li>{t('batch.summary.checked', { count: counts.checked })}</li>
            {#if counts.wouldAsk > 0}<li class="warning">{t('batch.summary.wouldAsk', { count: counts.wouldAsk })}</li>{/if}
          {:else}
            <li>{t('batch.summary.converted', { count: counts.done })}</li>
            {#if counts.skipped > 0}<li>{t('batch.summary.skipped', { count: counts.skipped })}</li>{/if}
          {/if}
          {#if counts.failed > 0}<li class="danger">{t('batch.summary.failed', { count: counts.failed })}</li>{/if}
          {#if counts.notDone > 0}<li>{t('batch.summary.notDone', { count: counts.notDone })}</li>{/if}
        </ul>
        {#if result.dryRun}<p class="note">{t('batch.summary.nothingWritten')}</p>{/if}
        {#if notes.length > 0}
          <ul class="notes">
            {#each notes as note, index (index)}
              <li>
                <span class="name" title={note.source}>{fileName(note.source)}</span>
                <span class="why" title={note.detail}>{say(note.message)}</span>
              </li>
            {/each}
          </ul>
        {/if}
        {#if result.summary.folder}<p class="note path" title={result.summary.folder}>{result.summary.folder}</p>{/if}
      </section>
    {:else}
      <div class="left-pane">
      <section class="picos-card" aria-labelledby="{uid}-files">
        <div class="heading">
          <h3 id="{uid}-files" class="picos-section-title">{t('batch.files')}</h3>
          <span class="picos-pill-badge accent tabular">{t('batch.chosen', { count: chosen.length, total: entries.length })}</span>
          <span class="spacer"></span>
          <Button variant="plain" size="sm" onclick={() => (chosen = entries.map((entry) => entry.path))}>{t('batch.selectAll')}</Button>
          <Button variant="plain" size="sm" onclick={() => (chosen = [])}>{t('batch.selectNone')}</Button>
        </div>
        <ul
          bind:this={filesEl}
          class="files"
          aria-labelledby="{uid}-files"
          style:padding-top="{2 + fileWindow.topPad}px"
          style:padding-bottom="{2 + fileWindow.bottomPad}px"
          onscroll={(event) => (filesScrollTop = event.currentTarget.scrollTop)}
        >
          {#each fileWindow.items as entry (entry.path)}
            {@const checked = chosenSet.has(entry.path)}
            <li>
              <button
                type="button"
                role="checkbox"
                aria-checked={checked}
                class="tile"
                title={entry.name}
                onclick={() => (chosen = toggle(chosen, entry.path, entries))}
              >
                <img src={thumbUrl(entry.thumb)} alt="" loading="lazy" />
                <span class="mark" aria-hidden="true">{#if checked}<Check size={11} strokeWidth={3} />{/if}</span>
                <span class="label">{entry.name}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>

      <section class="picos-card" aria-labelledby="{uid}-options">
        <h3 id="{uid}-options" class="picos-section-title">{t('batch.options')}</h3>
        <div class="grid">
          <span class="label" id="{uid}-format">{t('batch.format')}</span>
          <div class="inline">
            <SegmentedControl
              value={formatChoice}
              options={formats}
              onValueChange={(value) => (formatChoice = value as FormatChoice)}
              labelledby="{uid}-format"
            />
          </div>

          {#if formatChoice === 'keep' || formatChoice === 'jpeg'}
            <span class="label" id="{uid}-quality">{t('batch.quality')}</span>
            <div class="inline quality">
              <Slider
                value={quality}
                min={1}
                max={100}
                onReset={() => (quality = DEFAULT_QUALITY)}
                onValueChange={(value) => (quality = value)}
                labelledby="{uid}-quality"
              />
              <span class="value tabular">
                <SliderValue
                  text={String(quality)}
                  value={quality}
                  min={1}
                  max={100}
                  label={t('batch.quality')}
                  onValueChange={(value) => (quality = value)}
                />
              </span>
            </div>
          {/if}

          <span class="label" id="{uid}-metadata">{t('export.metadata')}</span>
          <div class="inline">
            <Switch
              checked={keepMetadata && carriesMetadata}
              disabled={!carriesMetadata}
              onCheckedChange={(checked) => (keepMetadata = checked)}
              labelledby="{uid}-metadata"
              describedby="{uid}-metadata-detail"
            />
            <span class="detail" id="{uid}-metadata-detail">
              {carriesMetadata ? t('export.metadataDetail') : t('export.metadataTiff')}
            </span>
          </div>

          <span class="label" id="{uid}-resize">{t('batch.resize')}</span>
          <div class="stack">
            <SegmentedControl
              value={resizeMode}
              options={resizeModes}
              onValueChange={(value) => (resizeMode = value as ResizeMode)}
              labelledby="{uid}-resize"
            />
            {#if resizeMode !== 'none'}
              <div class="inline">
                {#if resizeMode === 'longEdge'}
                  <label class="field">
                    {t('batch.longEdge')}
                    <NumberField value={fields.longEdge} min={1} max={65535} unit="px" label={t('batch.longEdge')} onValueChange={(value) => (fields.longEdge = value)} />
                  </label>
                {:else if resizeMode === 'percent'}
                  <label class="field">
                    {t('batch.percent')}
                    <NumberField value={fields.percent} min={1} max={1000} step="any" unit="%" label={t('batch.percent')} onValueChange={(value) => (fields.percent = value)} />
                  </label>
                {:else}
                  <label class="field">
                    {t('batch.width')}
                    <NumberField value={fields.width} min={1} max={65535} unit="px" label={t('batch.width')} onValueChange={(value) => (fields.width = value)} />
                  </label>
                  <label class="field">
                    {t('batch.height')}
                    <NumberField value={fields.height} min={1} max={65535} unit="px" label={t('batch.height')} onValueChange={(value) => (fields.height = value)} />
                  </label>
                {/if}
                <Checkbox checked={dontEnlarge} onCheckedChange={(checked) => (dontEnlarge = checked)} label={t('batch.dontEnlarge')} />
              </div>
            {/if}
          </div>

          <label class="label" for="{uid}-pattern">{t('batch.name')}</label>
          <div class="stack">
            <div class="inline">
              <input
                id="{uid}-pattern"
                class="text"
                bind:this={patternInput}
                value={pattern}
                oninput={(event) => (pattern = event.currentTarget.value)}
                spellcheck="false"
                autocomplete="off"
                aria-describedby="{uid}-name-hint"
              />
              <label class="field">
                {t('batch.start')}
                <NumberField value={first} min={0} label={t('batch.start')} onValueChange={(value) => (first = value)} />
              </label>
            </div>
            <div class="tokens">
              {#each TOKENS as { token, label } (token)}
                <button
                  type="button"
                  class="token"
                  title={t(label)}
                  aria-label={t('batch.insert', { token, label: t(label) })}
                  onclick={() => void insert(token)}
                >
                  {token}
                </button>
              {/each}
            </div>
            <p class="detail" id="{uid}-name-hint">{t('batch.nameHint')}</p>
          </div>

          <span class="label" id="{uid}-folder">{t('batch.folder')}</span>
          <div class="inline" role="group" aria-labelledby="{uid}-folder">
            <span class="path" title={plan?.folder ?? ''}>{plan?.folder ?? ''}</span>
            {#if folder}<Button variant="plain" size="sm" onclick={() => (folder = null)}>{t('batch.defaultFolder')}</Button>{/if}
            <Button size="sm" onclick={() => void chooseFolder()}>{t('batch.chooseFolder')}</Button>
          </div>
        </div>
      </section>
      </div>

      <section class="preview-pane picos-card" aria-labelledby="{uid}-preview">
        <div class="heading">
          <h3 id="{uid}-preview" class="picos-section-title">{t('batch.preview')}</h3>
          {#if plan && !plan.error}
            <span class="picos-pill-badge tabular">{plan.items.length}</span>
            {#if taken > 0}<span class="picos-pill-badge warning tabular">{taken} {t('batch.exists')}</span>{/if}
          {/if}
        </div>
        {#if chosen.length === 0}
          <p class="note">{t('batch.noFiles')}</p>
        {:else if plan?.error}
          <p class="error" role="alert">{say(planErrorMessage(plan.error))}</p>
        {:else if plan}
          <div
            bind:this={tableEl}
            class="table"
            onscroll={(event) => (tableScrollTop = event.currentTarget.scrollTop)}
          >
            <table>
              <thead>
                <tr>
                  <th scope="col">{t('batch.column.original')}</th>
                  <th scope="col">{t('batch.column.result')}</th>
                  <th scope="col" class="size">{t('batch.column.size')}</th>
                </tr>
              </thead>
              <tbody>
                {#if previewWindow.topPad > 0}
                  <tr class="spacer-row" aria-hidden="true">
                    <td colspan="3" style:height="{previewWindow.topPad}px"></td>
                  </tr>
                {/if}
                {#each previewWindow.items as item (item.source)}
                  {@const state = rowState(item)}
                  <tr class={state}>
                    <td><span class="name" title={item.source}>{fileName(item.source)}</span></td>
                    <td>
                      <div class="result">
                        <div class="result-top">
                          <span class="name" title={item.name ?? ''}>{item.name ?? '—'}</span>
                          {#if !item.issue && item.exists}
                            <span class="tag exists">{t('batch.exists')}</span>
                          {/if}
                          {#if item.animated}<span class="tag">{t('batch.firstFrame')}</span>{/if}
                        </div>
                        {#if item.issue}
                          <span class="issue-note" title={item.issue.kind === 'unreadable' ? item.issue.message : undefined}>
                            {say(issueMessage(item.issue))}
                          </span>
                        {/if}
                      </div>
                    </td>
                    <td class="size tabular">{item.name ? t('batch.size', { width: item.width, height: item.height }) : ''}</td>
                  </tr>
                {/each}
                {#if previewWindow.bottomPad > 0}
                  <tr class="spacer-row" aria-hidden="true">
                    <td colspan="3" style:height="{previewWindow.bottomPad}px"></td>
                  </tr>
                {/if}
              </tbody>
            </table>
          </div>
        {/if}
        <p class="note">{t('batch.editsNote')}</p>
      </section>
    {/if}
  </div>

  <footer>
    {#if running}
      <div
        class="picos-progress track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={running.total}
        aria-valuenow={running.finished}
        aria-valuetext={progress}
      >
        <div class="picos-progress-fill" style:width="{(running.finished / Math.max(running.total, 1)) * 100}%"></div>
      </div>
      <span class="status tabular" role="status">{progress}</span>
      <span class="spacer"></span>
      <Button disabled={running.stopping} onclick={stop}>{t('batch.stop')}</Button>
    {:else if result}
      {#if !result.dryRun && tally(result.summary).done > 0}
        <Button onclick={() => void api.batchReveal()}>{t(actionSpec('reveal').label)}</Button>
      {/if}
      <span class="spacer"></span>
      <Button onclick={() => (result = null)}>{t('batch.back')}</Button>
      <Button variant="primary" onclick={() => (open = false)}>{t('batch.done')}</Button>
    {:else}
      <Button disabled={!ready} onclick={() => void begin(true, 'skip')}>{t('batch.dryRun')}</Button>
      <span class="spacer"></span>
      {#if failedToRun}<span class="status failed" role="status">{t('batch.failed')}</span>{/if}
      <Button onclick={() => (open = false)}>{t('batch.cancel')}</Button>
      <Button variant="primary" disabled={!ready} onclick={convert}>{t('batch.run')}</Button>
    {/if}
  </footer>
</Sheet>

<ConflictDialog
  bind:open={asking}
  count={taken}
  folder={plan?.folder ? fileName(plan.folder) : ''}
  onchoose={(conflict) => void begin(false, conflict)}
/>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
  }

  .body.split {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 0.85fr);
    align-items: start;
    gap: var(--space-4);
  }

  @container picos-sheet (max-width: 680px) {
    .body.split {
      grid-template-columns: 1fr;
    }
  }

  .left-pane {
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

  .heading {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .heading h3 {
    margin: 0;
  }

  .spacer {
    flex: 1;
  }

  .files {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(76px * var(--ui-scale)), 1fr));
    gap: var(--space-2);
    max-height: calc(176px * var(--ui-scale));
    margin: 0;
    padding: 2px;
    overflow-y: auto;
    list-style: none;
  }

  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-secondary);
    font: var(--text-caption);
    text-align: left;
  }

  .tile img {
    width: 100%;
    aspect-ratio: 4 / 3;
    object-fit: cover;
    border-radius: var(--radius-control);
    background: var(--surface);
    opacity: 0.45;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .tile[aria-checked='true'] img {
    opacity: 1;
    box-shadow: 0 0 0 2px var(--accent);
  }

  .tile[aria-checked='true'] {
    color: var(--text);
  }

  .mark {
    position: absolute;
    top: var(--space-1);
    right: var(--space-1);
    display: grid;
    place-items: center;
    width: calc(16px * var(--ui-scale));
    height: calc(16px * var(--ui-scale));
    border: 1px solid var(--border-control);
    border-radius: 50%;
    background: var(--bg);
    color: var(--on-accent);
  }

  .tile[aria-checked='true'] .mark {
    border-color: var(--accent);
    background: var(--accent);
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .grid {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-3) var(--space-4);
    align-items: start;
  }

  .grid > .label {
    min-height: var(--control-height);
    display: flex;
    align-items: center;
    color: var(--text);
    font: var(--text-body);
  }

  .inline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    min-height: var(--control-height);
    min-width: 0;
  }

  .stack {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    min-width: 0;
  }

  .stack > .inline {
    align-self: stretch;
  }

  .quality {
    flex-wrap: nowrap;
    max-width: calc(320px * var(--ui-scale));
  }

  .value {
    min-width: calc(28px * var(--ui-scale));
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: right;
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text);
    font: var(--text-footnote);
  }

  .field :global(.field) {
    width: calc(96px * var(--ui-scale));
  }

  .detail,
  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .detail {
    flex: 1;
    min-width: calc(200px * var(--ui-scale));
  }

  section .note {
    margin-top: var(--space-2);
  }

  .text {
    box-sizing: border-box;
    flex: 1;
    min-width: calc(180px * var(--ui-scale));
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text);
    font: var(--text-body);
  }

  .text:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .tokens {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .token {
    padding: 1px var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface);
    color: var(--text);
    font: var(--text-footnote);
    font-variant-numeric: tabular-nums;
  }

  .token:hover {
    background: var(--fill-hover);
  }

  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-secondary);
    font: var(--text-footnote);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .table {
    max-height: calc(240px * var(--ui-scale));
    overflow-y: auto;
    scrollbar-gutter: stable;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
  }

  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
    color: var(--text);
    font: var(--text-footnote);
  }

  th {
    position: sticky;
    top: 0;
    padding: var(--space-1) var(--space-2);
    background: var(--surface);
    color: var(--text-secondary);
    font: var(--text-caption);
    text-align: left;
  }

  th:first-child {
    width: 34%;
  }

  th.size {
    width: calc(104px * var(--ui-scale));
  }

  td {
    padding: calc(5px * var(--ui-scale)) var(--space-2);
    border-top: 1px solid var(--border);
    vertical-align: top;
  }

  tr.spacer-row td {
    padding: 0;
    border-top: 0;
  }

  .size {
    text-align: right;
  }

  td .name {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .result {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    min-width: 0;
    overflow: hidden;
  }

  .result-top {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    max-width: 100%;
    min-width: 0;
  }

  .result .name {
    flex: 0 1 auto;
    min-width: 0;
  }

  .issue-note {
    max-width: 100%;
    color: var(--danger-text);
    font: var(--text-caption);
    line-height: 1.3;
    white-space: normal;
    word-break: break-word;
  }

  .tag {
    flex: none;
    padding: 0 var(--space-1);
    border-radius: 3px;
    background: var(--fill-hover);
    color: var(--text-secondary);
    font: var(--text-caption);
    white-space: nowrap;
  }

  .tag.exists {
    color: var(--warning-text);
  }

  .error,
  .danger,
  .failed {
    color: var(--danger-text);
  }

  .warning {
    color: var(--warning-text);
  }

  tr.issue .name {
    color: var(--danger-text);
  }

  .error {
    margin: 0;
    font: var(--text-footnote);
  }

  .counts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-4);
    margin: 0;
    padding: 0;
    color: var(--text);
    font: var(--text-body);
    list-style: none;
  }

  .notes {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: calc(240px * var(--ui-scale));
    margin: var(--space-3) 0 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    font: var(--text-footnote);
  }

  .notes li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
    gap: var(--space-3);
  }

  .notes .name {
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .why {
    color: var(--text-secondary);
  }

  .path.note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .status {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .status.failed {
    color: var(--danger-text);
  }

  .track {
    flex: none;
    width: calc(160px * var(--ui-scale));
  }
</style>
