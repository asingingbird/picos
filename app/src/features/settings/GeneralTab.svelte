<script lang="ts">
  import { onMount } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import { offersOcr } from '../../lib/platform';
  import { settings } from '../../lib/settings.svelte';
  import { formatFileSize } from '../inspector/format';
  import { failureMessage, ocrModels } from '../ocr/ocr-models.svelte';
  import Group from './Group.svelte';
  import Row from './Row.svelte';
  import { setUpdateChecks } from './updates';

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);

  /** What the Text recognition row says: the download's progress, its failure, or what is on disk. */
  const ocrDetail = $derived.by(() => {
    const { progress, failure, status } = ocrModels;
    if (progress) return t('ocr.progress', { done: size(progress.done), total: size(progress.total) });
    if (failure) return t(failureMessage(failure));
    if (!status) return undefined;
    return status.installed
      ? t('settings.ocr.installed', { size: size(status.total) })
      : t('settings.ocr.missing', { size: size(status.total - status.bytes) });
  });

  onMount(() => {
    if (offersOcr) void ocrModels.refresh().catch(() => {});
  });

  /** Slideshow intervals the slider stops at, in seconds (2 to 60). */
  const SLIDESHOW_STEPS = [2, 3, 4, 5, 6, 8, 10, 12, 15, 20, 30, 45, 60];

  const seconds = $derived(settings.value.slideshowSeconds);
  /** The stop nearest to the stored value, which may lie between stops. */
  const stop = $derived(
    SLIDESHOW_STEPS.reduce(
      (best, step, index) => (Math.abs(step - seconds) < Math.abs(SLIDESHOW_STEPS[best]! - seconds) ? index : best),
      0,
    ),
  );
</script>

<Group>
  <Row id="settings-updates" label={t('settings.updates')} detail={t('settings.updates.detail')}>
    <Switch
      checked={settings.value.updateChecks === true}
      onCheckedChange={setUpdateChecks}
      labelledby="settings-updates"
      describedby="settings-updates-detail"
    />
  </Row>
  <Row id="settings-slideshow" label={t('settings.slideshow')} detail={t('settings.slideshow.detail')}>
    <Slider
      value={stop}
      onValueChange={(index) => settings.update({ slideshowSeconds: SLIDESHOW_STEPS[index]! })}
      min={0}
      max={SLIDESHOW_STEPS.length - 1}
      labelledby="settings-slideshow"
      valuetext={t('settings.seconds', { seconds })}
    />
    <span class="value tabular">{t('settings.seconds', { seconds })}</span>
  </Row>
</Group>

{#if offersOcr}
  <Group>
    <Row id="settings-ocr" label={t('settings.ocr')} detail={ocrDetail}>
      {#if ocrModels.progress}
        <Button onclick={() => ocrModels.cancel()}>{t('ocr.cancel')}</Button>
      {:else if ocrModels.installed}
        <Button disabled={ocrModels.deleting} onclick={() => void ocrModels.remove()}>
          {t('settings.ocr.delete')}
        </Button>
      {:else}
        <Button disabled={ocrModels.status === null} onclick={() => void ocrModels.download()}>
          {t('settings.ocr.download')}
        </Button>
      {/if}
    </Row>
  </Group>
{/if}

<style>
  .value {
    min-width: calc(40px * var(--ui-scale));
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: right;
  }
</style>
