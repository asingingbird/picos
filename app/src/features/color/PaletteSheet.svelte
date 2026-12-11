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
      defaultPath: suggestedPath(image.path, 'png', (stem) => t('color.stripName', { stem })),
      filters: [{ name: 'PNG', extensions: ['png'] }],
    });
    if (!path) return;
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
      <ul class="swatches" aria-label={t('color.paletteTitle')}>
        <!-- Two boxes can average to the same color, so the place is the key. -->
        {#each swatches as swatch, index (index)}
          {@const label = t('color.swatch', { hex: swatch.hex, percent: sharePercent(swatch.share) })}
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
          </li>
        {/each}
      </ul>
      {#if swatches.length < count}
        <p class="note">{t('color.fewer')}</p>
      {/if}
    {/if}
    <div class="count">
      <span class="label" id="{uid}-count">{t('color.count')}</span>
      <Slider value={count} min={MIN} max={MAX} onValueChange={(value) => (count = value)} labelledby="{uid}-count" />
      <span class="value tabular">
        <SliderValue
          text={String(count)}
          value={count}
          min={MIN}
          max={MAX}
          label={t('color.count')}
          onValueChange={(value) => (count = value)}
        />
      </span>
    </div>
  </div>

  <footer>
    <Button
      disabled={!swatches || swatches.length === 0}
      onclick={async () => {
        if (swatches && (await oncopy(paletteText(swatches)))) copied.show('all');
      }}
    >
      <CopyIcon copied={copied.is('all')} size={14} strokeWidth={1.75} />
      {t(copied.is('all') ? 'copy.copied' : 'color.copyAll')}
    </Button>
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
    gap: var(--space-4);
    padding: 0 var(--space-5) var(--space-4);
  }

  /* Focused only so the sheet starts with nothing selected. */
  .body:focus {
    outline: none;
  }

  .swatches {
    display: flex;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .swatches li {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }

  .swatch {
    width: 100%;
    height: calc(72px * var(--ui-scale));
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    transition: transform var(--duration-fast) var(--ease);
  }

  .swatch:hover {
    transform: translateY(-2px);
  }

  .swatch:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .hex {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .count {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .label {
    color: var(--text);
    font: var(--text-body);
  }

  .value {
    min-width: 2ch;
    color: var(--text-secondary);
    font: var(--text-body);
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--border);
  }

  .spacer {
    flex: 1;
  }
</style>
