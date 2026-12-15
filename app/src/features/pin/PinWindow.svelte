<script lang="ts">
  import { PhysicalPosition, PhysicalSize } from '@tauri-apps/api/dpi';
  import { listen } from '@tauri-apps/api/event';
  import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu } from '@tauri-apps/api/menu';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onDestroy, onMount } from 'svelte';

  import { t, type MessageKey } from '../../lib/i18n/index.svelte';
  import { api, PIN_RELEASED, type PinInfo } from '../../lib/ipc/api';
  import { fullUrl } from '../../lib/ipc/protocol';
  import { isMac } from '../../lib/platform';
  import { anchoredPosition, clampScale, OPACITIES, sizeAt, wheelOpacity, wheelScale, type Point } from './pin';

  const win = getCurrentWindow();
  let info = $state<PinInfo | null>(null);
  /** Screen pixels per image pixel. */
  let scale = 1;
  let opacity = $state(1);
  let clickThrough = $state(false);
  let focused = $state(true);
  let badge = $state<string | null>(null);
  let badgeTimer: ReturnType<typeof setTimeout> | undefined;
  let menu: Menu | null = null;
  let opacityItems: CheckMenuItem[] = [];
  let clickThroughItem: CheckMenuItem | null = null;
  /** Window moves and resizes, one after another, so fast scrolling never interleaves them. */
  let queue: Promise<void> = Promise.resolve();
  const unlisten: Promise<() => void>[] = [];

  /** How long a zoom, opacity, or copy message stays; the click-through one stays longer. */
  const BADGE_MS = 1000;
  const NOTE_MS = 3500;

  function tell(text: string, ms = BADGE_MS): void {
    clearTimeout(badgeTimer);
    badge = text;
    badgeTimer = setTimeout(() => (badge = null), ms);
  }

  const percent = (value: number) => t('pin.percent', { percent: Math.round(value * 100) });

  onMount(() => {
    api.pinInfo().then(
      (pin) => {
        info = pin;
        scale = pin.scale;
        void buildMenu();
      },
      () => void win.close(),
    );
    unlisten.push(
      listen(PIN_RELEASED, () => {
        clickThrough = false;
        void clickThroughItem?.setChecked(false);
        tell(t('pin.clickThroughOff'), NOTE_MS);
      }),
      win.onFocusChanged(({ payload }) => (focused = payload)),
    );
  });

  onDestroy(() => {
    clearTimeout(badgeTimer);
    for (const stop of unlisten) void stop.then((off) => off());
  });

  /** Scales the pin via `compute(currentScale)`, keeping the image point under `anchor` in place (#55). */
  function zoomTo(compute: (current: number) => number, anchor?: Point): void {
    const pin = info;
    if (!pin) return;
    queue = queue
      .then(async () => {
        const to = clampScale(compute(scale), pin.width, pin.height);
        if (to === scale) return;
        const ratio = window.devicePixelRatio;
        const size = sizeAt(pin.width, pin.height, scale);
        const at = anchor ? { x: anchor.x * ratio, y: anchor.y * ratio } : { x: size.width / 2, y: size.height / 2 };
        const position = await win.outerPosition();
        const place = anchoredPosition(position, at, scale, to);
        const resized = sizeAt(pin.width, pin.height, to);
        scale = to;
        await win.setSize(new PhysicalSize(resized.width, resized.height));
        await win.setPosition(new PhysicalPosition(place.x, place.y));
        tell(percent(to));
      })
      .catch(() => {});
  }

  function setOpacity(value: number): void {
    opacity = value;
    opacityItems.forEach((item, index) => void item.setChecked(OPACITIES[index] === value));
    tell(t('pin.opacityValue', { percent: Math.round(value * 100) }));
  }

  async function setClickThrough(on: boolean): Promise<void> {
    await api.setPinClickThrough(on);
    clickThrough = on;
    void clickThroughItem?.setChecked(on);
    if (on) tell(t('pin.clickThroughOn'), NOTE_MS);
  }

  async function copy(): Promise<void> {
    if (!info) return;
    try {
      await api.copyImage(info.image);
      tell(t('pin.copied'));
    } catch {
      tell(t('pin.copyFailed'));
    }
  }

  function close(): void {
    void win.close();
  }

  async function buildMenu(): Promise<void> {
    const item = (text: MessageKey, action: () => void) => MenuItem.new({ text: t(text), action });
    opacityItems = await Promise.all(
      OPACITIES.map((value) =>
        CheckMenuItem.new({ text: percent(value), checked: value === opacity, action: () => setOpacity(value) }),
      ),
    );
    clickThroughItem = await CheckMenuItem.new({
      text: t('pin.clickThrough'),
      checked: false,
      action: () => void setClickThrough(!clickThrough),
    });
    menu = await Menu.new({
      items: [
        await item('pin.copy', () => void copy()),
        await item('pin.actualSize', () => zoomTo(() => 1)),
        await Submenu.new({ text: t('pin.opacity'), items: opacityItems }),
        clickThroughItem,
        await PredefinedMenuItem.new({ item: 'Separator' }),
        await item('pin.close', close),
      ],
    });
  }

  function onpointerdown(event: PointerEvent): void {
    if (event.button === 0) void win.startDragging();
  }

  function oncontextmenu(event: MouseEvent): void {
    event.preventDefault();
    void menu?.popup();
  }

  function onwheel(event: WheelEvent): void {
    event.preventDefault();
    if (isMac ? event.metaKey : event.ctrlKey) {
      const next = wheelOpacity(opacity, event.deltaY);
      if (next !== opacity) setOpacity(next);
    } else {
      zoomTo((current) => wheelScale(current, event.deltaY), { x: event.clientX, y: event.clientY });
    }
  }

  function onkeydown(event: KeyboardEvent): void {
    const mod = isMac ? event.metaKey : event.ctrlKey;
    if (event.key === 'Escape' || (mod && event.key.toLowerCase() === 'w')) close();
    else if (mod && event.key.toLowerCase() === 'c') void copy();
    else if (event.key === '1') zoomTo(() => 1);
    else if (event.key === '+' || event.key === '=') zoomTo((current) => current * 1.25);
    else if (event.key === '-') zoomTo((current) => current / 1.25);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window {onkeydown} />

<!-- A pin (DESIGN.md §6.5): drag to move, scroll to zoom, Ctrl or ⌘ + scroll to fade, right-click for more. -->
<div
  class="pin"
  class:focused
  class:through={clickThrough}
  role="img"
  aria-label={t('action.pin')}
  {onpointerdown}
  {oncontextmenu}
  {onwheel}
>
  {#if info}
    <img
      src={fullUrl(info.image)}
      alt=""
      draggable="false"
      style:opacity
      onload={() => void api.showPin()}
      onerror={close}
    />
  {/if}
  {#if badge}
    <div class="badge" role="status">{badge}</div>
  {/if}
</div>

<style>
  :global(html.pin-window),
  :global(html.pin-window body) {
    overflow: hidden;
    background: transparent;
  }

  .pin {
    position: fixed;
    inset: 0;
    cursor: grab;
    user-select: none;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
  }

  /* A hairline tells the pin from the screen behind it; the accent marks the one with the keyboard. */
  .pin::after {
    position: absolute;
    inset: 0;
    box-shadow: inset 0 0 0 1px rgba(128, 128, 128, 0.55);
    content: '';
    pointer-events: none;
  }

  .pin.focused::after {
    box-shadow: inset 0 0 0 1px var(--accent);
  }

  .pin.through::after {
    box-shadow: inset 0 0 0 1px rgba(128, 128, 128, 0.3);
  }

  .badge {
    position: absolute;
    top: 50%;
    left: 50%;
    max-width: calc(100% - 16px);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-pill);
    background: rgba(28, 28, 30, 0.78);
    color: #fff;
    font: var(--text-footnote);
    text-align: center;
    transform: translate(-50%, -50%);
    pointer-events: none;
  }
</style>
