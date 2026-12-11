<script lang="ts">
  import { tick } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import type { FolderEntry } from '../../lib/ipc/api';
  import { reducedMotion } from '../../lib/motion';
  import FilmstripCell from './FilmstripCell.svelte';
  import {
    cellLeft,
    centerScroll,
    contentWidth,
    visibleRange,
    wheelToHorizontal,
    type StripLayout,
  } from './strip';

  interface Props {
    entries: FolderEntry[];
    /** The current image's entry; -1 when it is not in `entries`. */
    index: number;
    onselect: (index: number) => void;
  }

  let { entries, index, onselect }: Props = $props();

  /** Scrolling is over once no scroll event has come for this long. */
  const SCROLL_IDLE_MS = 120;

  const uid = $props.id();
  let strip: HTMLDivElement;
  let track: HTMLDivElement;
  let layout = $state<StripLayout | null>(null);
  let scrollLeft = $state(0);
  let scrolling = $state(false);
  let idleTimer: ReturnType<typeof setTimeout> | undefined;
  /** What the strip was last scrolled to show, to tell a step from a fresh start. */
  let placed: { entries: FolderEntry[]; layout: StripLayout } | null = null;

  const selected = $derived(index >= 0 && index < entries.length ? index : -1);
  const range = $derived(
    layout ? visibleRange(scrollLeft, entries.length, layout) : { start: 0, end: 0 },
  );
  /** Mounted cells; the selected one stays mounted so `aria-activedescendant` always resolves. */
  const cells = $derived.by(() => {
    const shown: { index: number; entry: FolderEntry }[] = [];
    for (let cell = range.start; cell < range.end; cell++) {
      shown.push({ index: cell, entry: entries[cell]! });
    }
    if (selected >= 0 && (selected < range.start || selected >= range.end)) {
      shown.push({ index: selected, entry: entries[selected]! });
    }
    return shown;
  });

  /**
   * Reads the sizes back from the element: the strip's height and the
   * spacing tokens the track carries follow the UI scale.
   */
  function measure(): void {
    const style = getComputedStyle(track);
    const padding = parseFloat(style.paddingTop);
    const gap = parseFloat(style.columnGap);
    const next: StripLayout = {
      width: strip.clientWidth,
      cell: Math.max(0, strip.clientHeight - 2 * padding),
      gap,
      padding,
    };
    if (
      layout?.width !== next.width ||
      layout.cell !== next.cell ||
      layout.gap !== next.gap ||
      layout.padding !== next.padding
    ) {
      layout = next;
    }
  }

  $effect(() => {
    const observer = new ResizeObserver(measure);
    observer.observe(strip);
    return () => observer.disconnect();
  });

  // Registered by hand because it must not be passive: a vertical wheel
  // scrolls the strip sideways instead of doing nothing.
  $effect(() => {
    const onwheel = (event: WheelEvent) => {
      if (!layout || event.ctrlKey) return;
      const delta = wheelToHorizontal(event.deltaX, event.deltaY, event.deltaMode, layout);
      if (delta === 0) return;
      event.preventDefault();
      strip.scrollLeft += delta;
    };
    strip.addEventListener('wheel', onwheel, { passive: false });
    return () => strip.removeEventListener('wheel', onwheel);
  });

  $effect(() => () => clearTimeout(idleTimer));

  // Keeps the selected cell centered. Stepping through the same folder
  // glides; the first show, a new folder, a resize, a jump of more than two
  // strip widths (which would mount every cell on the way), and the OS's
  // reduce-motion setting move at once. An instant move sets `scrollLeft`
  // before the DOM updates, so only the cells at the new place mount and
  // request thumbnails, never the ones at the old place.
  $effect.pre(() => {
    if (!layout || selected < 0) return;
    const left = centerScroll(selected, entries.length, layout);
    const smooth =
      placed?.entries === entries &&
      placed.layout === layout &&
      Math.abs(left - strip.scrollLeft) <= 2 * layout.width &&
      !reducedMotion();
    placed = { entries, layout };
    if (!smooth) scrollLeft = left;
    // The track has its new width once the DOM has updated.
    void tick().then(() => strip?.scrollTo({ left, behavior: smooth ? 'smooth' : 'auto' }));
  });

  function onscroll(): void {
    scrollLeft = strip.scrollLeft;
    scrolling = true;
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => (scrolling = false), SCROLL_IDLE_MS);
  }

  function onclick(event: MouseEvent): void {
    const cell = (event.target as Element).closest<HTMLElement>('[data-index]');
    if (cell) onselect(Number(cell.dataset.index));
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey || entries.length === 0) return;
    const last = entries.length - 1;
    let target: number;
    switch (event.key) {
      case 'ArrowLeft':
        target = Math.max(0, selected - 1);
        break;
      case 'ArrowRight':
        target = Math.min(last, selected + 1);
        break;
      case 'Home':
        target = 0;
        break;
      case 'End':
        target = last;
        break;
      default:
        return;
    }
    event.preventDefault();
    // The listbox moves the selection itself; the window's shortcuts must not move it again.
    event.stopPropagation();
    if (target !== selected) onselect(target);
  }
</script>

<!-- The strip stops the keys it handles; every other key, Ctrl+K included,
     reaches the window's shortcuts (`ownsKeys` in App.svelte). -->
<div
  bind:this={strip}
  class="filmstrip"
  role="listbox"
  tabindex="0"
  data-passes-shortcuts
  aria-label={t('filmstrip.label')}
  aria-orientation="horizontal"
  aria-activedescendant={selected >= 0 ? `${uid}-${selected}` : undefined}
  {onscroll}
  {onclick}
  {onkeydown}
>
  <div
    bind:this={track}
    class="track"
    role="none"
    style:width="{layout ? contentWidth(entries.length, layout) : 0}px"
  >
    {#if layout}
      {#each cells as cell (cell.entry.path)}
        <FilmstripCell
          entry={cell.entry}
          id="{uid}-{cell.index}"
          index={cell.index}
          total={entries.length}
          selected={cell.index === selected}
          left={cellLeft(cell.index, layout)}
          top={layout.padding}
          size={layout.cell}
          {scrolling}
        />
      {/each}
    {/if}
  </div>
</div>

<style>
  .filmstrip {
    flex: none;
    height: var(--filmstrip-height);
    overflow-x: auto;
    overflow-y: hidden;
    overscroll-behavior-x: contain;
    border-top: 1px solid var(--border);
    background: var(--surface);
    scrollbar-width: none;
  }

  .filmstrip::-webkit-scrollbar {
    display: none;
  }

  /* The strip runs edge to edge, so its focus ring sits inside it. */
  .filmstrip:focus-visible {
    outline-offset: -2px;
  }

  /* Carries the spacing tokens that `measure` reads back in pixels. */
  .track {
    position: relative;
    height: 100%;
    padding-block: var(--space-2);
    column-gap: var(--space-1);
  }
</style>
