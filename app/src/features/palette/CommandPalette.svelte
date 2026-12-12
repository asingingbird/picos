<script lang="ts">
  import { Search } from '@lucide/svelte';
  import { Command, Dialog } from 'bits-ui';

  import { TOOL_ICONS } from '../../lib/chrome/tool-icons';
  import { t } from '../../lib/i18n/index.svelte';
  import type { ActionId } from '../../lib/shortcuts';
  import type { PaletteItem } from './types';

  interface Props {
    open: boolean;
    items: PaletteItem[];
  }

  let { open = $bindable(), items }: Props = $props();

  let search = $state('');
  /**
   * Whether a key was pressed in the field since the palette opened. Until then the field names no active
   * descendant: WebKitGTK reports a combobox that has one as not focused (the item is, instead), so Orca drops
   * the focus event the opening palette sends and stays where it was.
   */
  let keyed = $state(false);

  const groups = $derived.by(() => {
    const byGroup = new Map<string, PaletteItem[]>();
    for (const item of items) {
      const group = byGroup.get(item.group);
      if (group) group.push(item);
      else byGroup.set(item.group, [item]);
    }
    return [...byGroup];
  });

  $effect(() => {
    if (open) return;
    search = '';
    keyed = false;
  });

  function select(item: PaletteItem): void {
    open = false;
    // Run after the dialog closes, so focus is back on the window first.
    queueMicrotask(item.run);
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Portal>
    <Dialog.Overlay class="palette-overlay" />
    <Dialog.Content class="palette" aria-describedby={undefined}>
      <Dialog.Title class="palette-title">{t('action.commandPalette')}</Dialog.Title>
      <Command.Root loop label={t('palette.placeholder')}>
        <div class="palette-search">
          <Search size={16} strokeWidth={1.5} />
          <Command.Input bind:value={search} placeholder={t('palette.placeholder')} class="palette-input">
            {#snippet child({ props })}
              <input
                {...props}
                bind:value={search}
                aria-activedescendant={keyed ? (props['aria-activedescendant'] as string | undefined) : undefined}
                onkeydown={() => (keyed = true)}
              />
            {/snippet}
          </Command.Input>
        </div>
        <Command.List class="palette-list">
          <Command.Viewport>
            <Command.Empty class="palette-empty">{t('palette.empty')}</Command.Empty>
            {#each groups as [group, entries] (group)}
              <Command.Group value={group}>
                <Command.GroupHeading class="palette-heading">{group}</Command.GroupHeading>
                <Command.GroupItems>
                  {#each entries as item (item.id)}
                    {@const Icon = TOOL_ICONS[item.id as ActionId]}
                    <Command.Item
                      value={item.id}
                      keywords={[item.label, ...(item.keywords ?? [])]}
                      disabled={item.disabled}
                      onSelect={() => select(item)}
                      class="palette-item"
                    >
                      {#if Icon}
                        <span class="palette-icon"><Icon size={15} strokeWidth={1.5} /></span>
                      {/if}
                      <span class="palette-label">{item.label}</span>
                      {#if item.detail}<span class="palette-detail">{item.detail}</span>{/if}
                      {#if item.shortcut}<kbd>{item.shortcut}</kbd>{/if}
                    </Command.Item>
                  {/each}
                </Command.GroupItems>
              </Command.Group>
            {/each}
          </Command.Viewport>
        </Command.List>
      </Command.Root>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.palette-overlay) {
    position: fixed;
    inset: 0;
    z-index: 80;
  }

  :global(.palette) {
    position: fixed;
    top: 18vh;
    left: 50%;
    z-index: 81;
    width: min(560px, calc(100vw - 2 * var(--space-6)));
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface-raised);
    box-shadow: var(--shadow-modal);
    transform: translateX(-50%);
    animation: palette-in var(--duration-medium) var(--ease);
  }

  @keyframes palette-in {
    from {
      opacity: 0;
      transform: translate(-50%, calc(-4px * var(--motion)));
    }
  }

  :global(.palette-title) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .palette-search {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--border);
    color: var(--text-secondary);
  }

  .palette-search :global(svg) {
    flex-shrink: 0;
    width: var(--icon-size, 16px);
    height: var(--icon-size, 16px);
  }

  :global(.palette-input) {
    flex: 1;
    min-width: 0;
    height: calc(var(--control-height) + var(--space-4));
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text);
    font: var(--text-callout);
  }

  :global(.palette-input::placeholder) {
    color: var(--text-secondary);
  }

  :global(.palette-list) {
    max-height: min(400px, 56vh);
    overflow-y: auto;
    padding: var(--space-2) var(--space-3) var(--space-3) var(--space-2);
    scrollbar-gutter: stable;
  }

  :global(.palette-heading) {
    padding: var(--space-3) var(--space-2) var(--space-1);
    color: var(--text-secondary);
    font: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  :global(.palette-item) {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: calc(var(--control-height) + 2px);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-control);
    color: var(--text);
    font: var(--text-body);
  }

  .palette-icon {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    width: calc(18px * var(--ui-scale));
    color: var(--text-secondary);
  }

  :global(.palette-item[data-selected]) .palette-icon {
    color: inherit;
  }

  :global(.palette-item[data-selected]) {
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  :global(.palette-item[data-disabled]) {
    color: var(--text-tertiary);
  }

  .palette-label {
    flex-shrink: 0;
  }

  .palette-detail {
    min-width: 0;
    overflow: hidden;
    color: var(--text-secondary);
    font: var(--text-footnote);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.palette-item[data-selected]) .palette-detail,
  :global(.palette-item[data-selected]) kbd {
    color: inherit;
  }

  kbd {
    margin-left: auto;
    padding: 2px calc(6px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(4px * var(--ui-scale));
    background: var(--surface-well);
    color: var(--text-secondary);
  }

  :global(.palette-item[data-selected]) kbd {
    border-color: rgba(255, 255, 255, 0.25);
    background: rgba(255, 255, 255, 0.16);
  }

  :global(.palette-empty) {
    padding: var(--space-6) var(--space-2);
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: center;
  }
</style>
