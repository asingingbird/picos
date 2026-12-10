<script lang="ts">
  import { Check, LayoutGrid } from '@lucide/svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { RadioGroup } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api } from '../../lib/ipc/api';
  import { onAccentColor } from '../../lib/settings.svelte';
  import { showToast } from '../../lib/toast.svelte';
  import { fileName } from './export';
  import {
    BLACK,
    formatSetting,
    MAX_TEXT,
    RANGES,
    WHITE,
    type Position,
    type Setting,
    type WatermarkSettings,
  } from './watermark';
  import type { WatermarkTool } from './watermark-tool.svelte';

  interface Props {
    tool: WatermarkTool;
    /** The ID the panel's title gets, which names the panel. */
    titleId: string;
    onapply: () => void;
    oncancel: () => void;
  }

  let { tool, titleId, onapply, oncancel }: Props = $props();

  const uid = $props.id();
  const icon = { size: 16, strokeWidth: 1.5 };
  /** The spots of the position picker, laid out as the image's corners and center. */
  const SPOTS: readonly Position[] = ['topLeft', 'topRight', 'center', 'bottomLeft', 'bottomRight'];
  const SWATCHES = [
    { color: WHITE, label: 'watermark.white' },
    { color: BLACK, label: 'watermark.black' },
  ] as const;

  const settings = $derived(tool.settings);
  const contents = $derived([
    { value: 'text', label: t('watermark.text') },
    { value: 'image', label: t('watermark.image') },
  ]);
  const weights = $derived([
    { value: 'regular', label: t('watermark.regular') },
    { value: 'bold', label: t('watermark.bold') },
  ]);
  const custom = $derived(settings.color !== WHITE && settings.color !== BLACK);
  /** The settings the chosen position has sliders for, after size. */
  const placementSettings = $derived<readonly Setting[]>(
    settings.position === 'tiled' ? ['angle', 'spacing'] : settings.position === 'center' ? [] : ['margin'],
  );

  function onsubmit(event: SubmitEvent): void {
    event.preventDefault();
    onapply();
  }

  /** Picks the image of an image mark through the open dialog; Rust reads it once and keeps it. */
  async function chooseImage(): Promise<void> {
    const extensions = await api.supportedExtensions();
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    if (typeof path !== 'string') return;
    try {
      const image = await api.watermarkImage(path);
      void tool.set({ content: 'image', image });
    } catch {
      showToast(t('watermark.imageFailed', { name: fileName(path) }));
    }
  }
</script>

