<script lang="ts">
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import {
    api,
    type OpenedImage,
    type VideoEditPlan,
    type VideoFormat,
  } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import { DEFAULT_QUALITY } from '../edit/export';
  import {
    suggestedFramePath,
    suggestedVideoExportPath,
    type VideoEditDocument,
  } from './video-edit.svelte';

  interface Props {
    open: boolean;
    image: OpenedImage;
    initialMode?: 'video' | 'frame';
    editDoc?: VideoEditDocument | null;
    getCurrentTime: () => number;
    oncaptureframe: (format: 'png' | 'jpeg', quality: number) => Promise<Uint8Array | null>;
    onexported: (path: string) => void;
    onfailed: (error: unknown) => void;
  }

  let {
    open = $bindable(),
    image,
    initialMode = 'video',
    editDoc = null,
    getCurrentTime,
    oncaptureframe,
    onexported,
    onfailed,
  }: Props = $props();

  const uid = $props.id();
  const editable = $derived(Boolean(image.info.video?.editable));
  let mode = $state<'video' | 'frame'>(
    untrack(() => (initialMode === 'frame' || !image.info.video?.editable ? 'frame' : 'video')),
  );
  let frameFormat = $state<'png' | 'jpeg'>('png');
  let quality = $state(DEFAULT_QUALITY);
  let busy = $state(false);
  let footer = $state<HTMLElement | null>(null);

  const modes = $derived([
    { value: 'video', label: t('video.exportModeVideo'), disabled: !editable },
    { value: 'frame', label: t('video.exportModeFrame') },
  ]);
  const frameFormats = [
    { value: 'png', label: 'PNG' },
    { value: 'jpeg', label: 'JPEG' },
  ];
  const containerFormat = $derived<VideoFormat>(
    image.info.format === 'mov' ? 'mov' : 'mp4',
  );
  const summary = $derived(editDoc ? editDoc.summaryItems(t) : []);

  function focusConfirm(event: Event): void {
    event.preventDefault();
    footer?.querySelector<HTMLElement>('[data-primary]')?.focus();
  }

  async function confirm(): Promise<void> {
    if (busy) return;
    busy = true;
    try {
      if (mode === 'video' && editable) {
        const plan: VideoEditPlan = editDoc
          ? editDoc.toPlan()
          : { rotateQuarters: 0, mirrorHorizontal: false, muteAudio: false };
        const ext = containerFormat;
        const suggested = suggestedVideoExportPath(image.path, containerFormat, (stem) =>
          t('video.exportVideoName', { stem }),
        );
        const path = await api.dialogSaveFile({
          defaultPath: defaultSavePath(suggested),
          filters: [{ name: t('dialog.videoFiles'), extensions: [ext] }],
        });
        if (!path) return;
        rememberSavePath(path);
        await api.exportVideo(image.id, path, plan);
        open = false;
        onexported(path);
      } else {
        const time = getCurrentTime();
        const bytes = await oncaptureframe(frameFormat, quality);
        if (!bytes) throw new Error('frame capture failed');
        const ext = frameFormat === 'jpeg' ? 'jpg' : 'png';
        const suggested = suggestedFramePath(image.path, time, frameFormat, (stem, ts) =>
          t('video.exportFrameName', { stem, time: ts }),
        );
        const path = await api.dialogSaveFile({
          defaultPath: defaultSavePath(suggested),
          filters: [{ name: frameFormat.toUpperCase(), extensions: [ext] }],
        });
        if (!path) return;
        rememberSavePath(path);
        await api.saveVideoFrame(path, bytes);
        open = false;
        onexported(path);
      }
    } catch (error) {
      onfailed(error);
    } finally {
      busy = false;
    }
  }
</script>

<Sheet
  bind:open
  title={t('video.exportTitle')}
  closeLabel={t('video.exportCancel')}
  width="calc(440px * var(--ui-scale))"
  onOpenAutoFocus={focusConfirm}
>
  <div class="body">
    <div class="picos-card">
      <div class="field">
        <span class="label" id="{uid}-mode">{t('video.exportTitle')}</span>
        <SegmentedControl
          value={mode}
          options={modes}
          onValueChange={(value) => (mode = value as 'video' | 'frame')}
          labelledby="{uid}-mode"
        />
      </div>

      {#if mode === 'video'}
        <div class="divider"></div>
        <div class="field">
          <span class="label">{t('video.exportContainer')}</span>
          <span class="picos-pill-badge accent">{containerFormat.toUpperCase()}</span>
        </div>
        {#if summary.length > 0}
          <ul class="summary">
            {#each summary as item (item)}
              <li>{item}</li>
            {/each}
          </ul>
        {/if}
        <p class="lossless-note">{t('video.exportLosslessDetail')}</p>
      {:else}
        <div class="divider"></div>
        <div class="field">
          <span class="label" id="{uid}-format">{t('video.exportFrameFormat')}</span>
          <SegmentedControl
            value={frameFormat}
            options={frameFormats}
            onValueChange={(value) => (frameFormat = value as 'png' | 'jpeg')}
            labelledby="{uid}-format"
          />
        </div>
        {#if frameFormat === 'jpeg'}
          <div class="divider"></div>
          <div class="field">
            <span class="label" id="{uid}-quality">{t('video.exportQuality')}</span>
            <div class="quality">
              <Slider
                value={quality}
                min={1}
                max={100}
                onReset={() => (quality = DEFAULT_QUALITY)}
                onValueChange={(value) => (quality = value)}
                labelledby="{uid}-quality"
              />
              <SliderValue
                text={String(quality)}
                value={quality}
                min={1}
                max={100}
                label={t('video.exportQuality')}
                onValueChange={(value) => (quality = value)}
              />
            </div>
          </div>
        {/if}
      {/if}
    </div>
  </div>

  <footer bind:this={footer}>
    <Button onclick={() => (open = false)}>{t('video.exportCancel')}</Button>
    <Button variant="primary" disabled={busy} onclick={() => void confirm()} data-primary>
      {t('video.exportConfirm')}
    </Button>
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

  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-width: 0;
    min-height: var(--control-height);
  }

  .label {
    flex: none;
    color: var(--text);
    font: var(--text-body);
    font-weight: 500;
  }

  .lossless-note {
    margin: 0;
    color: var(--success-text);
    font: var(--text-footnote);
  }

  .summary {
    margin: 0;
    padding-left: calc(16px * var(--ui-scale));
    color: var(--text);
    font: var(--text-footnote);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .quality {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    min-width: 0;
  }

  .quality :global(.picos-slider) {
    --slider-width: min(100%, calc(170px * var(--ui-scale)));
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }
</style>
