<script lang="ts">
  import { ChevronLeft, ChevronRight, Expand, RotateCw, Scan, ZoomIn, ZoomOut } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';
  import { tick } from 'svelte';

  import IconButton from '../../lib/design/IconButton.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel, type ActionId } from '../../lib/shortcuts';

  interface Props {
    visible: boolean;
    zoomPercent: number;
    canPrevious: boolean;
    canNext: boolean;
    onprevious: () => void;
    onnext: () => void;
    onzoomin: () => void;
    onzoomout: () => void;
    /** The image fits the window, so the fit button fills it instead. */
    fitted: boolean;
    /** Fits the image, or fills the window when it already fits. */
    ontogglefit: () => void;
    /** Toggles between fit and 100 %. */
    ontogglezoom: () => void;
    /** Jumps directly to `percent` % when the user right-clicks the readout and types a number. */
    onzoompercent?: (percent: number) => void;
    /** Turns the view a quarter clockwise. */
    onturn: () => void;
    /** Off while an edit tool holds the image. */
    canTurn: boolean;
    onhoverchange: (hovering: boolean) => void;
  }

  let {
    visible,
    zoomPercent,
    canPrevious,
    canNext,
    onprevious,
    onnext,
    onzoomin,
    onzoomout,
    fitted,
    ontogglefit,
    ontogglezoom,
    onzoompercent,
    onturn,
    canTurn,
    onhoverchange,
  }: Props = $props();

  const icon = { size: 16, strokeWidth: 1.5 };
  const key = (id: ActionId) => shortcutLabel(id, settings.value.shortcuts);

  let editingZoom = $state(false);
  let draftZoom = $state('');
  let zoomInput = $state<HTMLInputElement>();

  async function openZoomInput(event: MouseEvent): Promise<void> {
    if (!onzoompercent) return;
    event.preventDefault();
    event.stopPropagation();
    draftZoom = String(zoomPercent);
    editingZoom = true;
    await tick();
    zoomInput?.focus();
    zoomInput?.select();
  }

  function commitZoom(): void {
    if (!editingZoom) return;
    editingZoom = false;
    const parsed = Number.parseFloat(draftZoom.replace(/%/g, '').replace(',', '.').trim());
    if (Number.isFinite(parsed) && parsed > 0) onzoompercent?.(parsed);
  }

  function onzoomkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      commitZoom();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      editingZoom = false;
    }
  }
</script>

<div
  class="hud"
  class:visible={visible || editingZoom}
  role="toolbar"
  tabindex="-1"
  onpointerenter={() => onhoverchange(true)}
  onpointerleave={() => onhoverchange(false)}
>
  <IconButton shape="round" label={t('viewer.previous')} shortcut={key('previous')} tooltipSide="top" disabled={!canPrevious} onclick={onprevious}>
    <ChevronLeft {...icon} />
  </IconButton>
  <span class="separator"></span>
  <IconButton shape="round" label={t('viewer.zoomOut')} shortcut={key('zoomOut')} tooltipSide="top" onclick={onzoomout}>
    <ZoomOut {...icon} />
  </IconButton>
  {#if editingZoom}
    <input
      bind:this={zoomInput}
      type="text"
      inputmode="decimal"
      class="readout-input tabular"
      aria-label={t('viewer.zoomInput')}
      bind:value={draftZoom}
      onkeydown={onzoomkeydown}
      onblur={commitZoom}
      onpointerdown={(event) => event.stopPropagation()}
    />
  {:else}
    <Tooltip.Root>
      <Tooltip.Trigger
        onclick={ontogglezoom}
        oncontextmenu={openZoomInput}
        aria-label={t('viewer.zoomLevel', { percent: zoomPercent })}
      >
        {#snippet child({ props })}
          <button {...props} type="button" class="readout tabular">{zoomPercent}%</button>
        {/snippet}
      </Tooltip.Trigger>
      <TooltipContent text={t('viewer.zoomTooltip')} shortcut={key('actualSize')} side="top" />
    </Tooltip.Root>
  {/if}
  <IconButton shape="round" label={t('viewer.zoomIn')} shortcut={key('zoomIn')} tooltipSide="top" onclick={onzoomin}>
    <ZoomIn {...icon} />
  </IconButton>
  <IconButton shape="round" label={fitted ? t('viewer.fill') : t('viewer.fit')} shortcut={key('fit')} tooltipSide="top" onclick={ontogglefit}>
    {#if fitted}<Expand {...icon} />{:else}<Scan {...icon} />{/if}
  </IconButton>
  <IconButton
    shape="round"
    label={t('action.rotateRight')}
    shortcut={key('rotateRight')}
    tooltipSide="top"
    disabled={!canTurn}
    onclick={onturn}
  >
    <RotateCw {...icon} />
  </IconButton>
  <span class="separator"></span>
  <IconButton shape="round" label={t('viewer.next')} shortcut={key('next')} tooltipSide="top" disabled={!canNext} onclick={onnext}>
    <ChevronRight {...icon} />
  </IconButton>
</div>

<style>
  .hud {
    position: absolute;
    left: 50%;
    bottom: var(--space-5);
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    opacity: 0;
    pointer-events: none;
    transform: translate(-50%, calc(6px * var(--motion)));
    transition:
      opacity var(--duration-medium) var(--ease),
      transform var(--duration-medium) var(--ease);
  }

  /* Keyboard focus inside shows it too, so a focused control is never
     invisible. The buttons belong to IconButton, hence `:global`. */
  .visible,
  .hud:has(:global(:focus-visible)) {
    opacity: 1;
    pointer-events: auto;
    transform: translate(-50%, 0);
  }

  .separator {
    width: 1px;
    height: 16px;
    margin: 0 var(--space-1);
    background: var(--border);
  }

  .readout {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: calc(52px * var(--ui-scale));
    height: calc(var(--control-height) - 4px);
    padding: 0 calc(10px * var(--ui-scale));
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-pill);
    background: var(--surface-well);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 600;
    line-height: 1;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease);
  }

  .readout:hover {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  .readout:active {
    background: var(--fill-pressed);
  }

  .readout-input {
    width: calc(60px * var(--ui-scale));
    height: calc(var(--control-height) - 4px);
    padding: 0 calc(8px * var(--ui-scale));
    border: 1px solid var(--accent-text);
    border-radius: var(--radius-pill);
    background: var(--surface-card);
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 600;
    text-align: center;
    outline: none;
  }
</style>
