<script lang="ts">
  import { ArrowLeft, ArrowRight, Ellipsis, Settings } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';
  import { tick } from 'svelte';

  import { TOOL_ICONS } from '../../lib/chrome/tool-icons';
  import Button from '../../lib/design/Button.svelte';
  import Sheet from '../../lib/design/Sheet.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { api } from '../../lib/ipc/api';
  import { isMac, platform } from '../../lib/platform';
  import { settings } from '../../lib/settings.svelte';
  import { ACTIONS, actionSpec, chordLabel, type ActionId } from '../../lib/shortcuts';
  import {
    barLayout,
    placeTool,
    removeTool,
    shelfTools,
    stepTool,
    type TitleBarLayout,
    type TitleBarSide,
  } from '../../lib/title-bar';

  interface Props {
    open: boolean;
  }

  let { open = $bindable() }: Props = $props();

  const uid = $props.id();
  /** How far the pointer moves, in pixels, before a press becomes a drag. */
  const DRAG_START = 4;
  /**
   * How long after focus moves a change is announced: the focus is spoken first, and words put in the live
   * region at the same moment can be cut off by it.
   */
  const SAY_AFTER_MS = 100;

  const offered = (id: ActionId) => ACTIONS.some((action) => action.id === id);
  const label = (id: ActionId) => t(actionSpec(id).label);
  const layout = $derived(barLayout(settings.value.titleBar, offered));
  const shelf = $derived(shelfTools(layout, offered));
  const hint = $derived(
    t('titleBar.keys', {
      move: `${chordLabel('Alt+ArrowLeft')} ${chordLabel('Alt+ArrowRight')}`,
      remove: chordLabel(isMac ? 'Backspace' : 'Delete'),
    }),
  );

  let body = $state<HTMLElement>();
  let bar = $state<HTMLElement>();
  let shelfList = $state<HTMLElement>();
  /** The bar button and shelf tool reached with Tab; arrow keys move between the others. */
  let barFocus = $state<ActionId | null>(null);
  let shelfFocus = $state<ActionId | null>(null);
  /** Shelf tool waiting for the user to choose Left or Right side placement. */
  let choosingSide = $state<ActionId | null>(null);
  /** What a screen reader hears after a change made from the keyboard, in the live region. */
  let announcement = $state('');
  /** Counts `say` calls, so one still waiting gives way to a newer one. */
  let saying = 0;

  /** Where a drop would go, with the line that shows it, in pixels from the bar's corner. */
  interface Place {
    side: TitleBarSide;
    index: number;
    line: { left: number; top: number; height: number };
  }
  type Target = Place | 'remove' | null;
  interface Drag {
    id: ActionId;
    fromBar: boolean;
    startX: number;
    startY: number;
    x: number;
    y: number;
    moving: boolean;
    target: Target;
  }
  let drag = $state<Drag | null>(null);
  /** Ends a drag's window listeners. */
  let stopDrag: (() => void) | null = null;
  /** Set as a drag ends, so the click that follows it does not also add the tool. */
  let dragged = false;

  $effect(() => () => stopDrag?.());

  const ghost = $derived.by(() => {
    if (!drag?.moving || !body) return null;
    const box = body.getBoundingClientRect();
    return { id: drag.id, left: drag.x - box.left, top: drag.y - box.top, removing: drag.target === 'remove' };
  });
  const line = $derived(drag?.moving && drag.target && drag.target !== 'remove' ? drag.target.line : null);
  const tabStop = $derived(
    barFocus && (layout.leading.includes(barFocus) || layout.trailing.includes(barFocus))
      ? barFocus
      : (layout.leading[0] ?? layout.trailing[0]),
  );
  const shelfStop = $derived(shelfFocus && shelf.includes(shelfFocus) ? shelfFocus : shelf[0]);

  function save(next: TitleBarLayout): void {
    settings.update({ titleBar: next });
  }

  /**
   * Where the pointer would put the dragged tool: a place on one side of the
   * title, off the bar (removing a tool dragged from it), or nowhere. The
   * buttons stay put while dragging, as the PDF sheet's rows do, so a place
   * depends only on the pointer.
   */
  function targetAt(x: number, y: number, current: Drag): Target {
    if (!bar) return null;
    const box = bar.getBoundingClientRect();
    if (x < box.left || x > box.right || y < box.top - box.height || y > box.bottom + box.height) {
      return current.fromBar ? 'remove' : null;
    }
    const side: TitleBarSide = x < box.left + box.width / 2 ? 'leading' : 'trailing';
    const zone = bar.querySelector<HTMLElement>(`[data-side="${side}"]`);
    if (!zone) return null;
    const zoneBox = zone.getBoundingClientRect();
    // Within the side's lines, so a pointer just above or below the bar reads as on it.
    const row = Math.min(Math.max(y, zoneBox.top + 1), zoneBox.bottom - 1);
    const others = [...zone.querySelectorAll<HTMLElement>('[data-tool]')]
      .filter((element) => element.dataset.tool !== current.id)
      .map((element) => element.getBoundingClientRect());
    // Those before the pointer in reading order, so a side that wraps onto two lines works too.
    const index = others.filter((rect) => rect.bottom < row || (rect.top <= row && rect.left + rect.width / 2 < x)).length;
    const gap = parseFloat(getComputedStyle(zone).columnGap) || 0;
    const next = others[index];
    const previous = others[index - 1];
    const edge = next
      ? { x: next.left - gap / 2, top: next.top, height: next.height }
      : previous
        ? { x: previous.right + gap / 2, top: previous.top, height: previous.height }
        : { x: side === 'leading' ? zoneBox.left + gap : zoneBox.right - gap, top: box.top + box.height * 0.2, height: box.height * 0.6 };
    return { side, index, line: { left: edge.x - box.left, top: edge.top - box.top, height: edge.height } };
  }

  function startDrag(event: PointerEvent, id: ActionId, fromBar: boolean): void {
    if (event.button !== 0 || drag) return;
    const pointer = event.pointerId;
    drag = { id, fromBar, startX: event.clientX, startY: event.clientY, x: event.clientX, y: event.clientY, moving: false, target: null };
    // The window follows the pointer: the pressed button can leave the page as the tool moves.
    const onmove = (move: PointerEvent) => {
      if (!drag || move.pointerId !== pointer) return;
      const moving = drag.moving || Math.hypot(move.clientX - drag.startX, move.clientY - drag.startY) > DRAG_START;
      drag = { ...drag, moving, x: move.clientX, y: move.clientY, target: moving ? targetAt(move.clientX, move.clientY, drag) : null };
    };
    // Where the pointer is let go decides, not the last move seen: Chromium
    // sends moves once a frame, so a quick drag can end before its last one.
    const onup = (up: PointerEvent) => {
      if (up.pointerId !== pointer || !drag) return;
      const done = drag;
      const moving = done.moving || Math.hypot(up.clientX - done.startX, up.clientY - done.startY) > DRAG_START;
      const target = moving ? targetAt(up.clientX, up.clientY, done) : null;
      stop();
      if (!moving) return;
      dragged = true;
      setTimeout(() => (dragged = false));
      if (target === 'remove') save(removeTool(layout, done.id));
      else if (target) save(placeTool(layout, done.id, target.side, target.index));
    };
    const stop = () => {
      drag = null;
      stopDrag = null;
      window.removeEventListener('pointermove', onmove);
      window.removeEventListener('pointerup', onup);
      window.removeEventListener('pointercancel', stop);
    };
    window.addEventListener('pointermove', onmove);
    window.addEventListener('pointerup', onup);
    window.addEventListener('pointercancel', stop);
    stopDrag = stop;
  }

  /**
   * Tells a screen reader what a change made from the keyboard did, once `focusing` has moved focus to where
   * the change left it. The region empties at once, so the same words twice are spoken twice. WebKitGTK sends
   * nothing when a live region changes, so on Linux the Rust side announces the words instead.
   */
  function say(text: string, focusing: Promise<unknown>): void {
    announcement = '';
    const turn = ++saying;
    void focusing.then(() =>
      setTimeout(() => {
        if (turn !== saying) return;
        if (platform === 'linux') void api.announce(text).catch(() => {});
        else announcement = text;
      }, SAY_AFTER_MS),
    );
  }

  /** Opens the small Left / Right placement panel when a shelf tool is clicked. */
  function askSide(id: ActionId): void {
    if (dragged) return;
    choosingSide = choosingSide === id ? null : id;
  }

  /** Places the chosen shelf tool onto the leading (left) or trailing (right) side. */
  function addToSide(id: ActionId, side: TitleBarSide): void {
    const index = shelf.indexOf(id);
    const next = shelf[index + 1] ?? shelf[index - 1] ?? null;
    const at = side === 'leading' ? layout.leading.length : layout.trailing.length;
    save(placeTool(layout, id, side, at));
    choosingSide = null;
    shelfFocus = next;
    say(
      t('titleBar.added', { tool: label(id) }),
      tick().then(() => {
        if (next) shelfList?.querySelector<HTMLElement>(`[data-shelf-tool="${next}"]`)?.focus();
      }),
    );
  }

  function onchooserkey(event: KeyboardEvent): void {
    if (!choosingSide) return;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      event.stopImmediatePropagation();
      addToSide(choosingSide, 'leading');
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      event.stopImmediatePropagation();
      addToSide(choosingSide, 'trailing');
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopImmediatePropagation();
      const back = choosingSide;
      choosingSide = null;
      void tick().then(() => shelfList?.querySelector<HTMLElement>(`[data-shelf-tool="${back}"]`)?.focus());
    }
  }

  // Intercept side-chooser Escape/Arrows in capture phase on document so Escape
  // closes only the side chooser (not the entire Sheet via Bits UI) and Arrows
  // do not also fire onshelfkey/onbarkey (#55).
  $effect(() => {
    if (!choosingSide) return;
    document.addEventListener('keydown', onchooserkey, { capture: true });
    return () => document.removeEventListener('keydown', onchooserkey, { capture: true });
  });

  async function focusTool(id: ActionId): Promise<void> {
    await tick();
    bar?.querySelector<HTMLElement>(`[data-tool="${id}"]`)?.focus();
  }

  /** The bar's keys: arrows move between buttons, Alt and an arrow moves one, Delete removes one. */
  function onbarkey(event: KeyboardEvent, id: ActionId): void {
    const order = [...layout.leading, ...layout.trailing];
    const at = order.indexOf(id);
    const by = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
    if (by !== 0 && event.altKey) {
      event.preventDefault();
      const next = stepTool(layout, id, by);
      save(next);
      const side: TitleBarSide = next.leading.includes(id) ? 'leading' : 'trailing';
      say(
        t('titleBar.moved', {
          tool: label(id),
          position: next[side].indexOf(id) + 1,
          side: t(`titleBar.side.${side}`),
        }),
        focusTool(id),
      );
    } else if (by !== 0) {
      event.preventDefault();
      const other = order[at + by];
      if (other) void focusTool(other);
    } else if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      const neighbor = order[at + 1] ?? order[at - 1];
      save(removeTool(layout, id));
      say(
        t('titleBar.removed', { tool: label(id) }),
        neighbor
          ? focusTool(neighbor)
          : tick().then(() => shelfList?.querySelector<HTMLElement>('[data-shelf-tool]')?.focus()),
      );
    }
  }

  /** Arrow keys on the shelf: the previous or next tool, in reading order. */
  const SHELF_STEPS: Readonly<Record<string, -1 | 1>> = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 };

  function onshelfkey(event: KeyboardEvent, id: ActionId): void {
    const by = SHELF_STEPS[event.key];
    if (!by) return;
    event.preventDefault();
    const other = shelf[shelf.indexOf(id) + by];
    if (other) shelfList?.querySelector<HTMLElement>(`[data-shelf-tool="${other}"]`)?.focus();
  }
