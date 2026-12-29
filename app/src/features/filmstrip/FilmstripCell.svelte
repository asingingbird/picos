<script lang="ts">
  import { Film, ImageOff } from '@lucide/svelte';

  import type { FolderEntry } from '../../lib/ipc/api';
  import { thumbUrl } from '../../lib/ipc/protocol';

  const extLabel = $derived.by(() => {
    const dot = entry.name.lastIndexOf('.');
    return dot > 0 ? entry.name.slice(dot + 1).toUpperCase().slice(0, 4) : 'VID';
  });

  interface Props {
    entry: FolderEntry;
    /** Element ID, for the listbox's `aria-activedescendant`. */
    id: string;
    index: number;
    /** Entries in the folder. */
    total: number;
    selected: boolean;
    /** Position and side in CSS pixels, from `strip.ts`. */
    left: number;
    top: number;
    size: number;
    /** The strip is moving; thumbnails of cells only passing by are not requested. */
    scrolling: boolean;
  }

  let { entry, id, index, total, selected, left, top, size, scrolling }: Props = $props();

  /** How long a cell stays mounted during a scroll before its thumbnail is requested anyway. */
  const DWELL_MS = 150;

  let requested = $state(false);
  let loaded = $state(false);
  // The thumbnail ID that failed, which the cell does not ask for again: a
  // broken file would be decoded again. The folder lists a file under a new
  // ID once it changes, or once a codec it lacked may have been installed
  // (`thumbnails.rs`), and that one is requested.
  let failed = $state<number | null>(null);

  // A fast scroll through a large folder would otherwise ask Rust for every
  // thumbnail it passes. Cells request theirs once the strip stops, or once
  // they have stayed in view for a moment during a slow scroll.
  $effect(() => {
    if (requested) return;
    if (!scrolling) {
      requested = true;
      return;
    }
    const timer = setTimeout(() => (requested = true), DWELL_MS);
    return () => clearTimeout(timer);
  });
</script>

<div
  {id}
  class="cell"
  class:selected
  class:loaded
  role="option"
  aria-selected={selected}
  aria-label={entry.name}
  aria-posinset={index + 1}
  aria-setsize={total}
  title={entry.name}
  data-index={index}
  style:left="{left}px"
  style:top="{top}px"
  style:width="{size}px"
  style:height="{size}px"
>
  {#if entry.video}
    <div class="video-badge" aria-hidden="true">
      <Film size={16} strokeWidth={1.5} />
      <span class="video-ext">{extLabel}</span>
    </div>
  {:else if failed === entry.thumb}
    <ImageOff size={16} strokeWidth={1.5} aria-hidden="true" />
  {:else if requested}
    <img
      src={thumbUrl(entry.thumb)}
      alt=""
      decoding="async"
      draggable="false"
      onload={() => (loaded = true)}
      onerror={() => (failed = entry.thumb)}
    />
  {/if}
</div>

<style>
  .cell {
    position: absolute;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: var(--radius-control);
    /* The quiet placeholder until the thumbnail arrives. */
    background: var(--fill-hover);
    color: var(--text-tertiary);
  }

  .cell :global(svg) {
    width: var(--icon-size);
    height: var(--icon-size);
  }

  .video-badge {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    color: var(--text-secondary);
  }

  .video-ext {
    font: var(--text-caption);
    font-size: calc(9px * var(--ui-scale));
    font-weight: 600;
    letter-spacing: 0.04em;
    line-height: 1;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .loaded img {
    opacity: 1;
  }

  /* A hairline keeps light thumbnails apart from the surface; the selected cell gets the accent ring. */
  .cell::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px var(--border);
    pointer-events: none;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .cell:hover::after {
    background: var(--fill-hover);
  }

  .selected::after,
  .selected:hover::after {
    background: none;
    box-shadow:
      inset 0 0 0 2px var(--accent),
      inset 0 0 0 3px var(--surface);
  }
</style>
