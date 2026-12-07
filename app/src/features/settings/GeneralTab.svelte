<script lang="ts">
  import { Slider } from 'bits-ui';

  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { settings } from '../../lib/settings.svelte';
  import Group from './Group.svelte';
  import Row from './Row.svelte';
  import { setUpdateChecks } from './updates';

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
    <Slider.Root
      type="single"
      value={stop}
      onValueChange={(index) => settings.update({ slideshowSeconds: SLIDESHOW_STEPS[index]! })}
      min={0}
      max={SLIDESHOW_STEPS.length - 1}
      class="slider"
    >
      <span class="track"><Slider.Range class="range" /></span>
      <Slider.Thumb
        index={0}
        class="thumb"
        aria-labelledby="settings-slideshow"
        aria-valuetext={t('settings.seconds', { seconds })}
      />
    </Slider.Root>
    <span class="value tabular">{t('settings.seconds', { seconds })}</span>
  </Row>
</Group>

<style>
  :global(.slider) {
    position: relative;
    display: flex;
    align-items: center;
    width: calc(160px * var(--ui-scale));
    height: var(--control-height);
    touch-action: none;
  }

  .track {
    position: relative;
    flex: 1;
    height: calc(4px * var(--ui-scale));
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--fill-pressed);
  }

  :global(.slider .range) {
    position: absolute;
    height: 100%;
    background: var(--accent);
  }

  :global(.slider .thumb) {
    display: block;
    width: calc(16px * var(--ui-scale));
    height: calc(16px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.25);
  }

  .value {
    min-width: calc(40px * var(--ui-scale));
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: right;
  }
</style>
