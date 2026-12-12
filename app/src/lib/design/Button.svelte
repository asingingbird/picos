<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  interface Props extends Omit<HTMLButtonAttributes, 'class'> {
    variant?: 'primary' | 'secondary' | 'plain' | 'destructive';
    size?: 'default' | 'sm';
    children: Snippet;
  }

  let { variant = 'secondary', size = 'default', type = 'button', children, ...rest }: Props = $props();
</script>

<button {...rest} {type} class="button {variant}" class:sm={size === 'sm'}>{@render children()}</button>

<style>
  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: calc(6px * var(--ui-scale));
    height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    font: var(--text-headline);
    line-height: 1;
    white-space: nowrap;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .button :global(svg) {
    display: block;
    flex-shrink: 0;
  }

  .sm {
    height: calc(24px * var(--ui-scale));
    padding: 0 calc(9px * var(--ui-scale));
    font: var(--text-footnote);
    font-weight: 500;
  }

  .primary {
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  /* Hover and press darken the fill, never the text: lightening the fill
     would take white text below 4.5:1. */
  .primary:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent-fill), #000000 6%);
  }

  .primary:active:not(:disabled) {
    background: color-mix(in srgb, var(--accent-fill), #000000 12%);
  }

  .destructive {
    background: var(--danger-fill);
    color: var(--on-danger);
  }

  .destructive:hover:not(:disabled) {
    background: color-mix(in srgb, var(--danger-fill), #000000 6%);
  }

  .destructive:active:not(:disabled) {
    background: color-mix(in srgb, var(--danger-fill), #000000 12%);
  }

  .secondary {
    border-color: var(--border);
    background: var(--surface-raised);
    color: var(--text);
  }

  .plain {
    background: transparent;
    color: var(--accent-text);
  }

  .secondary:hover:not(:disabled) {
    border-color: var(--border-strong);
    background: var(--fill-hover);
  }

  .plain:hover:not(:disabled) {
    background: var(--fill-hover);
  }

  .secondary:active:not(:disabled),
  .plain:active:not(:disabled) {
    background: var(--fill-pressed);
  }

  .button:disabled {
    opacity: 0.4;
  }
</style>
