<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  interface Props extends Omit<HTMLButtonAttributes, 'class'> {
    variant?: 'primary' | 'secondary' | 'plain' | 'destructive';
    children: Snippet;
  }

  let { variant = 'secondary', type = 'button', children, ...rest }: Props = $props();
</script>

<button {...rest} {type} class="button {variant}">{@render children()}</button>

<style>
  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    font: var(--text-headline);
    transition: background-color var(--duration-fast) var(--ease);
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

  .secondary:hover:not(:disabled),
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
