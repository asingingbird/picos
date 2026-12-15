<script lang="ts">
  import { RotateCcw, Search, TriangleAlert, X } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { settings } from '../../lib/settings.svelte';
  import {
    ACTIONS,
    actionSpec,
    bindings,
    chordFromEvent,
    chordLabel,
    type ActionGroup,
    type ActionId,
  } from '../../lib/shortcuts';
  import Group from './Group.svelte';
  import { assign, isCustomized, takenFrom, type Binding, type Conflict } from './shortcut-overrides';

  const GROUPS: readonly ActionGroup[] = ['file', 'navigate', 'view', 'edit', 'tools', 'window'];
  const icon = { size: 16, strokeWidth: 1.5 };

  /** A binding that takes chords from other actions, waiting for the user to confirm. */
  interface Pending {
    id: ActionId;
    binding: Binding;
    conflicts: Conflict[];
  }

  const overrides = $derived(settings.value.shortcuts);
  /** The action whose new chord the next key press sets. */
  let recording = $state<ActionId | null>(null);
  let pending = $state<Pending | null>(null);
  let query = $state('');
  const uid = $props.id();

  const needle = $derived(query.trim().toLowerCase());
  const filteredGroups = $derived(
    GROUPS.map((group) => ({
      group,
      actions: ACTIONS.filter((action) => {
        if (action.group !== group) return false;
        if (!needle) return true;
        const name = t(action.label).toLowerCase();
        const keys = bindings(action.id, overrides)
          .map((c) => chordLabel(c).toLowerCase())
          .join(' ');
        return name.includes(needle) || keys.includes(needle);
      }),
    })).filter((entry) => entry.actions.length > 0),
  );

  function commit(id: ActionId, binding: Binding): void {
    settings.update({ shortcuts: assign(overrides, id, binding) });
    pending = null;
  }

  function propose(id: ActionId, binding: Binding): void {
    const conflicts = takenFrom(overrides, id, binding);
    if (conflicts.length === 0) commit(id, binding);
    else pending = { id, binding, conflicts };
  }

  function record(id: ActionId): void {
    pending = null;
    recording = recording === id ? null : id;
  }

  // While recording, a capture listener on the window sees each key first,
  // so the App's shortcuts, the sheet's Escape, and the tabs' arrow keys
  // never act on the chord being typed.
  $effect(() => {
    const id = recording;
    if (!id) return;
    const onkeydown = (event: KeyboardEvent) => {
      const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
      const tabOnly = !event.ctrlKey && !event.metaKey && !event.altKey && event.key === 'Tab';
      if (tabOnly) {
        // Tab and Shift+Tab keep moving focus, so the keyboard never gets stuck here.
        recording = null;
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (plain && event.key === 'Escape') {
        recording = null;
        return;
      }
      const chord = chordFromEvent(event);
      if (chord === null) return; // A modifier on its own: wait for the key.
      recording = null;
      propose(id, chord);
    };
    window.addEventListener('keydown', onkeydown, { capture: true });
    return () => window.removeEventListener('keydown', onkeydown, { capture: true });
  });
</script>

<div class="shortcuts-page">
<div class="search-bar">
  <Search size={15} strokeWidth={1.5} />
  <input
    type="text"
    class="search-input"
    bind:value={query}
    placeholder={t('settings.shortcuts.search')}
    aria-label={t('settings.shortcuts.search')}
  />
  {#if query}
    <button type="button" class="clear-search" aria-label={t('settings.close')} onclick={() => (query = '')}>
      <X size={14} strokeWidth={1.5} />
    </button>
  {/if}
</div>

<div class="shortcuts">
  {#if filteredGroups.length === 0}
    <p class="empty">{t('settings.shortcuts.noMatch', { query: query.trim() })}</p>
  {/if}
  {#each filteredGroups as { group, actions } (group)}
    <Group title={t(`action.group.${group}`)}>
      {#each actions as action (action.id)}
        {@const chords = bindings(action.id, overrides)}
        {@const name = t(action.label)}
        {@const id = `${uid}-${action.id}`}
        <div class="row">
          <span class="label" id="{id}-label">{name}</span>
          <!-- Named by its row and the keys it shows, so the name holds the
               visible text (WCAG 2.5.3); the footer says what pressing it does. -->
          <button
            type="button"
            id="{id}-keys"
            class="keys"
            class:recording={recording === action.id}
            aria-labelledby="{id}-label {id}-keys"
            aria-describedby="{uid}-hint"
            onclick={() => record(action.id)}
            onblur={() => {
              if (recording === action.id) recording = null;
            }}
          >
            {#if recording === action.id}
              <span class="placeholder">{t('settings.shortcuts.recording')}</span>
            {:else if chords.length === 0}
              <span class="placeholder">{t('settings.shortcuts.none')}</span>
            {:else}
              <!-- The space keeps two chords apart when read aloud; flex layout ignores it. -->
              {#each chords as chord, index (chord)}{#if index > 0}{' '}{/if}<kbd>{chordLabel(chord)}</kbd>{/each}
            {/if}
          </button>
          <span class="tool" class:hidden={!isCustomized(overrides, action.id)}>
            <IconButton label={t('settings.shortcuts.reset')} onclick={() => propose(action.id, undefined)}>
              <RotateCcw {...icon} />
            </IconButton>
          </span>
          <span class="tool" class:hidden={chords.length === 0}>
            <IconButton label={t('settings.shortcuts.remove')} onclick={() => commit(action.id, null)}>
              <X {...icon} />
            </IconButton>
          </span>
        </div>
        {#if pending && pending.id === action.id}
          {@const change = pending}
          <div class="conflict" role="alert">
            <span class="warning"><TriangleAlert {...icon} /></span>
            <div class="conflict-text">
              {#each change.conflicts as conflict (conflict.action)}
                <p>
                  {t('settings.shortcuts.conflict', {
                    shortcut: chordLabel(conflict.chord),
                    action: t(actionSpec(conflict.action).label),
                  })}
                </p>
              {/each}
              <div class="buttons">
                <Button onclick={() => (pending = null)}>{t('settings.shortcuts.cancel')}</Button>
                <Button variant="primary" onclick={() => commit(change.id, change.binding)}>
                  {t('settings.shortcuts.reassign')}
                </Button>
              </div>
            </div>
          </div>
        {/if}
      {/each}
    </Group>
  {/each}
</div>

<footer>
  <span class="hint" id="{uid}-hint">{t('settings.shortcuts.hint')}</span>
  <Button
    disabled={Object.keys(overrides).length === 0}
    onclick={() => {
      recording = null;
      pending = null;
      settings.update({ shortcuts: {} });
    }}
  >
    {t('settings.shortcuts.resetAll')}
  </Button>
</footer>
</div>

<style>
  .shortcuts-page {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .search-bar {
    position: sticky;
    top: calc(-1 * var(--space-4));
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: calc(-1 * var(--space-4)) calc(-1 * var(--space-5)) var(--space-4);
    padding: var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
    background: var(--surface);
    color: var(--text-secondary);
  }

  .search-input {
    flex: 1;
    min-width: 0;
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text);
    font: var(--text-body);
  }

  .search-input::placeholder {
    color: var(--text-secondary);
  }

  .clear-search {
    display: inline-grid;
    place-items: center;
    width: calc(22px * var(--ui-scale));
    height: calc(22px * var(--ui-scale));
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text-secondary);
  }

  .clear-search:hover {
    background: var(--fill-hover);
    color: var(--text);
  }

  .empty {
    margin: var(--space-6) 0;
    color: var(--text-secondary);
    font: var(--text-body);
    text-align: center;
  }

  .shortcuts {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-height: calc(var(--control-height) + 2 * var(--space-2));
    padding: var(--space-1) var(--space-2) var(--space-1) var(--space-4);
  }

  .row:not(:first-child),
  .conflict {
    border-top: 1px solid var(--border);
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The current chords; click to type a new one. */
  .keys {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-1);
    min-width: calc(112px * var(--ui-scale));
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .keys:hover {
    background: var(--fill-hover);
  }

  .keys.recording {
    background: var(--bg);
    box-shadow: 0 0 0 2px var(--accent-text);
  }

  .keys.recording .placeholder {
    color: var(--accent-text);
  }

  .placeholder {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  kbd {
    min-width: calc(20px * var(--ui-scale));
    padding: 1px var(--space-1);
    border: 1px solid var(--border);
    border-radius: calc(4px * var(--ui-scale));
    background: var(--surface-raised);
    color: var(--text);
    text-align: center;
  }

  .tool {
    display: flex;
  }

  .hidden {
    visibility: hidden;
  }

  .conflict {
    display: flex;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    background: color-mix(in srgb, var(--warning) 10%, transparent);
  }

  .warning {
    display: flex;
    color: var(--warning-text);
  }

  .warning :global(svg) {
    width: var(--icon-size);
    height: var(--icon-size);
  }

  .conflict-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
  }

  .conflict-text p {
    margin: 0;
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  /* Stays at the bottom of the scrolling panel. */
  footer {
    position: sticky;
    bottom: calc(-1 * var(--space-4));
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin: var(--space-4) calc(-1 * var(--space-5)) calc(-1 * var(--space-4));
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border);
    background: var(--bg);
  }

  .hint {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }
</style>
