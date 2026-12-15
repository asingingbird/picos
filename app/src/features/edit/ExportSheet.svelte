<script lang="ts">
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, type EditOp, type ExportFormat, type OpenedImage } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import {
    DEFAULT_QUALITY,
    EXPORT_FORMATS,
    EXTENSIONS,
    FORMAT_NAMES,
    onlyTurns,
    savingFormat,
    suggestedPath,
  } from './export';

  interface Props {
    open: boolean;
    /** What is exported: the file, or its edited version. */
    image: OpenedImage;
    /** The file `image` shows, for its format and folder. */
    source: OpenedImage;
    /** The edits in effect; none outside edit mode. */
    ops: readonly EditOp[];
    onexported: (path: string) => void;
    /** The command's error, for the message to show. */
    onfailed: (error: unknown) => void;
  }

  let { open = $bindable(), image, source, ops, onexported, onfailed }: Props = $props();

  const uid = $props.id();
  // The sheet is made each time it opens, so it starts from that image's format.
  let format = $state<ExportFormat>(untrack(() => savingFormat(source.info.format) ?? 'png'));
  let quality = $state(DEFAULT_QUALITY);
  let keepMetadata = $state(true);
  let busy = $state(false);
  let footer = $state<HTMLElement | null>(null);

  /** Focus starts on Export..., so Return goes on to choosing where. */
  function focusExport(event: Event): void {
    event.preventDefault();
    footer?.querySelector<HTMLElement>('[data-primary]')?.focus();
  }

  const formats = EXPORT_FORMATS.map((value) => ({ value, label: FORMAT_NAMES[value] }));
  const carriesMetadata = $derived(format !== 'tiff');
  /** A JPEG only turned and flipped, kept as a JPEG with its metadata, is re-tagged, not encoded again. */
  const lossless = $derived(
    format === 'jpeg' && keepMetadata && source.info.format === 'jpeg' && onlyTurns(ops),
  );

  async function choosePath(): Promise<void> {
    if (busy) return;
    const targetId = image.id;
    const targetFormat = format;
    const targetQuality = quality;
    const targetKeepMetadata = keepMetadata && carriesMetadata;
    const rename = ops.length > 0 ? (stem: string) => t('export.editedName', { stem }) : undefined;
    busy = true;
    try {
      const path = await api.dialogSaveFile({
        defaultPath: defaultSavePath(suggestedPath(source.path, targetFormat, rename)),
        filters: [{ name: FORMAT_NAMES[targetFormat], extensions: [...EXTENSIONS[targetFormat]] }],
      });
      if (!path) return;
      rememberSavePath(path);
      await api.exportImage(targetId, path, {
        format: targetFormat,
        quality: targetQuality,
        keepMetadata: targetKeepMetadata,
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

<!-- Export (DESIGN.md §6.2): a copy in a chosen format, never the original. -->
<Sheet
  bind:open
  title={t('export.title')}
  closeLabel={t('export.cancel')}
  width="calc(440px * var(--ui-scale))"
  onOpenAutoFocus={focusExport}
>
  <div class="body">
    <div class="picos-card">
      <div class="field">
        <span class="label" id="{uid}-format">{t('export.format')}</span>
        <SegmentedControl
          value={format}
          options={formats}
          onValueChange={(value) => (format = value as ExportFormat)}
          labelledby="{uid}-format"
        />
      </div>

      {#if format === 'jpeg'}
        <div class="divider"></div>
        <div class="field">
          <span class="label" id="{uid}-quality">{t('export.quality')}</span>
          {#if lossless}
            <p class="lossless-note">{t('export.lossless')}</p>
          {:else}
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
                label={t('export.quality')}
                onValueChange={(value) => (quality = value)}
              />
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <div class="picos-card">
      <div class="field">
        <div class="text">
          <span class="label" id="{uid}-metadata">{t('export.metadata')}</span>
          <p class="detail" id="{uid}-metadata-detail">
            {carriesMetadata ? t('export.metadataDetail') : t('export.metadataTiff')}
          </p>
        </div>
        <Switch
          checked={keepMetadata && carriesMetadata}
          disabled={!carriesMetadata}
          onCheckedChange={(checked) => (keepMetadata = checked)}
          labelledby="{uid}-metadata"
          describedby="{uid}-metadata-detail"
        />
      </div>
    </div>
  </div>

  <footer bind:this={footer}>
    <Button onclick={() => (open = false)}>{t('export.cancel')}</Button>
    <Button variant="primary" disabled={busy} onclick={() => void choosePath()} data-primary>
      {t('export.confirm')}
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

  .lossless-note {
    margin: 0;
    min-width: 0;
    max-width: 100%;
    color: var(--success-text);
    font: var(--text-footnote);
    overflow-wrap: anywhere;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .label {
    flex: none;
    color: var(--text);
    font: var(--text-body);
    font-weight: 500;
  }

  .detail {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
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
