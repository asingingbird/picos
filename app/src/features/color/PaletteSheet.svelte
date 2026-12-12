<script lang="ts">
  import { save } from '@tauri-apps/plugin-dialog';
  import { Tooltip } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import { Copied } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api, type OpenedImage, type PaletteSwatch } from '../../lib/ipc/api';
  import { defaultSavePath, rememberSavePath } from '../../lib/last-dirs';
  import { suggestedPath } from '../edit/export';
  import { paletteText, sharePercent, swatchColor } from './color';

  interface Props {
    open: boolean;
    /** The image as it shows, edits included. */
    image: OpenedImage;
    /**
     * Puts `text` on the clipboard; `message` tells it in a toast, for a
     * swatch, which shows no check. Resolves whether it copied.
     */
    oncopy: (text: string, message?: string) => Promise<boolean>;
    /** The strip was written to `path`. */
    onexported: (path: string) => void;
    onfailed: (error: unknown) => void;
  }

  let { open = $bindable(), image, oncopy, onexported, onfailed }: Props = $props();

  /** The counts the slider offers (`picos_core::color::MIN_SWATCHES`, `MAX_SWATCHES`). */
  const MIN = 5;
  const MAX = 12;

  const uid = $props.id();
  let count = $state(6);
  let swatches = $state<PaletteSwatch[] | null>(null);
  /** Copy All shows the check. */
  const copied = new Copied<'all'>();
  let failed = $state(false);
  let busy = $state(false);
  let body = $state<HTMLElement | null>(null);

  /** Focus starts on the swatches, not the close button, whose tooltip would cover them. */
  function focusBody(event: Event): void {
    event.preventDefault();
    body?.focus();
  }

  // The palette for the count chosen, read again if another image shows behind the sheet. A
  // slower answer for an earlier count is dropped.
  $effect(() => {
    const id = image.id;
    const wanted = count;
    let current = true;
    failed = false;
    api.colorPalette(id, wanted).then(
      (next) => {
        if (current) swatches = next;
      },
      () => {
        if (current) failed = true;
      },
    );
    return () => {
      current = false;
    };
  });

  async function exportStrip(): Promise<void> {
    const colors = swatches;
    if (!colors || colors.length === 0) return;
    const path = await save({
      defaultPath: defaultSavePath(suggestedPath(image.path, 'png', (stem) => t('color.stripName', { stem }))),
      filters: [{ name: 'PNG', extensions: ['png'] }],
    });
    if (!path) return;
    rememberSavePath(path);
    busy = true;
    try {
      await api.colorExportStrip(
        colors.map((swatch) => swatch.rgb),
        path,
      );
      onexported(path);
    } catch (error) {
      onfailed(error);
    } finally {
      busy = false;
    }
  }
</script>

<!-- Extract Palette (DESIGN.md §6.10): the image's main colors by median cut, most-covering first. -->
<Sheet
  bind:open
  title={t('color.paletteTitle')}
  closeLabel={t('color.done')}
  width="calc(560px * var(--ui-scale))"
  onOpenAutoFocus={focusBody}
>
  <div class="body" tabindex="-1" bind:this={body}>
    {#if failed}
      <p class="note">{t('color.paletteFailed')}</p>
    {:else if !swatches}
      <p class="note">{t('color.reading')}</p>
    {:else if swatches.length === 0}
      <p class="note">{t('color.none')}</p>
    {:else}
      <div class="picos-card">
        <div class="share-ribbon" aria-hidden="true">
          {#each swatches as swatch, index (index)}
            <span style:flex={Math.max(swatch.share, 0.02)} style:background-color={swatchColor(swatch.rgb)}></span>
          {/each}
        </div>
        <ul
          class="swatches"
          class:two-row={swatches.length > 6}
          style:--cols={swatches.length > 6 ? Math.ceil(swatches.length / 2) : swatches.length}
          aria-label={t('color.paletteTitle')}
        >
          <!-- Two boxes can average to the same color, so the place is the key. -->
          {#each swatches as swatch, index (index)}
            {@const pct = sharePercent(swatch.share)}
            {@const label = t('color.swatch', { hex: swatch.hex, percent: pct })}
            <li>
              <Tooltip.Root>
                <Tooltip.Trigger
                  aria-label={label}
                  onclick={() => void oncopy(swatch.hex, t('color.copied', { value: swatch.hex }))}
                >
                  {#snippet child({ props })}
                    <button {...props} type="button" class="swatch" style:background-color={swatchColor(swatch.rgb)}
                    ></button>
                  {/snippet}
                </Tooltip.Trigger>
                <TooltipContent text={label} side="bottom" />
              </Tooltip.Root>
              <span class="hex tabular">{swatch.hex}</span>
              <span class="share tabular">{pct}%</span>
            </li>
          {/each}
        </ul>
        {#if swatches.length < count}
          <p class="note">{t('color.fewer')}</p>
        {/if}
      </div>
    {/if}
    <div class="count picos-card">
      <div class="count-row">
        <span class="label" id="{uid}-count">{t('color.count')}</span>
        <Slider
          value={count}
          min={MIN}
          max={MAX}
          onReset={() => (count = 8)}
          onValueChange={(value) => (count = value)}
          labelledby="{uid}-count"
        />
        <SliderValue
          text={String(count)}
          value={count}
          min={MIN}
          max={MAX}
          label={t('color.count')}
          onValueChange={(value) => (count = value)}
        />
      </div>
    </div>
  </div>

  <footer>
    <span class="copy-all">
      <Button
        disabled={!swatches || swatches.length === 0}
        onclick={async () => {
          if (swatches && (await oncopy(paletteText(swatches)))) copied.show('all');
        }}
      >
        <CopyIcon copied={copied.is('all')} size={14} strokeWidth={1.75} />
        {t(copied.is('all') ? 'copy.copied' : 'color.copyAll')}
      </Button>
    </span>
    <Button disabled={busy || !swatches || swatches.length === 0} onclick={() => void exportStrip()}>
      {t('color.exportStrip')}
    </Button>
    <span class="spacer"></span>
    <Button variant="primary" onclick={() => (open = false)}>{t('color.done')}</Button>
  </footer>
</Sheet>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
  }

  /* Focused only so the sheet starts with nothing selected. */
  .body:focus {
    outline: none;
  }

  .share-ribbon {
    display: flex;
    height: calc(10px * var(--ui-scale));
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
  }

  .swatches {
    display: grid;
    grid-template-columns: repeat(var(--cols, 6), minmax(0, 1fr));
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .swatches li {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: 0;
  }

  .swatch {
    width: 100%;
    height: calc(68px * var(--ui-scale));
    margin-bottom: 2px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    transition: transform var(--duration-fast) var(--ease);
  }

  .swatches.two-row .swatch {
    height: calc(52px * var(--ui-scale));
  }

  .swatch:hover {
    transform: translateY(-2px);
  }

  .swatch:focus-visible {
    outline: 2px solid var(--accent-text);
    outline-offset: 2px;
  }

  .hex {
    max-width: 100%;
    overflow: hidden;
    color: var(--text);
    font: var(--text-caption);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .share {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .count {
    padding: var(--space-2) calc(14px * var(--ui-scale));
  }

  .count-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .count-row :global(.picos-slider) {
    --slider-width: 100%;
    flex: 1;
  }

  .label {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    white-space: nowrap;
  }

  /* Keeps Export Strip stationary when "Copy All" flips to the shorter "Copied". */
  .copy-all :global(.button) {
    min-width: calc(104px * var(--ui-scale));
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .spacer {
    flex: 1;
  }
</style>
