<script lang="ts" generics="Id extends string">
  import type { Snippet } from 'svelte';
  import type { Attachment } from 'svelte/attachments';

  import { drawsCaptionButtons, isMac } from '../platform';
  import CaptionButtons from './CaptionButtons.svelte';

  type Side = 'leading' | 'trailing';

  interface Props {
    title: string;
    /** Secondary details after the title, e.g. dimensions and position. */
    detail?: string;
    /** The tools at the leading edge, after the macOS traffic lights, as many as fit (`fitRow`). */
    leading: readonly Id[];
    /** The tools before `end`, as many as fit. */
    trailing: readonly Id[];
    /** Draws one tool's button: one element per tool. */
    button: Snippet<[Id]>;
    /** The fixed control at the leading edge (Settings gear), after traffic lights. */
    start?: Snippet;
    /** The fixed control at the trailing edge (More menu), before window buttons. */
    end?: Snippet;
    /** The tools a narrow window has no room for, as they change. */
    hidden?: Id[];
  }

  let { title, detail, leading, trailing, button, start, end, hidden = $bindable([]) }: Props = $props();

  /** Each row's hidden tools; null until it first fits, so a bar shown again always reports. */
  const hiddenOn: Record<Side, Id[] | null> = { leading: null, trailing: null };

  /**
   * Hides the buttons a row has no room for, those nearest the title first:
   * the row takes what its side has left once the title has its width, and
   * holds as many of its square buttons as fit. Hidden buttons are neither
   * seen nor reached with Tab; the ⋯ menu offers them instead (`hidden`).
   */
  function fitRow(side: Side): Attachment<HTMLElement> {
    return (row) => {
      const fit = () => {
        const ids = side === 'leading' ? leading : trailing;
        const buttons = [...row.children].filter((child) => child instanceof HTMLElement);
        const size = row.clientHeight;
        const gap = parseFloat(getComputedStyle(row).columnGap) || 0;
        const room = Math.floor((row.clientWidth + gap) / (size + gap));
        const count = Math.max(0, buttons.length - room);
        // The leading row hides from its end, the trailing one from its start: both nearest the title.
        const hide = (index: number) => (side === 'leading' ? index >= buttons.length - count : index < count);
        buttons.forEach((element, index) => (element.style.display = hide(index) ? 'none' : ''));
        const now = ids.filter((_, index) => hide(index));
        if (hiddenOn[side] !== null && now.join() === hiddenOn[side].join()) return;
        hiddenOn[side] = now;
        hidden = [...(hiddenOn.leading ?? []), ...(hiddenOn.trailing ?? [])];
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
  }
</script>

<!-- Every non-interactive part carries the drag attribute: Tauri only
     starts a window drag on the element that has it. The App hides the bar
     in full screen, where macOS hides the traffic lights too. -->
<header class="titlebar" class:mac={isMac} data-tauri-drag-region>
  <div class="side leading" data-tauri-drag-region>
    {@render start?.()}
    <div class="tools" data-tauri-drag-region {@attach fitRow('leading')}>
      {#each leading as id (id)}{@render button(id)}{/each}
    </div>
  </div>
  <div class="title" data-tauri-drag-region>
    <span class="name" data-tauri-drag-region>{title}</span>
    {#if detail}
      <span class="detail tabular" data-tauri-drag-region>{detail}</span>
    {/if}
  </div>
  <div class="side trailing" data-tauri-drag-region>
    <div class="actions" data-tauri-drag-region>
      <div class="tools end" data-tauri-drag-region {@attach fitRow('trailing')}>
        {#each trailing as id (id)}{@render button(id)}{/each}
      </div>
      {@render end?.()}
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
     buttons from widening the side, so the title keeps its width first. */
  .tools {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
    height: var(--control-height);
    contain: inline-size;
  }

  .tools.end {
    justify-content: flex-end;
  }

  .title {
    display: flex;
    align-items: center;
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
    padding: 1px calc(7px * var(--ui-scale));
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-pill);
    background: var(--surface-well);
    color: var(--text-secondary);
    font: var(--text-caption);
  }
</style>
