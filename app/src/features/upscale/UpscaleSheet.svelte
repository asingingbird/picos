<script lang="ts">
  import { Channel } from '@tauri-apps/api/core';
  import { onDestroy, onMount, untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import {
    api,
    errorKind,
    type OpenedImage,
    type UpscaleModel,
    type UpscaleProgress,
    type UpscaleScale,
  } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import { formatFileSize } from '../inspector/format';
  import { failureMessage, upscaleModels } from './upscale-models.svelte';
  import { UPSCALE_MODELS, UPSCALE_SCALES, upscaledPath, upscaledSize } from './upscale';

  interface Props {
    open: boolean;
    /** What is upscaled: the file, or its edited version as it shows. */
    image: OpenedImage;
    /** The file `image` shows, whose folder and name the result takes. */
    source: OpenedImage;
    /** Called with the saved file once it is written, as the sheet closes. */
    onupscaled: (path: string) => void;
    /** The command's error, for the message to show. */
    onfailed: (error: unknown) => void;
  }

  let { open = $bindable(), image, source, onupscaled, onfailed }: Props = $props();

  const uid = $props.id();
  let model = $state<UpscaleModel>('fast');
  let scale = $state<UpscaleScale>(4);
  /** What is running: the model's download, or the upscale and how many tiles are done. */
  let phase = $state<'idle' | 'download' | 'run'>('idle');
  let choosing = $state(false);
  let tiles = $state<UpscaleProgress | null>(null);

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);
  const target = $derived(upscaledSize({ width: image.info.width, height: image.info.height }, scale));
  const missing = $derived(upscaleModels.statuses.length > 0 && !upscaleModels.installed(model));
  const download = $derived(upscaleModels.downloading);
  const failure = $derived(upscaleModels.failure?.model === model ? upscaleModels.failure.kind : null);

  const models = $derived(UPSCALE_MODELS.map((value) => ({ value, label: t(`upscale.model.${value}`) })));
  const scales = UPSCALE_SCALES.map((value) => ({ value: String(value), label: `${value}×` }));

  /** The bar's share and what it says. */
  const progress = $derived.by(() => {
    if (phase === 'download' && download) {
      const { done, total } = download.progress;
      return {
        share: total > 0 ? done / total : 0,
        text: t('upscale.downloading', { done: size(done), total: size(total) }),
      };
    }
    if (phase === 'run') {
      const done = tiles?.done ?? 0;
      const total = tiles?.total ?? 0;
      return {
        share: total > 0 ? done / total : 0,
        text: total > 0 ? t('upscale.progress', { percent: Math.round((done / total) * 100) }) : t('upscale.starting'),
      };
    }
    return null;
  });

  onMount(() => {
    void upscaleModels.refresh().catch(() => {});
  });

  /** Asks where to save, downloads the model if it is missing, then upscales and saves. */
  async function start(): Promise<void> {
    if (!target || phase !== 'idle' || choosing) return;
    const targetId = image.id;
    const chosen = { model, scale };
    choosing = true;
    let path: string | null;
    try {
      path = await api.dialogSaveFile({
        defaultPath: defaultSavePath(upscaledPath(source.path, chosen.scale)),
        filters: [{ name: 'PNG', extensions: ['png'] }],
      });
    } finally {
      choosing = false;
    }
    if (!path || !open) return;
    rememberSavePath(path);
    if (!upscaleModels.installed(chosen.model)) {
      phase = 'download';
      const installed = await upscaleModels.download(chosen.model);
      if (!installed || !open) {
        phase = 'idle';
        return;
      }
    }
    phase = 'run';
    tiles = null;
    const channel = new Channel<UpscaleProgress>();
    channel.onmessage = (progress) => (tiles = progress);
    try {
      await api.upscaleRun(targetId, chosen.model, chosen.scale, path, channel);
      phase = 'idle';
      open = false;
      onupscaled(path);
    } catch (error) {
      phase = 'idle';
      if (errorKind(error) !== 'cancelled') onfailed(error);
    }
  }

  /** Stops what is running; a download keeps what it fetched for the next one. */
  function stop(): void {
    if (phase === 'download') upscaleModels.cancel();
    else if (phase === 'run') void api.upscaleCancel();
  }

  // Closing the sheet stops what runs: the result would come long after.
  $effect(() => {
    if (!open) untrack(stop);
  });
  onDestroy(stop);
</script>

<!-- AI upscale (DESIGN.md §6.8): a new, larger PNG beside the original, never an edit step. -->
<Sheet bind:open title={t('upscale.title')} closeLabel={t('upscale.close')} width="calc(460px * var(--ui-scale))">
  <div class="body">
    <div class="picos-card">
      <div class="row">
        <span id="{uid}-model" class="label">{t('upscale.model')}</span>
        <SegmentedControl
          value={model}
          options={models}
          onValueChange={(value) => (model = value as UpscaleModel)}
          labelledby="{uid}-model"
        />
      </div>
      <p class="note">{t(`upscale.model.${model}.detail`)}</p>
      <div class="divider"></div>
      <div class="row">
        <span id="{uid}-scale" class="label">{t('upscale.scale')}</span>
        <SegmentedControl
          value={String(scale)}
          options={scales}
          onValueChange={(value) => (scale = Number(value) as UpscaleScale)}
          labelledby="{uid}-scale"
        />
      </div>
      {#if target}
        <div class="result-pill tabular">
          {t('upscale.size', { width: target.width, height: target.height })}
        </div>
      {:else}
        <p class="note failure" role="alert">{t('upscale.tooLarge')}</p>
      {/if}
    </div>

    {#if missing}
      <div class="picos-callout accent">
        <span>{t('upscale.downloadNote', { size: size(upscaleModels.remaining(model)) })}</span>
      </div>
    {/if}
    {#if failure}
      <p class="note failure" role="alert">{t(failureMessage(failure))}</p>
    {/if}
  </div>

  <footer>
    {#if progress}
      <div
        class="picos-progress track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(progress.share * 100)}
        aria-valuetext={progress.text}
      >
        <div class="picos-progress-fill" style:width="{progress.share * 100}%"></div>
      </div>
      <span class="status tabular" role="status">{progress.text}</span>
      <span class="spacer"></span>
      <Button onclick={stop}>{t('upscale.cancel')}</Button>
    {:else}
      <span class="spacer"></span>
      <Button onclick={() => (open = false)}>{t('upscale.cancel')}</Button>
      <Button
        variant="primary"
        disabled={!target || upscaleModels.statuses.length === 0 || (download !== null && download.model !== model)}
        onclick={() => void start()}
      >
        {t('upscale.start')}
      </Button>
    {/if}
  </footer>
</Sheet>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
  }

  .divider {
    height: 1px;
    background: var(--border-subtle);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .label {
    color: var(--text);
    font: var(--text-body);
    font-weight: 500;
  }

  .result-pill {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: calc(7px * var(--ui-scale)) var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .failure {
    color: var(--danger-text);
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .track {
    flex: none;
    width: calc(150px * var(--ui-scale));
  }

  .status {
    overflow: hidden;
    color: var(--text-secondary);
    font: var(--text-footnote);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .spacer {
    flex: 1;
  }
</style>
