<script lang="ts">
  interface Props {
    /** NaN while the field is empty or holds no number. */
    value: number;
    onValueChange: (value: number) => void;
    /** Accessible name; the visible label is the caller's. */
    label: string;
    /** Shown after the number, such as "px" or "%". */
    unit?: string;
    min?: number;
    max?: number;
    step?: number | 'any';
    id?: string;
  }

  let { value, onValueChange, label, unit, min, max, step = 1, id }: Props = $props();

  let input: HTMLInputElement;

  // Shows `value` unless the field already reads as it, so typing "1." or
  // clearing the field is never overwritten mid-edit.
  $effect(() => {
    const shown = input.valueAsNumber;
    if (shown !== value && !(Number.isNaN(shown) && Number.isNaN(value))) {
      input.value = Number.isFinite(value) ? String(value) : '';
    }
  });
</script>

<span class="field">
  <input
    bind:this={input}
    {id}
    type="number"
    inputmode="decimal"
    aria-label={label}
    {min}
    {max}
    {step}
    oninput={() => onValueChange(input.valueAsNumber)}
  />
  {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
</span>

<style>
  .field {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
    height: var(--control-height);
    padding: 0 calc(9px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    transition: border-color var(--duration-fast) var(--ease);
  }

  .field:hover {
    border-color: var(--border-strong);
  }

  /* The ring every control shows (base.css), drawn around the field and its unit. */
  .field:focus-within {
    outline: 2px solid var(--accent-text);
    outline-offset: 2px;
  }

  input {
    flex: 1;
    width: 100%;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font: var(--text-body);
    font-variant-numeric: tabular-nums;
    outline: none;
    appearance: textfield;
  }

  input::-webkit-inner-spin-button,
  input::-webkit-outer-spin-button {
    margin: 0;
    appearance: none;
  }

  .unit {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }
</style>
