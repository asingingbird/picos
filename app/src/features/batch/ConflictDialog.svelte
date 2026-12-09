<script lang="ts">
  import { AlertDialog } from 'bits-ui';

  import Button from '../../lib/design/Button.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { BatchConflict } from '../../lib/ipc/api';

  interface Props {
    open: boolean;
    /** How many results have the name of a file in the folder. */
    count: number;
    /** The folder's name, for the question. */
    folder: string;
    onchoose: (conflict: BatchConflict) => void;
  }

  let { open = $bindable(), count, folder, onchoose }: Props = $props();

  let content = $state<HTMLElement | null>(null);

  /** Keep Both starts focused: Return keeps every file, the one answer that loses nothing. */
  function focusKeepBoth(event: Event): void {
    const keep = content?.querySelector<HTMLElement>('[data-keep-both]');
    if (!keep) return;
    event.preventDefault();
    keep.focus();
  }

  function choose(conflict: BatchConflict): void {
    open = false;
    onchoose(conflict);
  }
</script>

<!-- Asked once before a batch writes anything when results' names are taken
     (DESIGN.md §6.10). The alert's look comes from ConfirmDialog's global classes. -->
<AlertDialog.Root bind:open>
  <AlertDialog.Portal>
    <AlertDialog.Overlay class="picos-alert-overlay" />
    <AlertDialog.Content class="picos-alert" bind:ref={content} onOpenAutoFocus={focusKeepBoth}>
      <AlertDialog.Title level={2} class="picos-alert-title">{t('batch.conflict.title')}</AlertDialog.Title>
      <AlertDialog.Description class="picos-alert-description">
        {t('batch.conflict.body', { count, folder })}
      </AlertDialog.Description>
      <div class="buttons">
        <AlertDialog.Cancel>
          {#snippet child({ props })}<Button {...props}>{t('batch.cancel')}</Button>{/snippet}
        </AlertDialog.Cancel>
        <span class="spacer"></span>
        <Button onclick={() => choose('skip')}>{t('batch.conflict.skip')}</Button>
        <Button variant="destructive" onclick={() => choose('replace')}>{t('batch.conflict.replace')}</Button>
        <Button variant="primary" onclick={() => choose('keepBoth')} data-keep-both>{t('batch.conflict.keepBoth')}</Button>
      </div>
    </AlertDialog.Content>
  </AlertDialog.Portal>
</AlertDialog.Root>

<style>
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }

  .spacer {
    flex: 1;
  }
</style>
