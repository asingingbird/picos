<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { RadioGroup } from 'bits-ui';
  import { MediaQuery } from 'svelte/reactivity';

  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { CanvasColor, Theme } from '../../lib/ipc/api';
  import {
    ACCENT_COLORS,
    ACCENTS,
    canvasBackground,
    CANVAS_COLORS,
    onAccentColor,
    settings,
    UI_SCALES,
    type ColorScheme,
  } from '../../lib/settings.svelte';
  import { ACTIONS, actionSpec, type ActionId } from '../../lib/shortcuts';
  import { shownButtons, TITLE_BAR_BUTTONS, withButton } from '../../lib/title-bar';
  import Group from './Group.svelte';
  import Row from './Row.svelte';

  const systemDark = new MediaQuery('(prefers-color-scheme: dark)');
  const scheme = $derived<ColorScheme>(
    settings.value.theme === 'system' ? (systemDark.current ? 'dark' : 'light') : settings.value.theme,
  );

  const THEMES: readonly Theme[] = ['system', 'light', 'dark'];
  const themeOptions = $derived(THEMES.map((value) => ({ value, label: t(`settings.theme.${value}`) })));
  const scaleOptions = UI_SCALES.map((scale) => ({ value: String(scale), label: `${Math.round(scale * 100)}%` }));

  /** The canvas swatch: `auto` shows both of its colors. */
  function canvasSwatch(canvas: CanvasColor): string {
    if (canvas !== 'auto') return canvasBackground(canvas, scheme);
    return `linear-gradient(135deg, ${canvasBackground('auto', 'light')} 50%, ${canvasBackground('auto', 'dark')} 50%)`;
  }

  /** The title bar's optional buttons this system offers (Recognize Text is missing on some Macs), and those shown. */
  const offered = (id: ActionId) => ACTIONS.some((action) => action.id === id);
  const barButtons = TITLE_BAR_BUTTONS.filter((button) => offered(button.id));
  const shown = $derived(new Set(shownButtons(settings.value.titleBar, offered).map((button) => button.id)));
</script>

<Group>
  <Row id="settings-theme" label={t('settings.theme')}>
    <SegmentedControl
      value={settings.value.theme}
      options={themeOptions}
      onValueChange={(value) => {
        const theme = THEMES.find((candidate) => candidate === value);
        if (theme) settings.update({ theme });
      }}
      labelledby="settings-theme"
    />
  </Row>

  <Row id="settings-accent" label={t('settings.accent')} detail={t(`settings.accent.${settings.value.accent}`)}>
    <RadioGroup.Root
      value={settings.value.accent}
      onValueChange={(value) => {
        const accent = ACCENTS.find((candidate) => candidate === value);
        if (accent) settings.update({ accent });
      }}
      orientation="horizontal"
      aria-labelledby="settings-accent"
      class="swatches"
    >
      {#each ACCENTS as accent (accent)}
        {@const color = ACCENT_COLORS[accent][scheme]}
        <RadioGroup.Item
          value={accent}
          aria-label={t(`settings.accent.${accent}`)}
          class="accent"
          style="--swatch: {color}; --on-swatch: {onAccentColor(color)}"
        >
          {#snippet children({ checked })}
            {#if checked}<Check size={12} strokeWidth={3} />{/if}
          {/snippet}
        </RadioGroup.Item>
      {/each}
    </RadioGroup.Root>
  </Row>

  <Row id="settings-canvas" label={t('settings.canvas')}>
    <RadioGroup.Root
      value={settings.value.canvas}
      onValueChange={(value) => {
        const canvas = CANVAS_COLORS.find((candidate) => candidate === value);
        if (canvas) settings.update({ canvas });
      }}
      orientation="horizontal"
      aria-labelledby="settings-canvas"
      class="swatches"
    >
      {#each CANVAS_COLORS as canvas (canvas)}
        <RadioGroup.Item value={canvas} class="canvas">
          <span class="canvas-swatch" style="background: {canvasSwatch(canvas)}"></span>
          <span class="canvas-label">{t(`settings.canvas.${canvas}`)}</span>
        </RadioGroup.Item>
      {/each}
    </RadioGroup.Root>
  </Row>

  <Row id="settings-scale" label={t('settings.uiScale')} detail={t('settings.uiScale.detail')}>
    <SegmentedControl
      value={String(settings.value.uiScale)}
      options={scaleOptions}
      onValueChange={(value) => settings.update({ uiScale: Number(value) })}
      labelledby="settings-scale"
    />
  </Row>
</Group>

<Group title={t('settings.titleBar')} footnote={t('settings.titleBar.footnote')}>
  {#each barButtons as button (button.id)}
    <Row id="settings-bar-{button.id}" label={t(actionSpec(button.id).label)}>
      <Switch
        checked={shown.has(button.id)}
        onCheckedChange={(on) => settings.update({ titleBar: withButton(settings.value.titleBar, button.id, on) })}
        labelledby="settings-bar-{button.id}"
      />
    </Row>
  {/each}
</Group>

<style>
  :global(.swatches) {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  /* Accent: a filled circle, ringed and checked when chosen. */
  :global(.swatches .accent) {
    display: grid;
    place-items: center;
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.12);
    border-radius: 50%;
    background: var(--swatch);
    color: var(--on-swatch);
  }

  :global(.swatches .accent[data-state='checked']) {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--swatch);
  }

  :global(.swatches .accent svg) {
    width: calc(12px * var(--ui-scale));
    height: calc(12px * var(--ui-scale));
  }

  /* Canvas: a small tile with its name below. */
  :global(.swatches .canvas) {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-secondary);
  }

  .canvas-swatch {
    width: calc(44px * var(--ui-scale));
    height: calc(30px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    transition: box-shadow var(--duration-fast) var(--ease);
  }

  :global(.swatches .canvas[data-state='checked']) .canvas-swatch {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--accent);
  }

  :global(.swatches .canvas[data-state='checked']) {
    color: var(--text);
  }

  .canvas-label {
    font: var(--text-caption);
    white-space: nowrap;
  }
</style>
