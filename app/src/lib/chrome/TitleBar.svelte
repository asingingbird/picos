<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';

  import { drawsCaptionButtons, isMac } from '../platform';
  import CaptionButtons from './CaptionButtons.svelte';

  interface Props {
    title: string;
    /** Secondary details after the title, e.g. dimensions and position. */
    detail?: string;
    /** Controls at the leading edge, after the macOS traffic lights. */
    leading?: Snippet;
    /** Controls at the trailing edge, before the window buttons. */
    trailing?: Snippet;
  }

  let { title, detail, leading, trailing }: Props = $props();

  // macOS hides the traffic lights in full screen, so their room goes too.
  let fullscreen = $state(false);

  onMount(() => {
    if (!isMac) return;
    const appWindow = getCurrentWindow();
    const sync = async () => {
      fullscreen = await appWindow.isFullscreen();
    };
    void sync();
    const unlisten = appWindow.onResized(sync);
    return () => void unlisten.then((stop) => stop());
  });
</script>

<!-- Every non-interactive part carries the drag attribute: Tauri only
     starts a window drag on the element that has it. -->
<header class="titlebar" class:mac={isMac} class:fullscreen data-tauri-drag-region>
  <div class="side leading" data-tauri-drag-region>{@render leading?.()}</div>
  <div class="title" data-tauri-drag-region>
    <span class="name" data-tauri-drag-region>{title}</span>
    {#if detail}
      <span class="detail tabular" data-tauri-drag-region>{detail}</span>
    {/if}
  </div>
  <div class="side trailing" data-tauri-drag-region>
    <div class="actions" data-tauri-drag-region>{@render trailing?.()}</div>
    {#if drawsCaptionButtons}<CaptionButtons />{/if}
  </div>
</header>

<style>
  /* Equal outer columns keep the title centered in the window. */
  .titlebar {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    height: var(--titlebar-height);
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }

  .side {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }

  .leading {
    padding-left: var(--space-2);
  }

  /* Room for the traffic lights placed by the Rust side. */
  .mac:not(.fullscreen) .leading {
    padding-left: 84px;
  }

  .trailing {
    align-self: stretch;
    justify-content: flex-end;
  }

  .mac .trailing {
    padding-right: var(--space-2);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-right: var(--space-2);
  }

  .title {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    min-width: 0;
    max-width: 60vw;
    padding: 0 var(--space-3);
  }

  .name {
    overflow: hidden;
    font: var(--text-headline);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail {
    flex-shrink: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }
</style>
