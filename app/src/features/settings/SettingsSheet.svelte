<script lang="ts" module>
  export type SettingsTab = 'general' | 'appearance' | 'shortcuts';
</script>

<script lang="ts">
  import { Keyboard, Palette, Settings2 } from '@lucide/svelte';
  import { Tabs } from 'bits-ui';

  import Sheet from '../../lib/design/Sheet.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import AppearanceTab from './AppearanceTab.svelte';
  import GeneralTab from './GeneralTab.svelte';
  import ShortcutsTab from './ShortcutsTab.svelte';

  interface Props {
    open: boolean;
    tab: SettingsTab;
    /** Opens Customize Title Bar from the Appearance tab. */
    oncustomize: () => void;
  }

  let { open = $bindable(false), tab = $bindable('general'), oncustomize }: Props = $props();

  const TABS = [
    { value: 'general', label: 'settings.tab.general', icon: Settings2 },
    { value: 'appearance', label: 'settings.tab.appearance', icon: Palette },
    { value: 'shortcuts', label: 'settings.tab.shortcuts', icon: Keyboard },
  ] as const;

  let list = $state<HTMLElement | null>(null);

  /** Focus starts on the open tab, so arrow keys switch tabs. */
  function focusTab(event: Event): void {
    event.preventDefault();
    list?.querySelector<HTMLElement>('[data-state="active"]')?.focus();
  }
</script>

<Sheet
  bind:open
  title={t('settings.title')}
  closeLabel={t('settings.close')}
  width="calc(560px * var(--ui-scale))"
  height="calc(560px * var(--ui-scale))"
  onOpenAutoFocus={focusTab}
>
  <Tabs.Root
    value={tab}
    onValueChange={(value) => {
      const next = TABS.find((item) => item.value === value);
      if (next) tab = next.value;
    }}
    class="settings-tabs"
  >
    <Tabs.List bind:ref={list} class="settings-tablist">
      {#each TABS as item (item.value)}
        <Tabs.Trigger value={item.value} class="settings-tab">
          <item.icon size={20} strokeWidth={1.5} />
          <span>{t(item.label)}</span>
        </Tabs.Trigger>
      {/each}
    </Tabs.List>
    <!-- Only the open tab is rendered, so leaving a tab ends a shortcut recording.
         The panels hold controls, so they are not tab stops themselves. -->
    <Tabs.Content value="general" class="settings-panel" tabindex={-1}>
      {#if tab === 'general'}<GeneralTab />{/if}
    </Tabs.Content>
    <Tabs.Content value="appearance" class="settings-panel" tabindex={-1}>
      {#if tab === 'appearance'}<AppearanceTab {oncustomize} />{/if}
    </Tabs.Content>
    <Tabs.Content value="shortcuts" class="settings-panel" tabindex={-1}>
      {#if tab === 'shortcuts'}<ShortcutsTab />{/if}
    </Tabs.Content>
  </Tabs.Root>
</Sheet>

<style>
  :global(.settings-tabs) {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  /* macOS Settings' toolbar: icon over label, the open tab in the accent color. */
  :global(.settings-tablist) {
    display: flex;
    flex-shrink: 0;
    justify-content: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-4) var(--space-3);
    border-bottom: 1px solid var(--border);
  }

  :global(.settings-tab) {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: calc(76px * var(--ui-scale));
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
    font: var(--text-caption);
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  :global(.settings-tab svg) {
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
  }

  :global(.settings-tab:hover) {
    background: var(--fill-hover);
    color: var(--text);
  }

  :global(.settings-tab[data-state='active']) {
    background: var(--fill-hover);
    color: var(--accent-text);
  }

  /* ShortcutsTab's sticky footer bleeds over this padding. */
  :global(.settings-panel) {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-4) var(--space-5);
    outline: none;
  }

  :global(.settings-panel[hidden]) {
    display: none;
  }
</style>
