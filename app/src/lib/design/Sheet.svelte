<script lang="ts">
  import { X } from '@lucide/svelte';
  import { Dialog } from 'bits-ui';
  import type { Snippet } from 'svelte';

  import IconButton from './IconButton.svelte';

  interface Props {
    open: boolean;
    title: string;
    /** Accessible name of the close button. */
    closeLabel: string;
    /** CSS width; the sheet never grows past the window. */
    width?: string;
    /** CSS height; sized to the content when unset. */
    height?: string;
    /** Called as the sheet opens, in place of focusing its first field. */
    onOpenAutoFocus?: (event: Event) => void;
    children: Snippet;
  }

  let {
    open = $bindable(),
    title,
    closeLabel,
    width = 'calc(520px * var(--ui-scale))',
    height,
    onOpenAutoFocus,
    children,
  }: Props = $props();

  const size = $derived(`--sheet-width: ${width};${height ? ` --sheet-height: ${height};` : ''}`);
  let content = $state<HTMLElement | null>(null);

  /** Form fields, not buttons: an icon button's tooltip would open with the sheet over its content. */
  const FIELDS =
    'input:not([type="hidden"]):not(:disabled), select:not(:disabled), textarea:not(:disabled), [role="combobox"]:not(:disabled)';

  /**
   * Where focus starts as the sheet opens: the sheet's own choice, else its
   * first field, else the sheet. bits-ui would pick the first button, the
   * close button, whose tooltip then covers the sheet's first row.
   */
  function autofocus(event: Event): void {
    if (onOpenAutoFocus) {
      onOpenAutoFocus(event);
      return;
    }
    event.preventDefault();
    (content?.querySelector<HTMLElement>(FIELDS) ?? content)?.focus();
  }
</script>

<!-- A modal sheet below the title bar (DESIGN.md §7.4). -->
<Dialog.Root bind:open>
  <Dialog.Portal>
    <Dialog.Overlay class="picos-sheet-overlay" />
    <Dialog.Content class="picos-sheet" style={size} bind:ref={content} onOpenAutoFocus={autofocus}>
      <div class="header">
        <Dialog.Title level={2} class="picos-sheet-title">{title}</Dialog.Title>
        <span class="close">
          <IconButton label={closeLabel} onclick={() => (open = false)}>
            <X size={16} strokeWidth={1.5} />
          </IconButton>
        </span>
      </div>
      {@render children()}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.picos-sheet-overlay) {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: var(--scrim);
  }

  :global(.picos-sheet) {
    --sheet-margin: var(--space-4);
    position: fixed;
    top: calc(var(--titlebar-height) + var(--sheet-margin));
    left: 50%;
    z-index: 51;
    display: flex;
    flex-direction: column;
    width: min(var(--sheet-width), 100vw - 2 * var(--sheet-margin));
    height: var(--sheet-height, auto);
    max-height: calc(100vh - var(--titlebar-height) - 2 * var(--sheet-margin));
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--bg);
    box-shadow: var(--shadow-modal);
    transform: translateX(-50%);
    outline: none;
  }

  :global(.picos-sheet-overlay[data-state='open']) {
    animation: picos-fade-in var(--duration-slow) var(--ease);
  }

  :global(.picos-sheet-overlay[data-state='closed']) {
    animation: picos-fade-out var(--duration-medium) var(--ease) forwards;
  }

  /* The sheet drops in from the title bar. */
  :global(.picos-sheet[data-state='open']) {
    animation: picos-sheet-in var(--duration-slow) var(--ease);
  }

  :global(.picos-sheet[data-state='closed']) {
    animation: picos-sheet-out var(--duration-medium) var(--ease) forwards;
  }

  .header {
    position: relative;
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    padding: var(--space-4) calc(var(--control-height) + 2 * var(--space-3)) var(--space-2);
  }

  :global(.picos-sheet-title) {
    font: var(--text-title3);
    text-align: center;
  }

  .close {
    position: absolute;
    top: var(--space-3);
    right: var(--space-3);
    display: flex;
  }

  @keyframes picos-fade-in {
    from {
      opacity: 0;
    }
  }

  @keyframes picos-fade-out {
    to {
      opacity: 0;
    }
  }

  @keyframes picos-sheet-in {
    from {
      opacity: 0;
      translate: 0 calc(-1 * var(--space-3) * var(--motion));
    }
  }

  @keyframes picos-sheet-out {
    to {
      opacity: 0;
      translate: 0 calc(-1 * var(--space-3) * var(--motion));
    }
  }
</style>
