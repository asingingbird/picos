<script lang="ts">
  import { X } from '@lucide/svelte';
  import { Dialog } from 'bits-ui';
  import type { Snippet } from 'svelte';

  import IconButton from './IconButton.svelte';

  interface Props {
    open: boolean;
    title: string;
    /** Optional short subtitle shown below the title. */
    subtitle?: string;
    /** Optional inline badge or control beside the title. */
    headerExtra?: Snippet;
    /** Accessible name of the close button. */
    closeLabel: string;
    /** Whether the sheet may be dismissed via close button, Escape, or backdrop click. */
    dismissible?: boolean;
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
    subtitle,
    headerExtra,
    closeLabel,
    dismissible = true,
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
<Dialog.Root
  open={open}
  onOpenChange={(next) => {
    if (next || dismissible) open = next;
  }}
>
  <Dialog.Portal>
    <Dialog.Overlay class="picos-sheet-overlay" />
    <Dialog.Content
      class="picos-sheet"
      style={size}
      bind:ref={content}
      onOpenAutoFocus={autofocus}
      escapeKeydownBehavior={dismissible ? 'close' : 'ignore'}
      interactOutsideBehavior={dismissible ? 'close' : 'ignore'}
    >
      <div class="header">
        <div class="title-block">
          <div class="title-row">
            <Dialog.Title level={2} class="picos-sheet-title">{title}</Dialog.Title>
            {#if headerExtra}{@render headerExtra()}{/if}
          </div>
          {#if subtitle}<p class="subtitle">{subtitle}</p>{/if}
        </div>
        <span class="close">
          <IconButton label={closeLabel} disabled={!dismissible} onclick={() => (open = false)}>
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
    container-type: inline-size;
    container-name: picos-sheet;
    width: min(var(--sheet-width), 100vw - 2 * var(--sheet-margin));
    height: var(--sheet-height, auto);
    max-height: calc(100vh - var(--titlebar-height) - 2 * var(--sheet-margin));
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface);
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
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: calc(14px * var(--ui-scale)) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .title-block {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  :global(.picos-sheet-title) {
    margin: 0;
    overflow: hidden;
    font: var(--text-callout);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .subtitle {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .close {
    display: flex;
    flex-shrink: 0;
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
