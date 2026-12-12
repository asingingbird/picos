<script lang="ts">
  import { Tooltip } from 'bits-ui';
  import type { Snippet } from 'svelte';

  import TooltipContent from './TooltipContent.svelte';

  interface Props {
    /** Accessible name, also shown as the tooltip. */
    label: string;
    shortcut?: string;
    disabled?: boolean;
    tooltipSide?: 'top' | 'bottom' | 'left' | 'right';
    /** Makes it a toggle button: on shows an accent icon on an accent tint. */
    pressed?: boolean;
    /** Circular hit target for floating pill bars like the HUD. */
    shape?: 'default' | 'round';
    onclick?: (event: MouseEvent) => void;
    /** The icon. */
    children: Snippet;
  }

  let {
    label,
    shortcut,
    disabled = false,
    tooltipSide = 'bottom',
    pressed,
    shape = 'default',
    onclick,
    children,
  }: Props = $props();
</script>

<Tooltip.Root>
  <Tooltip.Trigger {disabled} {onclick} aria-label={label} aria-pressed={pressed}>
    {#snippet child({ props })}
      <button {...props} type="button" class="icon-button" class:pressed class:round={shape === 'round'}>
        {@render children()}
      </button>
    {/snippet}
  </Tooltip.Trigger>
  <TooltipContent text={label} {shortcut} side={tooltipSide} />
</Tooltip.Root>

<style>
  .icon-button {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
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

  .icon-button:hover:not(:disabled) {
    background: var(--fill-hover);
    color: var(--text);
  }

  .icon-button:active:not(:disabled) {
    background: var(--fill-pressed);
  }

  .icon-button:disabled {
    color: var(--text-tertiary);
  }

  .round {
    border-radius: var(--radius-pill);
  }

  .pressed,
  .pressed:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .pressed:active:not(:disabled) {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }

  /* The icon follows the UI scale; Lucide's size attributes do not. */
  .icon-button :global(svg) {
    display: block;
    width: var(--icon-size);
    height: var(--icon-size);
  }
</style>
