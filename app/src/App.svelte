<script lang="ts">
  import { FolderOpen, ImageDown } from '@lucide/svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { open } from '@tauri-apps/plugin-dialog';
  import { Tooltip } from 'bits-ui';
  import { onMount } from 'svelte';

  import { benchConfig, runBench } from './features/bench/bench';
  import type { DisplayEvent } from './features/viewer/types';
  import Viewer from './features/viewer/Viewer.svelte';
  import { ViewerState } from './features/viewer/viewer-state.svelte';
  import TitleBar from './lib/chrome/TitleBar.svelte';
  import IconButton from './lib/design/IconButton.svelte';
  import { t } from './lib/i18n/index.svelte';
  import { api, OPEN_REQUESTED } from './lib/ipc/api';
  import { hasMod, modLabel } from './lib/shortcuts';

  const viewer = new ViewerState();
  let viewerView = $state<ReturnType<typeof Viewer>>();
  let dropping = $state(false);
  const displayListeners = new Set<(event: DisplayEvent) => void>();

  const title = $derived(viewer.current?.name ?? 'picos');
  const detail = $derived.by(() => {
    const image = viewer.current;
    if (!image) return undefined;
    const size = `${image.info.width} × ${image.info.height}`;
    if (viewer.index < 0 || viewer.entries.length < 2) return size;
    const position = t('viewer.position', {
      index: viewer.index + 1,
      total: viewer.entries.length,
    });
    return `${size}  ·  ${position}`;
  });

  async function openDialog(): Promise<void> {
    const extensions = await api.supportedExtensions();
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    if (typeof path === 'string') await viewer.openFile(path);
  }

  /** Opens a file picos was asked to open by the OS or a second launch. */
  async function openPending(): Promise<void> {
    const path = await api.takePendingOpen();
    if (path) await viewer.openPath(path);
  }

  function nextFrame(): Promise<void> {
    return new Promise((resolve) => requestAnimationFrame(() => resolve()));
  }

  function onkeydown(event: KeyboardEvent): void {
    if (hasMod(event) && event.key.toLowerCase() === 'o') {
      event.preventDefault();
      void openDialog();
      return;
    }
    if (hasMod(event) || event.altKey) return;
    switch (event.key) {
      case 'ArrowRight':
        void viewer.go(1);
        break;
      case 'ArrowLeft':
        void viewer.go(-1);
        break;
      case 'Home':
        void viewer.goTo(0);
        break;
      case 'End':
        void viewer.goTo(viewer.entries.length - 1);
        break;
      case '+':
      case '=':
        viewerView?.zoomIn();
        break;
      case '-':
        viewerView?.zoomOut();
        break;
      case '0':
        viewerView?.toggleFit();
        break;
      case '1':
        viewerView?.actualSize();
        break;
      default:
        return;
    }
    event.preventDefault();
  }

  onMount(() => {
    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === 'leave') dropping = false;
      else if (payload.type !== 'drop') dropping = true;
      else {
        dropping = false;
        const [first] = payload.paths;
        if (first) void viewer.openPath(first);
      }
    });

    // Check after listening, so a request arriving in between is not missed.
    const unlistenOpen = listen(OPEN_REQUESTED, () => void openPending()).then((stop) => {
      void openPending();
      return stop;
    });

    // The window starts hidden (window.rs) and is shown once a frame is
    // painted, so it never shows an empty page. WKWebView paints nothing for
    // a hidden window and reports the page as hidden; there the window is
    // shown first, or it would wait for the fallback in window.rs.
    void (async () => {
      const paintsWhileHidden = document.visibilityState === 'visible';
      if (!paintsWhileHidden) await getCurrentWindow().show();
      await nextFrame();
      await nextFrame();
      if (paintsWhileHidden) await getCurrentWindow().show();
      const start = await benchConfig();
      if (start && viewerView) {
        const controls = viewerView;
        void runBench(start, {
          viewer,
          controls: () => controls,
          nextDisplay: (accept) =>
            new Promise((resolve) => {
              const listener = (event: DisplayEvent) => {
                if (!accept(event)) return;
                displayListeners.delete(listener);
                resolve(event);
              };
              displayListeners.add(listener);
            }),
        });
      }
    })();

    return () => {
      void unlisten.then((stop) => stop());
      void unlistenOpen.then((stop) => stop());
    };
  });
</script>

<svelte:window {onkeydown} />

<!-- Focus returning from a native dialog must not pop a tooltip open. -->
<Tooltip.Provider delayDuration={500} ignoreNonKeyboardFocus>
  <div class="app">
    <TitleBar {title} {detail}>
      {#snippet leading()}
        <IconButton label={t('viewer.openImage')} shortcut={modLabel('O')} onclick={openDialog}>
          <FolderOpen size={16} strokeWidth={1.5} />
        </IconButton>
      {/snippet}
    </TitleBar>

    <Viewer
      bind:this={viewerView}
      {viewer}
      onopen={openDialog}
      ondisplay={(event) => displayListeners.forEach((listener) => listener(event))}
      {dropping}
    />

    {#if dropping}
      <div class="drop">
        <ImageDown size={32} strokeWidth={1.25} />
        <span>{t('viewer.dropToOpen')}</span>
      </div>
    {/if}
  </div>
</Tooltip.Provider>

<style>
  .app {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .drop {
    position: absolute;
    inset: calc(var(--titlebar-height) + var(--space-3)) var(--space-3) var(--space-3);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 2px dashed var(--accent);
    border-radius: var(--radius-sheet);
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    color: var(--accent);
    font: var(--text-callout);
    pointer-events: none;
  }
</style>
