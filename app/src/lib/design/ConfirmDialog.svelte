<script lang="ts">
  import { AlertDialog } from 'bits-ui';
  import type { Snippet } from 'svelte';

  import Button from './Button.svelte';

  interface Props {
    open: boolean;
    title: string;
    description: string;
    confirmLabel: string;
    cancelLabel: string;
    /** Shows the confirm button in the danger color. */
    destructive?: boolean;
    onconfirm: () => void;
    /** Shown under the description, such as a "don't ask again" check box. */
    children?: Snippet;
  }

  let {
    open = $bindable(),
    title,
    description,
    confirmLabel,
    cancelLabel,
    destructive = false,
    onconfirm,
    children,
  }: Props = $props();

  let content = $state<HTMLElement | null>(null);

  /** The confirm button starts focused, so Return confirms and Escape cancels. */
  function focusConfirm(event: Event): void {
    const confirm = content?.querySelector<HTMLElement>('[data-confirm]');
    if (!confirm) return;
    event.preventDefault();
    confirm.focus();
  }

  function confirm(): void {
    open = false;
    onconfirm();
  }

  /**
   * Return confirms from the check box too, as in macOS alerts (a check box
   * itself ignores Return); the buttons keep their own Return.
   */
  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Enter') return;
    if (!(event.target instanceof Element && event.target.closest('[role="checkbox"]'))) return;
    event.preventDefault();
    confirm();
  }
</script>

<!-- An alert that asks before an action (DESIGN.md §7.4): title, one line
     of explanation, Cancel and the action. -->
<AlertDialog.Root bind:open>
  <AlertDialog.Portal>
    <AlertDialog.Overlay class="picos-alert-overlay" />
    <AlertDialog.Content class="picos-alert" bind:ref={content} onOpenAutoFocus={focusConfirm} {onkeydown}>
      <AlertDialog.Title level={2} class="picos-alert-title">{title}</AlertDialog.Title>
      <AlertDialog.Description class="picos-alert-description">{description}</AlertDialog.Description>
      {#if children}<div class="extra">{@render children()}</div>{/if}
      <div class="buttons">
        <AlertDialog.Cancel>
          {#snippet child({ props })}<Button {...props}>{cancelLabel}</Button>{/snippet}
        </AlertDialog.Cancel>
        <AlertDialog.Action onclick={confirm}>
          {#snippet child({ props })}
            <Button {...props} variant={destructive ? 'destructive' : 'primary'} data-confirm>
              {confirmLabel}
            </Button>
          {/snippet}
        </AlertDialog.Action>
      </div>
    </AlertDialog.Content>
  </AlertDialog.Portal>
</AlertDialog.Root>

<style>
  :global(.picos-alert-overlay) {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: var(--scrim);
  }

  :global(.picos-alert) {
    position: fixed;
    top: 50%;
    left: 50%;
    z-index: 61;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: min(calc(360px * var(--ui-scale)), 100vw - 2 * var(--space-4));
    padding: var(--space-5);
    border: 1px solid var(--border);
    border-radius: var(--radius-sheet);
    background: var(--surface-raised);
    box-shadow: var(--shadow-modal);
    transform: translate(-50%, -50%);
    outline: none;
  }

  :global(.picos-alert-overlay[data-state='open']) {
    animation: picos-alert-fade-in var(--duration-medium) var(--ease);
  }

  :global(.picos-alert[data-state='open']) {
    animation: picos-alert-in var(--duration-medium) var(--ease);
  }

  :global(.picos-alert-title) {
    margin: 0;
    font: var(--text-headline);
    overflow-wrap: anywhere;
  }

  :global(.picos-alert-description) {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .extra {
    margin-top: var(--space-2);
  }

  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }

  @keyframes picos-alert-fade-in {
    from {
      opacity: 0;
    }
  }

  @keyframes picos-alert-in {
    from {
      opacity: 0;
      scale: calc(1 - 0.04 * var(--motion));
    }
  }
</style>