{#snippet slider(setting: Setting)}
  {@const value = settings[setting]}
  <div class="setting">
    <div class="row">
      <span id="{uid}-{setting}" class="name">{t(`watermark.${setting}`)}</span>
      <span class="value tabular">{formatSetting(setting, value, t)}</span>
    </div>
    <div class="slider">
      <Slider
        {value}
        min={RANGES[setting].min}
        max={RANGES[setting].max}
        step={RANGES[setting].step}
        onValueChange={(next) => tool.set({ [setting]: next } as Partial<WatermarkSettings>)}
        labelledby="{uid}-{setting}"
        valuetext={formatSetting(setting, value, t)}
      />
    </div>
  </div>
{/snippet}

<!-- The edit panel while the watermark tool is open (DESIGN.md §6.10); the viewer shows its preview.
     A form, so Enter in the text field applies. -->
<form class="form" {onsubmit}>
  <header>
    <h2 id={titleId}>{t('watermark.title')}</h2>
  </header>

  <section aria-labelledby="{uid}-mark">
    <div class="row">
      <h3 id="{uid}-mark">{t('watermark.mark')}</h3>
      <SegmentedControl
        value={settings.content}
        options={contents}
        onValueChange={(value) => tool.set({ content: value as 'text' | 'image' })}
        labelledby="{uid}-mark"
      />
    </div>

    {#if settings.content === 'text'}
      <input
        class="text option"
        type="text"
        value={settings.text}
        maxlength={MAX_TEXT}
        spellcheck="false"
        aria-label={t('watermark.textField')}
        oninput={(event) => tool.set({ text: event.currentTarget.value })}
      />
      <div class="row option">
        <span id="{uid}-weight" class="name">{t('watermark.weight')}</span>
        <SegmentedControl
          value={settings.weight}
          options={weights}
          onValueChange={(value) => tool.set({ weight: value as 'regular' | 'bold' })}
          labelledby="{uid}-weight"
        />
      </div>
      <div class="row option">
        <span id="{uid}-color" class="name">{t('watermark.color')}</span>
        <div class="colors">
          <RadioGroup.Root
            value={custom ? '' : settings.color}
            onValueChange={(color) => tool.set({ color })}
            orientation="horizontal"
            aria-labelledby="{uid}-color"
            class="swatches"
          >
            {#each SWATCHES as swatch (swatch.color)}
              <RadioGroup.Item
                value={swatch.color}
                aria-label={t(swatch.label)}
                class="swatch"
                style="--swatch: {swatch.color}; --on-swatch: {onAccentColor(swatch.color)}"
              >
                {#snippet children({ checked })}
                  {#if checked}<Check size={12} strokeWidth={3} />{/if}
                {/snippet}
              </RadioGroup.Item>
            {/each}
          </RadioGroup.Root>
          <!-- Any other color, picked with the system's color picker. -->
          <input
            type="color"
            class="swatch custom"
            class:checked={custom}
            value={custom ? settings.color : '#ff3b30'}
            aria-label={t('watermark.custom')}
            oninput={(event) => tool.set({ color: event.currentTarget.value })}
          />
        </div>
      </div>
      <div class="row option">
        <span id="{uid}-shadow" class="name">{t('watermark.shadow')}</span>
        <Switch checked={settings.shadow} onCheckedChange={(shadow) => tool.set({ shadow })} labelledby="{uid}-shadow" />
      </div>
    {:else}
      <div class="row option">
        <span class="name file" class:missing={!settings.image}>{settings.image?.name ?? t('watermark.noImage')}</span>
        <Button onclick={() => void chooseImage()}>{t('watermark.chooseImage')}</Button>
      </div>
    {/if}

    <div class="option">{@render slider('opacity')}</div>

    {#if tool.problem}
      <p class="note">{t(tool.problem === 'emptyText' ? 'watermark.emptyText' : 'watermark.imageHint')}</p>
    {/if}
  </section>

  <section aria-labelledby="{uid}-position">
    <div class="row">
      <h3 id="{uid}-position">{t('watermark.position')}</h3>
      <span class="value">{t(`watermark.position.${settings.position}`)}</span>
    </div>
    <RadioGroup.Root
      value={settings.position}
      onValueChange={(value) => tool.set({ position: value as Position })}
      aria-labelledby="{uid}-position"
      class="positions"
    >
      <!-- The image, with a spot at each corner and at its center. -->
      <div class="frame">
        {#each SPOTS as spot (spot)}
          <RadioGroup.Item value={spot} aria-label={t(`watermark.position.${spot}`)} class="spot {spot}">
            <span class="dot"></span>
          </RadioGroup.Item>
        {/each}
      </div>
      <RadioGroup.Item value="tiled" class="tiled">
        <LayoutGrid {...icon} />
        {t('watermark.position.tiled')}
      </RadioGroup.Item>
    </RadioGroup.Root>

    <div class="option">{@render slider('size')}</div>
    {#each placementSettings as setting (setting)}
      {@render slider(setting)}
    {/each}
  </section>

  <footer>
    <span class="spacer"></span>
    <Button onclick={oncancel}>{t('edit.cancel')}</Button>
    <Button type="submit" variant="primary" disabled={tool.op === null}>{t('edit.apply')}</Button>
  </footer>
</form>

<style>
  .form {
    display: contents;
  }

  .option {
    margin-top: var(--space-3);
  }

  .setting + .setting {
    margin-top: var(--space-3);
  }

  .name {
    color: var(--text);
    font: var(--text-body);
  }

  .value {
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .missing {
    color: var(--text-secondary);
  }

  .slider {
    --slider-width: 100%;
    display: flex;
  }

  .text {
    box-sizing: border-box;
    width: 100%;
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

  .colors {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .form :global(.swatches) {
    display: flex;
    gap: var(--space-2);
  }

  /* Filled circles, ringed when chosen, as the annotate tool's colors are. */
  .form :global(.swatch) {
    display: grid;
    place-items: center;
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 50%;
    background: var(--swatch);
    color: var(--on-swatch);
  }

  .form :global(.swatch[data-state='checked']),
  .custom.checked {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--accent);
  }

  .form :global(.swatch svg) {
    width: calc(12px * var(--ui-scale));
    height: calc(12px * var(--ui-scale));
  }

  .custom {
    appearance: none;
    overflow: hidden;
    cursor: pointer;
  }

  .custom::-webkit-color-swatch-wrapper {
    padding: 0;
  }

  .custom::-webkit-color-swatch {
    border: 0;
    border-radius: 50%;
  }

  .form :global(.positions) {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  /* A small picture of the image: three rows of three cells, spots in five. */
  .frame {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    grid-template-rows: repeat(3, 1fr);
    width: calc(96px * var(--ui-scale));
    height: calc(66px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--fill-hover);
  }

  .form :global(.spot) {
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
  }

  .form :global(.spot:hover) {
    background: var(--fill-hover);
  }

  .form :global(.spot.topLeft) {
    grid-area: 1 / 1;
  }

  .form :global(.spot.topRight) {
    grid-area: 1 / 3;
  }

  .form :global(.spot.center) {
    grid-area: 2 / 2;
  }

  .form :global(.spot.bottomLeft) {
    grid-area: 3 / 1;
  }

  .form :global(.spot.bottomRight) {
    grid-area: 3 / 3;
  }

  .dot {
    width: calc(8px * var(--ui-scale));
    height: calc(8px * var(--ui-scale));
    border: 1px solid var(--text-secondary);
    border-radius: 50%;
  }

  .form :global(.spot[data-state='checked'] .dot) {
    border-color: var(--accent);
    background: var(--accent);
  }

  .form :global(.tiled) {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: var(--text-body);
  }

  .form :global(.tiled:hover:not([data-state='checked'])) {
    background: var(--fill-hover);
  }

  .form :global(.tiled[data-state='checked']) {
    border-color: var(--accent-text);
    color: var(--accent-text);
  }
</style>