</script>

{#snippet icon(id: ActionId, size: number)}
  {@const Icon = TOOL_ICONS[id]}
  {#if Icon}<Icon {size} strokeWidth={1.5} />{/if}
{/snippet}

{#snippet side(name: TitleBarSide)}
  <div class="side {name}" data-side={name} role="group" aria-label={t(`titleBar.sideName.${name}`)}>
    {#each layout[name] as id (id)}
      <Tooltip.Root>
        <Tooltip.Trigger
          class="tool{drag?.moving && drag.id === id ? (drag.target === 'remove' ? ' removing' : ' dragging') : ''}"
          data-tool={id}
          tabindex={id === tabStop ? 0 : -1}
          aria-label={label(id)}
          aria-describedby="{uid}-keys"
          onpointerdown={(event: PointerEvent) => startDrag(event, id, true)}
          onfocus={() => (barFocus = id)}
          onkeydown={(event: KeyboardEvent) => onbarkey(event, id)}
        >
          {@render icon(id, 16)}
        </Tooltip.Trigger>
        <TooltipContent text={label(id)} />
      </Tooltip.Root>
    {/each}
  </div>
{/snippet}

<!-- Customize Title Bar (DESIGN.md §7.2): the bar as it will look, and a
     shelf of the tools it does not hold. Changes apply as they are made.
     Only the shelf scrolls, so the bar stays in view for a tool dragged
     from anywhere on it. -->
<Sheet bind:open title={t('titleBar.title')} closeLabel={t('titleBar.done')} width="calc(720px * var(--ui-scale))">
  <div class="body" bind:this={body}>
    <p class="note">{t('titleBar.intro')}</p>

    <div class="bar" bind:this={bar}>
      <span class="fixed-edge start" aria-hidden="true"><Settings size={16} strokeWidth={1.5} /></span>
      {@render side('leading')}
      <span class="bar-divider" aria-hidden="true"></span>
      <span class="title">picos</span>
      <span class="bar-divider" aria-hidden="true"></span>
      {@render side('trailing')}
      <span class="fixed-edge end" aria-hidden="true"><Ellipsis size={16} strokeWidth={1.5} /></span>
      {#if line}
        <span class="line" style:left="{line.left}px" style:top="{line.top}px" style:height="{line.height}px"></span>
      {/if}
    </div>
    <p class="note" id="{uid}-keys">{hint}</p>

    {#if choosingSide}
      {@const picked = choosingSide}
      <div class="side-chooser" role="dialog" aria-label={t('titleBar.chooseSide', { tool: label(picked) })}>
        <span class="side-chooser-icon">{@render icon(picked, 16)}</span>
        <span class="side-chooser-text">{t('titleBar.chooseSide', { tool: label(picked) })}</span>
        <div class="side-chooser-actions">
          <Button size="sm" onclick={() => addToSide(picked, 'leading')}>
            <ArrowLeft size={14} strokeWidth={1.5} />
            {t('titleBar.placeLeft')}
          </Button>
          <Button size="sm" onclick={() => addToSide(picked, 'trailing')}>
            {t('titleBar.placeRight')}
            <ArrowRight size={14} strokeWidth={1.5} />
          </Button>
          <Button variant="plain" size="sm" onclick={() => (choosingSide = null)}>{t('edit.cancel')}</Button>
        </div>
      </div>
    {/if}

    <section class="tools" aria-labelledby="{uid}-shelf">
      <h3 id="{uid}-shelf">{t('titleBar.shelf')}</h3>
      {#if shelf.length === 0}
        <p class="note">{t('titleBar.shelfEmpty')}</p>
      {:else}
        <div class="shelf" bind:this={shelfList}>
          {#each shelf as id (id)}
            <button
              type="button"
              class="shelf-tool"
              class:selected={choosingSide === id}
              class:placeholder={drag?.moving && drag.id === id && drag.target !== null}
              data-shelf-tool={id}
              tabindex={id === shelfStop ? 0 : -1}
              onpointerdown={(event) => startDrag(event, id, false)}
              onfocus={() => (shelfFocus = id)}
              onkeydown={(event) => onshelfkey(event, id)}
              onclick={() => askSide(id)}
            >
              <span class="shelf-icon">{@render icon(id, 18)}</span>
              <span class="shelf-label">{label(id)}</span>
            </button>
          {/each}
        </div>
      {/if}
    </section>

    {#if ghost}
      <div class="ghost" class:removing={ghost.removing} style:left="{ghost.left}px" style:top="{ghost.top}px">
        {@render icon(ghost.id, 16)}
      </div>
    {/if}
    <p class="announce" role="status" aria-live="polite" aria-atomic="true">{announcement}</p>
  </div>

  <footer>
    <span class="note">{t('titleBar.narrow')}</span>
    <span class="spacer"></span>
    <Button disabled={settings.value.titleBar === null} onclick={() => settings.update({ titleBar: null })}>
      {t('titleBar.restore')}
    </Button>
    <Button variant="primary" onclick={() => (open = false)}>{t('titleBar.done')}</Button>
  </footer>
</Sheet>

<style>
  .body {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    overflow: hidden;
    padding: var(--space-4) var(--space-5);
    user-select: none;
  }

  /* Takes the height the window leaves below the bar; the shelf scrolls in it. */
  .tools {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  /* The title bar as the window shows it, buttons on both sides of the title. */
  .bar {
    position: relative;
    display: flex;
    align-items: stretch;
    min-height: var(--titlebar-height);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--bg);
    box-shadow: var(--shadow-floating);
  }

  .side {
    display: flex;
    flex: 1 1 0;
    flex-wrap: wrap;
    align-content: center;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
    padding: var(--space-1) var(--space-2);
  }

  .side.trailing {
    justify-content: flex-end;
  }

  .title {
    flex: 0 1 auto;
    align-self: center;
    max-width: 35%;
    overflow: hidden;
    padding: 0 var(--space-3);
    color: var(--text);
    font: var(--text-headline);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar-divider {
    flex: none;
    align-self: center;
    width: 1px;
    height: calc(18px * var(--ui-scale));
    background: var(--border-strong);
  }

  .fixed-edge {
    display: grid;
    flex: none;
    place-items: center;
    align-self: center;
    width: var(--control-height);
    height: var(--control-height);
    color: var(--text-tertiary);
  }

  .fixed-edge.start {
    margin-left: var(--space-2);
  }

  .fixed-edge.end {
    margin-right: var(--space-2);
  }

  .side-chooser {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border: 1px solid color-mix(in srgb, var(--accent) 30%, var(--border));
    border-radius: var(--radius-card);
    background: var(--surface-card);
    box-shadow: var(--shadow-pill);
  }

  .side-chooser-icon {
    display: grid;
    place-items: center;
    color: var(--accent-text);
  }

  .side-chooser-text {
    flex: 1;
    min-width: calc(140px * var(--ui-scale));
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .side-chooser-actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  /* bits-ui renders the trigger, so these reach it from the side. */
  .side :global(.tool) {
    display: grid;
    place-items: center;
    width: var(--control-height);
    height: var(--control-height);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    cursor: grab;
    touch-action: none;
  }

  .side :global(.tool:hover) {
    background: var(--fill-hover);
  }

  /* The dragged button stays where it was, faint, and fainter where letting go removes it. */
  .side :global(.tool.dragging) {
    opacity: 0.35;
  }

  .side :global(.tool.removing) {
    opacity: 0.15;
  }

  /* Where a dragged tool would land. */
  .line {
    position: absolute;
    width: 2px;
    border-radius: 1px;
    background: var(--accent);
    transform: translateX(-50%);
    pointer-events: none;
  }

  h3 {
    margin: 0;
    color: var(--text);
    font: var(--text-headline);
  }

  /* Reserve gutter + right padding so the scrollbar never overlaps tool highlights. */
  .shelf {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(96px * var(--ui-scale)), 1fr));
    gap: var(--space-2);
    min-height: 0;
    margin-top: var(--space-2);
    padding: var(--space-1) calc(var(--space-3) + 4px) var(--space-1) var(--space-1);
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .shelf-tool {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-2) var(--space-1);
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: none;
    color: var(--text);
    cursor: grab;
    touch-action: none;
  }

  .shelf-tool:hover {
    background: var(--fill-hover);
  }

  .shelf-tool.selected {
    border-color: color-mix(in srgb, var(--accent) 32%, transparent);
    background: var(--accent-soft);
  }

  .shelf-tool.placeholder {
    opacity: 0.35;
  }

  .shelf-icon {
    display: grid;
    place-items: center;
    width: calc(36px * var(--ui-scale));
    height: calc(36px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-card);
    box-shadow: var(--shadow-pill);
  }

  .shelf-label {
    font: var(--text-caption);
    text-align: center;
  }

  /* The tool under the pointer while it is dragged; faded where letting go removes it. */
  .ghost {
    position: absolute;
    z-index: 1;
    display: grid;
    place-items: center;
    width: var(--control-height);
    height: var(--control-height);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    pointer-events: none;
    transform: translate(-50%, -50%);
  }

  .ghost.removing {
    opacity: 0.5;
  }

  .announce {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5);
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  .spacer {
    flex: 1;
  }
</style>
