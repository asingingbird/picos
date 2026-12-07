<script lang="ts">
  import { Ellipsis } from '@lucide/svelte';
  import { DropdownMenu, Tooltip } from 'bits-ui';

  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { PaletteItem } from './types';

  /** The title bar's ⋯ menu: the same actions as the palette, grouped. */
  let { items, open = $bindable(false) }: { items: PaletteItem[]; open?: boolean } = $props();

  const groups = $derived.by(() => {
    const byGroup = new Map<string, PaletteItem[]>();
    for (const item of items) {
      const group = byGroup.get(item.group);
      if (group) group.push(item);
      else byGroup.set(item.group, [item]);
    }
    return [...byGroup.values()];
  });
</script>

<DropdownMenu.Root bind:open>
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props: tooltipProps })}
        <DropdownMenu.Trigger {...tooltipProps} aria-label={t('titlebar.more')}>
          {#snippet child({ props })}
            <button {...props} type="button" class="more">
              <Ellipsis size={16} strokeWidth={1.5} />
            </button>
          {/snippet}
        </DropdownMenu.Trigger>
      {/snippet}
    </Tooltip.Trigger>
    <TooltipContent text={t('titlebar.more')} />
  </Tooltip.Root>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu" align="end" sideOffset={6}>
      {#each groups as group, index (index)}
        {#if index > 0}<DropdownMenu.Separator class="menu-separator" />{/if}
        {#each group as item (item.id)}
          <DropdownMenu.Item class="menu-item" disabled={item.disabled} onSelect={item.run}>
            <span>{item.label}</span>
            {#if item.shortcut}<kbd>{item.shortcut}</kbd>{/if}
          </DropdownMenu.Item>
        {/each}
      {/each}
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
  .more {
    display: inline-grid;
    place-items: center;
    width: var(--control-height);
    height: var(--control-height);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .more :global(svg) {
    width: var(--icon-size, 16px);
    height: var(--icon-size, 16px);
  }

  .more:hover,
  .more[data-state='open'] {
    background: var(--fill-hover);
    color: var(--text);
  }

  :global(.menu) {
    z-index: 90;
    min-width: 220px;
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    outline: none;
    animation: menu-in var(--duration-medium) var(--ease);
  }

  @keyframes menu-in {
    from {
      opacity: 0;
    }
  }

  :global(.menu-item) {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    height: calc(var(--control-height) - var(--space-1));
    padding: 0 var(--space-2);
    border-radius: calc(var(--radius-control) - 2px);
    color: var(--text);
    font: var(--text-body);
    outline: none;
    white-space: nowrap;
  }

  :global(.menu-item[data-highlighted]) {
    background: var(--accent);
    color: var(--on-accent);
  }

  :global(.menu-item[data-disabled]) {
    color: var(--text-tertiary);
  }

  :global(.menu-item kbd) {
    margin-left: auto;
    color: var(--text-secondary);
  }

  :global(.menu-item[data-highlighted] kbd) {
    color: inherit;
    opacity: 0.8;
  }

  :global(.menu-separator) {
    height: 1px;
    margin: var(--space-1) var(--space-2);
    background: var(--border);
  }
</style>
