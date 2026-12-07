<script lang="ts">
  import { ChevronLeft, ChevronRight, Expand, Scan, ZoomIn, ZoomOut } from '@lucide/svelte';
  import { Tooltip } from 'bits-ui';

  import IconButton from '../../lib/design/IconButton.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t } from '../../lib/i18n/index.svelte';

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
    onhoverchange,
  }: Props = $props();

  const icon = { size: 16, strokeWidth: 1.5 };
</script>

<div
  class="hud"
  class:visible
  role="toolbar"
  tabindex="-1"
  onpointerenter={() => onhoverchange(true)}
  onpointerleave={() => onhoverchange(false)}
>
  <IconButton label={t('viewer.previous')} shortcut="←" tooltipSide="top" disabled={!canPrevious} onclick={onprevious}>
    <ChevronLeft {...icon} />
  </IconButton>
  <span class="separator"></span>
  <IconButton label={t('viewer.zoomOut')} shortcut="−" tooltipSide="top" onclick={onzoomout}>
    <ZoomOut {...icon} />
  </IconButton>
  <Tooltip.Root>
    <Tooltip.Trigger onclick={ontogglezoom} aria-label={t('viewer.zoomLevel', { percent: zoomPercent })}>
      {#snippet child({ props })}
        <button {...props} type="button" class="readout tabular">{zoomPercent}%</button>
      {/snippet}
    </Tooltip.Trigger>
    <TooltipContent text={t('viewer.actualSize')} shortcut="1" side="top" />
  </Tooltip.Root>
  <IconButton label={t('viewer.zoomIn')} shortcut="+" tooltipSide="top" onclick={onzoomin}>
    <ZoomIn {...icon} />
  </IconButton>
  <IconButton label={fitted ? t('viewer.fill') : t('viewer.fit')} shortcut="0" tooltipSide="top" onclick={ontogglefit}>
    {#if fitted}<Expand {...icon} />{:else}<Scan {...icon} />{/if}
  </IconButton>
  <span class="separator"></span>
  <IconButton label={t('viewer.next')} shortcut="→" tooltipSide="top" disabled={!canNext} onclick={onnext}>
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
    transform: translate(-50%, 6px);
    transition:
      opacity var(--duration-medium) var(--ease),
      transform var(--duration-medium) var(--ease);
  }

  .visible {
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
    min-width: 52px;
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    transition: background-color var(--duration-fast) var(--ease);
  }

  .readout:hover {
    background: var(--fill-hover);
  }

  .readout:active {
    background: var(--fill-pressed);
  }
</style>
