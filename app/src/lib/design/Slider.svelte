<script lang="ts">
  import { Slider } from 'bits-ui';

  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    onValueChange: (value: number) => void;
    /** The ID of the element that names the slider. */
    labelledby?: string;
    /** The value as read aloud, when the number alone does not say it. */
    valuetext?: string;
  }

  let { value, min, max, step = 1, onValueChange, labelledby, valuetext }: Props = $props();
</script>

<!-- Its width is `--slider-width`, 160 px by default. -->
<Slider.Root type="single" {value} {onValueChange} {min} {max} {step} class="picos-slider">
  <span class="track"><Slider.Range class="range" /></span>
  <Slider.Thumb index={0} class="thumb" aria-labelledby={labelledby} aria-valuetext={valuetext} />
</Slider.Root>

<style>
  :global(.picos-slider) {
    position: relative;
    display: flex;
    align-items: center;
    width: var(--slider-width, calc(160px * var(--ui-scale)));
    height: var(--control-height);
    touch-action: none;
  }

  .track {
    position: relative;
    flex: 1;
    height: calc(4px * var(--ui-scale));
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--fill-pressed);
  }

  :global(.picos-slider .range) {
    position: absolute;
    height: 100%;
    background: var(--accent);
  }

  :global(.picos-slider .thumb) {
    display: block;
    width: calc(16px * var(--ui-scale));
    height: calc(16px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.25);
  }
</style>
