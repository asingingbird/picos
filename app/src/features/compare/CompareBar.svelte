<script lang="ts">
  import { ArrowLeftRight, Check, ChevronDown, FolderOpen } from '@lucide/svelte';
  import { DropdownMenu, Tooltip } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import SegmentedControl from '../../lib/design/SegmentedControl.svelte';
  import Slider from '../../lib/design/Slider.svelte';
  import SliderValue from '../../lib/design/SliderValue.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { FolderEntry, OpenedImage } from '../../lib/ipc/api';
  import { thumbUrl } from '../../lib/ipc/protocol';
  import type { CompareLayout } from './compare';

  interface Props {
    layout: CompareLayout;
    /** The image at the left, or under the other. */
    first: OpenedImage;
    /** The image at the right, or over the first; the picker replaces it. */
    second: OpenedImage;
    /** The open folder's images, which the picker offers. */
    entries: readonly FolderEntry[];
    /** The onion skin's opacity of the second image, 0–100. */
    opacity: number;
    onlayout: (layout: CompareLayout) => void;
    onopacity: (opacity: number) => void;
    onswap: () => void;
    onpick: (path: string) => void;
    onpickfile: () => void;
    ondone: () => void;
  }

  let { layout, first, second, entries, opacity, onlayout, onopacity, onswap, onpick, onpickfile, ondone }: Props =
    $props();

  const uid = $props.id();
  const layouts = $derived(
    (['sideBySide', 'swipe', 'onion'] as const).map((value) => ({ value, label: t(`compare.${value}`) })),
  );
  /** The folder's images other than the first, which comparing with itself would not show anything. */
  const choices = $derived(entries.filter((entry) => entry.path !== first.path));

  const VIRTUAL_PICKER_MIN = 60;
  let pickerOpen = $state(false);
  let pickerListEl = $state<HTMLDivElement | null>(null);
  let pickerScrollTop = $state(0);
  let pickerHeight = $state(320);

  $effect(() => {
    if (!pickerOpen) {
      pickerScrollTop = 0;
      return;
    }
    const el = pickerListEl;
    if (!el) return;
    const measure = () => {
      if (el.clientHeight > 0) pickerHeight = el.clientHeight;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  });

  const choiceWindow = $derived.by(() => {
    if (choices.length <= VIRTUAL_PICKER_MIN) {
      return { items: choices, topPad: 0, bottomPad: 0 };
    }
    const rowHeight = 32;
    const overscan = 10;
    const start = Math.max(0, Math.floor(pickerScrollTop / rowHeight) - overscan);
    const end = Math.min(choices.length, Math.ceil((pickerScrollTop + pickerHeight) / rowHeight) + overscan);
    return {
      items: choices.slice(start, end),
      topPad: start * rowHeight,
      bottomPad: Math.max(0, (choices.length - end) * rowHeight),
    };
  });
</script>

<!-- Compare mode's controls (DESIGN.md §6.10, "Compare"), floating over the images like the HUD. -->
<div class="bar" role="toolbar" tabindex="-1" aria-label={t('compare.title')}>
  <div class="row">
    <span id="{uid}-layout" hidden>{t('compare.layout')}</span>
    <SegmentedControl
      value={layout}
      options={layouts}
      onValueChange={(value) => onlayout(value as CompareLayout)}
      labelledby="{uid}-layout"
    />
    <span class="separator"></span>
    <div class="pair">
      <span class="picos-pill-badge accent">A</span>
      <span class="name">{first.name}</span>
      <IconButton label={t('compare.swap')} onclick={onswap}>
        <ArrowLeftRight size={15} strokeWidth={1.5} />
      </IconButton>
      <span class="picos-pill-badge">B</span>
      <DropdownMenu.Root bind:open={pickerOpen}>
        <Tooltip.Root>
          <Tooltip.Trigger>
            {#snippet child({ props: tooltipProps })}
              <DropdownMenu.Trigger {...tooltipProps}>
                {#snippet child({ props })}
                  <button {...props} type="button" class="name picker">
                    <span>{second.name}</span>
                    <ChevronDown size={14} strokeWidth={1.5} />
                  </button>
                {/snippet}
              </DropdownMenu.Trigger>
            {/snippet}
          </Tooltip.Trigger>
          <TooltipContent text={t('compare.choose')} />
        </Tooltip.Root>
      <DropdownMenu.Portal>
        <DropdownMenu.Content class="compare-picker" align="center" sideOffset={6}>
          {#if choices.length > 0}
            <div
              bind:this={pickerListEl}
              class="compare-list"
              onscroll={(event) => (pickerScrollTop = event.currentTarget.scrollTop)}
            >
              <DropdownMenu.RadioGroup value={second.path} onValueChange={onpick}>
                {#if choiceWindow.topPad > 0}
                  <div aria-hidden="true" style:height="{choiceWindow.topPad}px"></div>
                {/if}
                {#each choiceWindow.items as entry (entry.path)}
                  <DropdownMenu.RadioItem value={entry.path} class="compare-choice">
                    {#snippet children({ checked })}
                      <img src={thumbUrl(entry.thumb)} alt="" loading="lazy" draggable="false" />
                      <span class="choice-name">{entry.name}</span>
                      <span class="check">{#if checked}<Check size={14} strokeWidth={1.5} />{/if}</span>
                    {/snippet}
                  </DropdownMenu.RadioItem>
                {/each}
                {#if choiceWindow.bottomPad > 0}
                  <div aria-hidden="true" style:height="{choiceWindow.bottomPad}px"></div>
                {/if}
              </DropdownMenu.RadioGroup>
            </div>
            <DropdownMenu.Separator class="compare-separator" />
          {/if}
          <DropdownMenu.Item class="compare-choice" onSelect={onpickfile}>
            <span class="file-icon"><FolderOpen size={16} strokeWidth={1.5} /></span>
            <span class="choice-name">{t('compare.chooseFile')}</span>
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
    <span class="separator"></span>
    <Button variant="primary" size="sm" onclick={ondone}>{t('compare.done')}</Button>
  </div>
  {#if layout === 'onion'}
    <div class="row opacity">
      <span id="{uid}-opacity">{t('compare.opacity')}</span>
      <Slider
        value={opacity}
        min={0}
        max={100}
        onReset={() => onopacity(50)}
        onValueChange={onopacity}
        labelledby="{uid}-opacity"
        valuetext="{opacity}%"
      />
      <span class="value tabular">
        <SliderValue
          text="{opacity}%"
          value={opacity}
          min={0}
          max={100}
          label={t('compare.opacity')}
          onValueChange={onopacity}
        />
      </span>
    </div>
  {/if}
</div>

<style>
  .bar {
    position: absolute;
    top: var(--space-3);
    left: 50%;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    width: max-content;
    max-width: calc(100% - var(--space-4));
    padding: calc(5px * var(--ui-scale)) var(--space-2);
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--ui-scale));
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
  }

  .bar:focus {
    outline: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: calc(6px * var(--ui-scale)) var(--space-2);
  }

  .pair {
    display: inline-flex;
    align-items: center;
    gap: calc(5px * var(--ui-scale));
    min-width: 0;
  }

  .separator {
    width: 1px;
    height: 16px;
    background: var(--border);
  }

  @media (max-width: 680px) {
    .separator {
      display: none;
    }
  }

  .name {
    max-width: calc(104px * var(--ui-scale));
    overflow: hidden;
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .picker {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .picker span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .picker :global(svg) {
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .picker:hover,
  .picker[data-state='open'] {
    background: var(--fill-hover);
  }

  .opacity {
    padding: var(--space-1) var(--space-2) 2px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .value {
    min-width: 4ch;
    color: var(--text);
    text-align: right;
  }

  :global(.compare-picker) {
    z-index: 90;
    width: calc(280px * var(--ui-scale));
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    outline: none;
  }

  :global(.compare-list) {
    max-height: min(calc(320px * var(--ui-scale)), 54vh);
    overflow-y: auto;
    scrollbar-gutter: stable;
    scrollbar-width: thin;
  }

  :global(.compare-choice) {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: calc(var(--control-height) + var(--space-1));
    padding: 2px var(--space-2);
    border-radius: calc(var(--radius-control) - 2px);
    color: var(--text);
    font: var(--text-body);
    outline: none;
  }

  :global(.compare-choice[data-highlighted]) {
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  :global(.compare-choice img) {
    width: calc(32px * var(--ui-scale));
    height: calc(24px * var(--ui-scale));
    flex-shrink: 0;
    object-fit: cover;
    border-radius: calc(var(--radius-control) / 2);
  }

  :global(.compare-choice .file-icon) {
    display: grid;
    place-items: center;
    width: calc(32px * var(--ui-scale));
    flex-shrink: 0;
  }

  :global(.compare-choice .choice-name) {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.compare-choice .check) {
    display: grid;
    place-items: center;
    width: 14px;
    flex-shrink: 0;
  }

  :global(.compare-separator) {
    height: 1px;
    margin: var(--space-1) var(--space-2);
    background: var(--border);
  }
</style>
