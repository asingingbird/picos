<script lang="ts">
  import { Pipette, X } from '@lucide/svelte';

  import { Copied } from '../../lib/design/copied.svelte';
  import CopyIcon from '../../lib/design/CopyIcon.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { PickedColor } from '../../lib/ipc/api';
  import { chordLabel } from '../../lib/shortcuts';
  import { swatchColor } from './color';

  interface Props {
    /** The color picked last; null until the first pick, when the card says how to pick. */
    color: PickedColor | null;
    /** Copies a row's value; resolves whether it did. */
    oncopy: (value: string) => Promise<boolean>;
    onclose: () => void;
  }

  let { color, oncopy, onclose }: Props = $props();

  const rows = $derived(
    color
      ? [
          { label: 'HEX', value: color.hex },
          { label: 'RGB', value: color.rgb },
          { label: 'HSL', value: color.hsl },
        ]
      : [],
  );

  /** The row whose button shows the check. */
  const copied = new Copied<string>();

  async function copy(row: { label: string; value: string }): Promise<void> {
    if (await oncopy(row.value)) copied.show(row.label);
  }
</script>

<!-- The color picked last, from the image or the screen (DESIGN.md §6.10); it stays until closed. -->
<div class="card" role="group" aria-label={t('color.title')}>
  <span class="swatch" class:empty={!color} style:background-color={color ? swatchColor(color.rgba) : undefined}>
    {#if !color}<Pipette size={16} strokeWidth={1.5} />{/if}
  </span>
  {#if color}
    <dl class="rows" aria-live="polite">
      {#each rows as row (row.label)}
        <div class="row">
          <dt>{row.label}</dt>
          <dd class="value tabular" data-format={row.label.toLowerCase()}>{row.value}</dd>
          <dd class="copy">
            <IconButton
              label={copied.is(row.label) ? t('copy.copied') : t('color.copy', { format: row.label })}
              onclick={() => void copy(row)}
            >
              <CopyIcon copied={copied.is(row.label)} />
            </IconButton>
          </dd>
        </div>
      {/each}
    </dl>
  {:else}
    <p class="hint">{t('color.hint', { enter: chordLabel('Enter') })}</p>
  {/if}
  <span class="close">
    <IconButton label={t('color.close')} onclick={onclose}><X size={16} strokeWidth={1.5} /></IconButton>
  </span>
</div>

<style>
  .card {
    position: absolute;
    top: var(--space-3);
    left: var(--space-3);
    z-index: 5;
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-popover);
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
  }

  .swatch {
    display: grid;
    flex: none;
    place-items: center;
    width: calc(var(--control-height) * 2);
    height: calc(var(--control-height) * 2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    color: var(--text-tertiary);
  }

  .swatch.empty {
    border-style: dashed;
  }

  .rows {
    display: flex;
    flex-direction: column;
    margin: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  dt {
    width: 3em;
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  dd {
    margin: 0;
  }

  .value {
    min-width: 13em;
    color: var(--text);
    font: var(--text-body);
    user-select: text;
    -webkit-user-select: text;
  }

  .hint {
    max-width: calc(260px * var(--ui-scale));
    margin: 0;
    padding: var(--space-1) 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .close {
    margin-left: calc(var(--space-1) * -1);
  }
</style>
