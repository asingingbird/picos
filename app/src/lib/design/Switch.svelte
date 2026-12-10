<script lang="ts">
  import { Switch } from 'bits-ui';

  interface Props {
    checked: boolean;
    onCheckedChange?: (checked: boolean) => void;
    disabled?: boolean;
    /** The ID of the element that names the switch. */
    labelledby?: string;
    describedby?: string;
  }

  let { checked = $bindable(), onCheckedChange, disabled = false, labelledby, describedby }: Props = $props();
</script>

<Switch.Root
  bind:checked
  {onCheckedChange}
  {disabled}
  aria-labelledby={labelledby}
  aria-describedby={describedby}
  class="picos-switch"
>
  <Switch.Thumb class="picos-switch-thumb" />
</Switch.Root>

<style>
  /* Apple's switch: a pill track, accent when on, with a white knob. */
  :global(.picos-switch) {
    --track-height: calc(20px * var(--ui-scale));
    --inset: 2px;
    flex-shrink: 0;
    position: relative;
    width: calc(var(--track-height) * 1.8);
    height: var(--track-height);
    padding: 0;
    border: 0;
    border-radius: var(--radius-pill);
    background: var(--fill-pressed);
    /* The outline shows where a switch that is off sits (WCAG 1.4.11). */
    box-shadow: inset 0 0 0 1px var(--border-control);
    transition: background-color var(--duration-medium) var(--ease);
  }

  :global(.picos-switch[data-state='checked']) {
    background: var(--accent);
    box-shadow: none;
  }

  :global(.picos-switch:disabled) {
    opacity: 0.4;
  }

  :global(.picos-switch-thumb) {
    position: absolute;
    top: var(--inset);
    left: var(--inset);
    width: calc(var(--track-height) - 2 * var(--inset));
    height: calc(var(--track-height) - 2 * var(--inset));
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.24);
    transition: transform var(--duration-medium) var(--ease);
  }

  :global(.picos-switch-thumb[data-state='checked']) {
    transform: translateX(calc(var(--track-height) * 0.8));
  }
</style>
