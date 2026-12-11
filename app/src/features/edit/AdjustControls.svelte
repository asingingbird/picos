<script lang="ts">
  import { RotateCcw } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { formatSetting, LIMITS, SETTINGS } from './adjust';
  import type { AdjustTool } from './adjust-tool.svelte';

  interface Props {
    tool: AdjustTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, onapply, oncancel }: Props = $props();

  const uid = $props.id();
</script>

<!-- The edit panel while the adjust tool is open (DESIGN.md §6.10); the viewer shows its preview. -->
<header>
  <h2 id={titleId}>{t('adjust.title')}</h2>
</header>

<section>
  {#each SETTINGS as setting (setting)}
    {@const value = tool.settings[setting]}
    {@const name = t(`adjust.${setting}`)}
    <!-- Exposure shows in stops, hundredths of the stored value. -->
    {@const shown = setting === 'exposure' ? 0.01 : 1}
    <div class="setting">
      <div class="row">
        <span id="{uid}-{setting}" class="name">{name}</span>
        <span class="end">
          <span class="value tabular">
            <SliderValue
              text={formatSetting(setting, value)}
              value={value * shown}
              min={-LIMITS[setting] * shown}
              max={LIMITS[setting] * shown}
              step={shown}
              label={name}
              onValueChange={(typed) => tool.set(setting, Math.round(typed / shown))}
            />
          </span>
          <!-- Hidden, not removed, so the value keeps its place. -->
          <span class="reset" class:hidden={value === 0}>
            <IconButton label={t('adjust.reset', { setting: name })} tooltipSide="left" onclick={() => tool.reset(setting)}>
              <RotateCcw size={16} strokeWidth={1.5} />
            </IconButton>
          </span>
        </span>
      </div>
      <!-- Double-clicking a slider puts it back at 0; the button above does it from the keyboard. -->
      <div class="slider" role="presentation" ondblclick={() => tool.reset(setting)}>
        <Slider
          {value}
          min={-LIMITS[setting]}
          max={LIMITS[setting]}
          onValueChange={(next) => tool.set(setting, next)}
          labelledby="{uid}-{setting}"
          valuetext={formatSetting(setting, value)}
        />
      </div>
    </div>
  {/each}
  <p class="note">{t('adjust.hint')}</p>
</section>

<footer>
  <Button disabled={tool.op === null} onclick={() => tool.resetAll()}>{t('adjust.resetAll')}</Button>
  <span class="spacer"></span>
  <Button onclick={oncancel}>{t('edit.cancel')}</Button>
  <Button variant="primary" onclick={onapply}>{t('edit.apply')}</Button>
</footer>

<style>
  .setting + .setting {
    margin-top: var(--space-3);
  }

  .name {
    color: var(--text);
    font: var(--text-body);
  }

  .end {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .value {
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .hidden {
    visibility: hidden;
  }

  .slider {
    --slider-width: 100%;
    display: flex;
  }
</style>
