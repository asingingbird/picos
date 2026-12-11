<script lang="ts">
  import { Tooltip } from 'bits-ui';
  import type { Attachment } from 'svelte/attachments';

  import { t } from '../i18n/index.svelte';
  import { snapToStep, typedNumber } from './slider-value';
  import TooltipContent from './TooltipContent.svelte';

  interface Props {
    /** The value as it shows beside its slider, such as "2.5 %" or "−30°". */
    text: string;
    /** The same value as a number in the shown unit (2.5 for "2.5 %"), which the field opens with. */
    value: number;
    /** The slider's range and step in the shown unit; a typed number is kept inside and snapped to the step. */
    min: number;
    max: number;
    step?: number;
    /** Takes a typed number, in the shown unit, kept inside the range and snapped to the step. */
    onValueChange: (value: number) => void;
    /** The slider's name, which the field takes for screen readers. */
    label: string;
  }

  let { text, value, min, max, step = 1, onValueChange, label }: Props = $props();

  let editing = $state(false);

  function open(event: MouseEvent): void {
    event.preventDefault();
    editing = true;
  }

  /** The field opens holding the value, selected, so typing replaces it. */
  const prepare: Attachment<HTMLInputElement> = (field) => {
    field.value = String(value);
    field.focus();
    field.select();
  };

  /** Takes what the field holds, unless it holds no number; either way the field closes. */
  function close(field: HTMLInputElement, keep: boolean): void {
    if (!editing) return;
    editing = false;
    const typed = keep ? typedNumber(field.value) : null;
    if (typed !== null) onValueChange(snapToStep(typed, min, max, step));
  }

  function onkeydown(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (event.key !== 'Enter' && event.key !== 'Escape') return;
    // Enter must not submit a form around it, and Escape closes only the field, not a sheet or a tool.
    event.preventDefault();
    event.stopPropagation();
    close(event.currentTarget, event.key === 'Enter');
  }
</script>

<!-- A slider's value; a right-click turns it into a field to type an exact value (DESIGN.md §7.4).
     It takes its color, font, and alignment from the element it sits in. -->
{#if editing}
  <input
    class="field tabular"
    type="text"
    inputmode="decimal"
    aria-label={label}
    {onkeydown}
    onblur={(event) => close(event.currentTarget, true)}
    {@attach prepare}
  />
{:else}
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <span {...props} class="value" role="presentation" oncontextmenu={open}>{text}</span>
      {/snippet}
    </Tooltip.Trigger>
    <TooltipContent text={t('slider.typeHint')} side="top" />
  </Tooltip.Root>
{/if}

<style>
  .value {
    white-space: nowrap;
  }

  .field {
    box-sizing: border-box;
    width: calc(64px * var(--ui-scale));
    height: calc(var(--control-height) - var(--space-1));
    padding: 0 var(--space-1);
    border: 1px solid var(--border);
    border-radius: calc(var(--radius-control) - 2px);
    background: var(--bg);
    color: var(--text);
    font: inherit;
    text-align: right;
  }
</style>
