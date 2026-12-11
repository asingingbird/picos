<script lang="ts">
  import { Copy, Minus, Square, X } from '@lucide/svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';

  import { t } from '../i18n/index.svelte';

  // Linux only: macOS keeps its traffic lights and Windows its native title
  // bar, whose maximize button offers Snap Layouts (DESIGN.md §7.2).
  const appWindow = getCurrentWindow();
  let maximized = $state(false);

  onMount(() => {
    const sync = async () => {
      maximized = await appWindow.isMaximized();
    };
    void sync();
    const unlisten = appWindow.onResized(sync);
    return () => void unlisten.then((stop) => stop());
  });
</script>

<div class="captions">
  <button
    type="button"
    class="caption"
    aria-label={t('window.minimize')}
    onclick={() => appWindow.minimize()}
  >
    <Minus size={16} strokeWidth={1.25} />
  </button>
  <button
    type="button"
    class="caption"
    aria-label={maximized ? t('window.restore') : t('window.maximize')}
    onclick={() => appWindow.toggleMaximize()}
  >
    {#if maximized}
      <Copy size={13} strokeWidth={1.25} />
    {:else}
      <Square size={13} strokeWidth={1.25} />
    {/if}
  </button>
  <button
    type="button"
    class="caption close"
    aria-label={t('window.close')}
    onclick={() => appWindow.close()}
  >
    <X size={16} strokeWidth={1.25} />
  </button>
</div>

<style>
  .captions {
    display: flex;
    align-self: stretch;
  }

  .caption {
    display: grid;
    place-items: center;
    width: 46px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .caption:hover {
    background: var(--fill-hover);
    color: var(--text);
  }

  .caption:active {
    background: var(--fill-pressed);
  }

  /* The buttons fill the bar up to the window's top and right edges, which
     would cut off a ring drawn outside them. */
  .caption:focus-visible {
    outline-offset: -2px;
  }

  .close:hover,
  .close:active {
    background: var(--danger);
    color: var(--on-danger);
  }

  /* White on the red, as the × is: the accent ring would barely show on it. */
  .close:hover:focus-visible,
  .close:active:focus-visible {
    outline-color: var(--on-danger);
  }
</style>
