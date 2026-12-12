<script lang="ts">
  import { onMount } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import type { Language, UpscaleModel } from '../../lib/ipc/api';
  import { offersOcr, offersUpscale, platform } from '../../lib/platform';
  import { settings } from '../../lib/settings.svelte';
  import { bindings, chordLabel } from '../../lib/shortcuts';
  import { screenshotShortcut } from '../capture/screenshot-shortcut.svelte';
  import { formatFileSize } from '../inspector/format';
  import { failureMessage, ocrModels } from '../ocr/ocr-models.svelte';
  import { UPSCALE_MODELS } from '../upscale/upscale';
  import { failureMessage as upscaleFailure, upscaleModels } from '../upscale/upscale-models.svelte';
  import Group from './Group.svelte';
  import Row from './Row.svelte';
  import { setUpdateChecks } from './updates';

  const size = (bytes: number) => formatFileSize(bytes, i18n.locale);

  const LANGUAGES: readonly Language[] = ['system', 'en', 'zh-CN'];
  /** Each language by its own name, as systems list them, after the system's. */
  const languages = $derived([
    { value: 'system', label: t('settings.language.system') },
    { value: 'en', label: 'English' },
    { value: 'zh-CN', label: '简体中文' },
  ]);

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

  /** What an AI upscale model's row says, as the Text recognition row does. */
  function upscaleDetail(model: UpscaleModel): string | undefined {
    const { downloading, failure } = upscaleModels;
    if (downloading?.model === model) {
      const { done, total } = downloading.progress;
      return t('ocr.progress', { done: size(done), total: size(total) });
    }
    if (failure?.model === model) return t(upscaleFailure(failure.kind));
    const status = upscaleModels.status(model);
    if (!status) return undefined;
    return status.installed
      ? t('upscale.settings.installed', { size: size(status.size) })
      : t('upscale.settings.missing', { size: size(status.remaining) });
  }

  onMount(() => {
    if (offersOcr) void ocrModels.refresh().catch(() => {});
    if (offersUpscale) void upscaleModels.refresh().catch(() => {});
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

  /** Take Screenshot's chord, which the system-wide shortcut uses. */
  const screenshotChord = $derived(bindings('screenshot', settings.value.shortcuts)[0]);
  /** Wayland gives apps no shortcuts that work in other apps. */
  const globalUnavailable = $derived(screenshotShortcut.status === 'unavailable');
  /** What the system-wide shortcut's row says: what it does, or why it does not. */
  const globalDetail = $derived.by(() => {
    if (globalUnavailable) return t('settings.globalScreenshot.unavailable');
    if (!screenshotChord) return t('settings.globalScreenshot.none');
    const shortcut = chordLabel(screenshotChord);
    if (settings.value.globalScreenshotShortcut && screenshotShortcut.status === 'taken') {
      return t('settings.globalScreenshot.taken', { shortcut });
    }
    if (settings.value.globalScreenshotShortcut && screenshotShortcut.status === 'unsuitable') {
      return t('settings.globalScreenshot.unsuitable', { shortcut });
    }
    return t('settings.globalScreenshot.detail', { shortcut });
  });

  /** The screenshot delays offered, in seconds; 0 is none. */
  const delays = $derived(
    [0, 3, 5, 10].map((delay) => ({
      value: String(delay),
      label: delay === 0 ? t('settings.screenshotDelay.off') : t('settings.seconds', { seconds: delay }),
    })),
  );
</script>

<Group title={t('settings.group.app')}>
  <Row id="settings-language" label={t('settings.language')}>
    <div class="language">
      <Select
        value={settings.value.language}
        options={languages}
        onValueChange={(value) => {
          const language = LANGUAGES.find((candidate) => candidate === value);
          if (language) settings.update({ language });
        }}
        labelledby="settings-language"
      />
    </div>
  </Row>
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
    <span class="value tabular">
      <!-- A typed interval may fall between the slider's stops; the slider shows the nearest. -->
      <SliderValue
        text={t('settings.seconds', { seconds })}
        value={seconds}
        min={SLIDESHOW_STEPS[0]!}
        max={SLIDESHOW_STEPS.at(-1)!}
        label={t('settings.slideshow')}
        onValueChange={(slideshowSeconds) => settings.update({ slideshowSeconds })}
      />
    </span>
  </Row>
</Group>

<Group title={t('settings.group.capture')}>
  <Row id="settings-tray" label={t(`settings.trayIcon.${platform}`)} detail={t('settings.trayIcon.detail')}>
    <Switch
      checked={settings.value.trayIcon}
      onCheckedChange={(trayIcon) => settings.update({ trayIcon })}
      labelledby="settings-tray"
      describedby="settings-tray-detail"
    />
  </Row>
  <Row id="settings-global-screenshot" label={t('settings.globalScreenshot')} detail={globalDetail}>
    <Switch
      checked={settings.value.globalScreenshotShortcut && !globalUnavailable}
      disabled={globalUnavailable}
      onCheckedChange={(globalScreenshotShortcut) => settings.update({ globalScreenshotShortcut })}
      labelledby="settings-global-screenshot"
      describedby="settings-global-screenshot-detail"
    />
  </Row>
  <Row id="settings-screenshot-delay" label={t('settings.screenshotDelay')} detail={t('settings.screenshotDelay.detail')}>
    <SegmentedControl
      value={String(settings.value.screenshotDelay)}
      options={delays}
      onValueChange={(value) => settings.update({ screenshotDelay: Number(value) })}
      labelledby="settings-screenshot-delay"
    />
  </Row>
</Group>

{#if offersOcr}
  <Group title={t('settings.group.ai')}>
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

{#if offersUpscale}
  <Group>
    {#each UPSCALE_MODELS as model (model)}
      <Row id="settings-upscale-{model}" label={t(`upscale.settings.${model}`)} detail={upscaleDetail(model)}>
        {#if upscaleModels.downloading?.model === model}
          <Button onclick={() => upscaleModels.cancel()}>{t('upscale.cancel')}</Button>
        {:else if upscaleModels.installed(model)}
          <Button disabled={upscaleModels.deleting !== null} onclick={() => void upscaleModels.remove(model)}>
            {t('upscale.settings.delete')}
          </Button>
        {:else}
          <Button
            disabled={upscaleModels.statuses.length === 0 || upscaleModels.downloading !== null}
            onclick={() => void upscaleModels.download(model)}
          >
            {t('upscale.settings.download')}
          </Button>
        {/if}
      </Row>
    {/each}
  </Group>
{/if}

<style>
  .language {
    width: calc(160px * var(--ui-scale));
  }

  .value {
    min-width: calc(40px * var(--ui-scale));
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: right;
  }
</style>
