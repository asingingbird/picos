<script lang="ts">
  import { ArrowLeft, Italic, LayoutGrid } from '@lucide/svelte';
  import { RadioGroup } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import ColorChoice from '../../lib/design/ColorChoice.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Select from '../../lib/design/Select.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { fontCatalog } from './fonts.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api } from '../../lib/ipc/api';
  import { defaultOpenDir, rememberOpenPath } from '../../lib/last-dirs';
  import { showToast } from '../../lib/toast.svelte';
  import { fileName } from './export';
  import {
    BLACK,
    BLUE,
    defaultSettings,
    formatSetting,
    GRAY,
    MAX_TEXT,
    RANGES,
    RED,
    WHITE,
    type PickerPosition,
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
  const SPOTS: readonly PickerPosition[] = ['topLeft', 'topRight', 'center', 'bottomLeft', 'bottomRight'];
  const swatches = $derived([
    { value: WHITE, label: t('watermark.white') },
    { value: BLACK, label: t('watermark.black') },
    { value: GRAY, label: t('watermark.gray') },
    { value: RED, label: t('watermark.red') },
    { value: BLUE, label: t('watermark.blue') },
  ]);

  const settings = $derived(tool.settings);
  const contents = $derived([
    { value: 'text', label: t('watermark.text') },
    { value: 'image', label: t('watermark.image') },
  ]);
  const weights = $derived([
    { value: 'regular', label: t('watermark.regular') },
    { value: 'bold', label: t('watermark.bold') },
  ]);
  $effect(() => {
    if (settings.content === 'text') fontCatalog.ensure();
  });

  const fontOptions = $derived(fontCatalog.families.map((family) => ({ value: family, label: family })));

  /** The settings the chosen position has sliders for, after size: a centered or dragged mark has none. */
  const placementSettings = $derived<readonly Setting[]>(
    settings.position === 'tiled'
      ? ['angle', 'spacing']
      : settings.position === 'center' || settings.position === 'free'
        ? []
        : ['margin'],
  );

  function onsubmit(event: SubmitEvent): void {
    event.preventDefault();
    onapply();
  }

  const VIDEO_EXTENSIONS = new Set(['mp4', 'm4v', 'mov', 'webm']);

  /** Picks the image of an image mark through the open dialog; Rust reads it once and keeps it. */
  async function chooseImage(): Promise<void> {
    const extensions = (await api.supportedExtensions()).filter((ext) => !VIDEO_EXTENSIONS.has(ext));
    const [path] = await api.dialogOpenFiles({
      multiple: false,
      defaultPath: defaultOpenDir(),
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    if (!path) return;
    rememberOpenPath(path);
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
  {@const { min, max, step } = RANGES[setting]}
  {@const name = t(`watermark.${setting}`)}
  <!-- Shown as a percent of the image for size, margin, and spacing, which are thousandths. -->
  {@const shown = setting === 'opacity' || setting === 'angle' ? 1 : 0.1}
  <div class="setting">
    <div class="row">
      <span id="{uid}-{setting}" class="name">{name}</span>
      <span class="value tabular">
        <SliderValue
          text={formatSetting(setting, value, t)}
          value={value * shown}
          min={min * shown}
          max={max * shown}
          step={step * shown}
          label={name}
          onValueChange={(typed) => tool.set({ [setting]: Math.round(typed / shown) } as Partial<WatermarkSettings>)}
        />
      </span>
    </div>
    <div class="slider">
      <Slider
        {value}
        min={RANGES[setting].min}
        max={RANGES[setting].max}
        step={RANGES[setting].step}
        centerZero={setting === 'angle'}
        onReset={() => tool.set({ [setting]: defaultSettings()[setting] } as Partial<WatermarkSettings>)}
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
    <div class="crumb">
      <button type="button" class="crumb-back" aria-label={t('edit.cancel')} onclick={oncancel}>
        <ArrowLeft size={15} strokeWidth={1.5} />
      </button>
      <h2 id={titleId}>{t('watermark.title')}</h2>
    </div>
    <SegmentedControl
      value={settings.content}
      options={contents}
      onValueChange={(value) => tool.set({ content: value as 'text' | 'image' })}
      labelledby={titleId}
    />
  </header>

  <div class="panel-body">
    <section class="picos-card" aria-labelledby="{uid}-mark">
      <h3 id="{uid}-mark" class="picos-section-title">{t('watermark.mark')}</h3>

      {#if settings.content === 'text'}
        <input
          class="picos-input"
          type="text"
          value={settings.text}
          maxlength={MAX_TEXT}
          spellcheck="false"
          aria-label={t('watermark.textField')}
          oninput={(event) => tool.set({ text: event.currentTarget.value })}
        />
        <div class="row color-row">
          <span id="{uid}-color" class="name">{t('watermark.color')}</span>
          <ColorChoice value={settings.color} presets={swatches} labelledby="{uid}-color" onchange={(color) => tool.set({ color })} />
        </div>
        <div class="font-row">
          <span id="{uid}-font" class="name">{t('text.font')}</span>
          <div class="font-select">
            <Select
              value={settings.font}
              options={fontOptions}
              onValueChange={(font) => tool.set({ font })}
              labelledby="{uid}-font"
            />
          </div>
        </div>
        <div class="row">
          <span id="{uid}-weight" class="name">{t('watermark.weight')}</span>
          <div class="style-pair">
            <SegmentedControl
              value={settings.weight}
              options={weights}
              onValueChange={(value) => tool.set({ weight: value as 'regular' | 'bold' })}
              labelledby="{uid}-weight"
            />
            <IconButton
              label={t('text.italic')}
              pressed={settings.italic}
              onclick={() => tool.set({ italic: !settings.italic })}
            >
              <Italic {...icon} />
            </IconButton>
          </div>
        </div>
        <div class="row">
          <span id="{uid}-shadow" class="name">{t('watermark.shadow')}</span>
          <Switch checked={settings.shadow} onCheckedChange={(shadow) => tool.set({ shadow })} labelledby="{uid}-shadow" />
        </div>
      {:else}
        <div class="row">
          <span class="name file" class:missing={!settings.image}>{settings.image?.name ?? t('watermark.noImage')}</span>
          <Button size="sm" onclick={() => void chooseImage()}>{t('watermark.chooseImage')}</Button>
        </div>
      {/if}

      {@render slider('opacity')}

      {#if tool.problem}
        <p class="note">{t(tool.problem === 'emptyText' ? 'watermark.emptyText' : 'watermark.imageHint')}</p>
      {/if}
    </section>

    <section class="picos-card" aria-labelledby="{uid}-position">
      <div class="row">
        <h3 id="{uid}-position" class="picos-section-title">{t('watermark.position')}</h3>
        <span class="picos-pill-badge accent">{t(`watermark.position.${settings.position}`)}</span>
      </div>
      <!-- After a drag no spot is current for a single mark; choosing a spot, or Tiled again, undoes it. -->
      <RadioGroup.Root
        value={settings.position}
        onValueChange={(value) => tool.place(value as PickerPosition)}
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
        <!-- Tiled is still current after its pattern is dragged, so a click on it centers the pattern again. -->
        <RadioGroup.Item value="tiled" class="tiled" onclick={() => tool.place('tiled')}>
          <LayoutGrid {...icon} />
          <span>{t('watermark.position.tiled')}</span>
        </RadioGroup.Item>
      </RadioGroup.Root>

      {@render slider('size')}
      {#each placementSettings as setting (setting)}
        {@render slider(setting)}
      {/each}
    </section>
  </div>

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

  .setting {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .name {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .font-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .font-select {
    flex: 1;
    min-width: 0;
    max-width: calc(172px * var(--ui-scale));
  }

  .style-pair {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--ui-scale));
  }

  /* Tighter gap so all 5 presets + color wheel stay on one clean row. */
  .color-row :global(.choice),
  .color-row :global(.picos-color-presets) {
    gap: calc(6px * var(--ui-scale));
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

  .form :global(.positions) {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: stretch;
    gap: var(--space-2);
  }

  /* A small picture of the image: three rows of three cells, spots in five. */
  .frame {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    grid-template-rows: repeat(3, 1fr);
    height: calc(68px * var(--ui-scale));
    padding: calc(4px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
  }

  .form :global(.spot) {
    display: grid;
    place-items: center;
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    margin: auto;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .form :global(.spot:hover) {
    background: var(--fill-hover);
  }

  .form :global(.spot[data-state='checked']) {
    background: var(--accent-soft);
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
    width: calc(7px * var(--ui-scale));
    height: calc(7px * var(--ui-scale));
    border-radius: 50%;
    background: var(--text-tertiary);
    transition:
      background-color var(--duration-fast) var(--ease),
      transform var(--duration-fast) var(--ease);
  }

  .form :global(.spot[data-state='checked'] .dot) {
    background: var(--accent);
    transform: scale(1.15);
  }

  .form :global(.tiled) {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-width: calc(68px * var(--ui-scale));
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text-secondary);
    font: var(--text-caption);
    font-weight: 500;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .form :global(.tiled:hover:not([data-state='checked'])) {
    border-color: var(--border-strong);
    background: var(--fill-hover);
    color: var(--text);
  }

  .form :global(.tiled[data-state='checked']) {
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }
</style>
