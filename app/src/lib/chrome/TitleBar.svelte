<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Attachment } from 'svelte/attachments';

  import { drawsCaptionButtons, isMac } from '../platform';
  import CaptionButtons from './CaptionButtons.svelte';

  interface Props {
    title: string;
    /** Secondary details after the title, e.g. dimensions and position. */
    detail?: string;
    /** Controls at the leading edge, after the macOS traffic lights. */
    leading?: Snippet;
    /** Optional buttons after `leading`, as many as fit (`fitRow`). */
    leadingExtras?: Snippet;
    /** Optional buttons before `trailing`, as many as fit. */
    trailingExtras?: Snippet;
    /** Controls at the trailing edge, before the window buttons. */
    trailing?: Snippet;
  }

  let { title, detail, leading, leadingExtras, trailingExtras, trailing }: Props = $props();

  /**
   * Hides the buttons a row of extras has no room for. The row takes what
   * its side has left once the title has its width, and wraps the rest onto
   * lines below; those, and a lone button wider than the row, are hidden, so
   * they are neither seen nor reached with Tab. The ⋯ menu and the palette
   * still offer them.
   */
  const fitRow: Attachment<HTMLElement> = (row) => {
    const fit = () => {
      const top = row.firstElementChild instanceof HTMLElement ? row.firstElementChild.offsetTop : 0;
      for (const button of row.children) {
        if (!(button instanceof HTMLElement)) continue;
        const outside =
          button.offsetTop > top || button.offsetLeft < 0 || button.offsetLeft + button.offsetWidth > row.clientWidth;
        button.style.visibility = outside ? 'hidden' : '';
      }
    };
    const resized = new ResizeObserver(fit);
    const changed = new MutationObserver(fit);
    resized.observe(row);
    changed.observe(row, { childList: true });
    fit();
    return () => {
      resized.disconnect();
      changed.disconnect();
    };
  };
</script>

<!-- Every non-interactive part carries the drag attribute: Tauri only
     starts a window drag on the element that has it. The App hides the bar
     in full screen, where macOS hides the traffic lights too. -->
<header class="titlebar" class:mac={isMac} data-tauri-drag-region>
  <div class="side leading" data-tauri-drag-region>
    {@render leading?.()}
    <div class="extras" data-tauri-drag-region {@attach fitRow}>{@render leadingExtras?.()}</div>
  </div>
  <div class="title" data-tauri-drag-region>
    <span class="name" data-tauri-drag-region>{title}</span>
    {#if detail}
      <span class="detail tabular" data-tauri-drag-region>{detail}</span>
    {/if}
  </div>
  <div class="side trailing" data-tauri-drag-region>
    <div class="actions" data-tauri-drag-region>
      <div class="extras" data-tauri-drag-region {@attach fitRow}>{@render trailingExtras?.()}</div>
      {@render trailing?.()}
    </div>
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
  .mac .leading {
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
    flex: 1;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
    padding-right: var(--space-2);
  }

  /* The room a side has left, never more: size containment keeps the
     buttons from widening the side, so the title keeps its width first.
     Positioned, so the buttons' offsets are measured from the row. */
  .extras {
    position: relative;
    display: flex;
    flex: 1 1 0;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
    height: var(--control-height);
    contain: inline-size;
  }

  .trailing .extras {
    justify-content: flex-end;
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
