<script lang="ts">
  import { Slider } from 'bits-ui';
  import { untrack } from 'svelte';

  import { t } from '../i18n/index.svelte';
  import { hexToHsv, hsvToHex, parseHex, type Hsv } from './hsv';
  import { recentColors } from './recent-colors.svelte';

  interface Props {
    /** The color, `#rrggbb`. */
    value: string;
    /** Each change: the area or the hue dragged or stepped, a hex color entered, a recent color chosen. */
    oninput: (color: string) => void;
  }

  let { value, oninput }: Props = $props();

  const uid = $props.id();

  /** What an arrow key moves the area's point: 1 %, or 10 % with Shift. */
  const STEP = 0.01;
  const SHIFT_STEP = 0.1;

  let hsv = $state<Hsv>(hexToHsv(untrack(() => value)));
  /** The hex field's text, uppercase as the eyedropper shows colors. */
  let text = $state(untrack(() => value.slice(1).toUpperCase()));

  // A color that comes from elsewhere moves the controls; one they made is theirs already.
  $effect.pre(() => {
    const color = value;
    untrack(() => {
      if (hsvToHex(hsv) !== color) hsv = hexToHsv(color, hsv);
      if (parseHex(text) !== color) text = color.slice(1).toUpperCase();
    });
  });

  const clamp = (amount: number) => Math.min(1, Math.max(0, amount));

  function set(next: Hsv): void {
    hsv = next;
    const color = hsvToHex(next);
    if (color !== value) oninput(color);
  }

  function setHex(color: string): void {
    // Emit even when `color === value` so selecting the first recent color from
    // `transparent` (where ColorChoice pre-fills `value` with `recentColors[0]`) applies.
    oninput(color);
  }

  function pointAt(event: PointerEvent & { currentTarget: HTMLElement }): void {
    const box = event.currentTarget.getBoundingClientRect();
    set({ ...hsv, s: clamp((event.clientX - box.left) / box.width), v: 1 - clamp((event.clientY - box.top) / box.height) });
  }

  function onpointerdown(event: PointerEvent & { currentTarget: HTMLElement }): void {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    event.currentTarget.focus();
    pointAt(event);
  }

  function onpointermove(event: PointerEvent & { currentTarget: HTMLElement }): void {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) pointAt(event);
  }

  function onkeydown(event: KeyboardEvent): void {
    const step = event.shiftKey ? SHIFT_STEP : STEP;
    const moves: Partial<Record<string, readonly [number, number]>> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, step],
      ArrowDown: [0, -step],
    };
    const move = moves[event.key];
    if (!move) return;
    event.preventDefault();
    set({ ...hsv, s: clamp(hsv.s + move[0]), v: clamp(hsv.v + move[1]) });
  }

  /** Typing applies once six digits are there; Return and leaving the field also take three, and tidy the text. */
  function ontyped(typed: string): void {
    text = typed;
    const color = /^#?[0-9a-f]{6}$/i.test(typed.trim()) ? parseHex(typed) : null;
    if (color) setHex(color);
  }

  function settle(): void {
    const color = parseHex(text);
    if (color) setHex(color);
    text = (color ?? value).slice(1).toUpperCase();
  }
</script>

<!-- Any color (DESIGN.md §7.4): saturation and brightness in the area, the
     hue below it, the hex value, and the colors picked recently. -->
<div class="picker">
  <div
    class="area"
    role="slider"
    tabindex="0"
    aria-label={t('colorPicker.area')}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={Math.round(hsv.s * 100)}
    aria-valuetext={t('colorPicker.areaValue', {
      saturation: Math.round(hsv.s * 100),
      brightness: Math.round(hsv.v * 100),
    })}
    style:--hue={hsv.h}
    {onpointerdown}
    {onpointermove}
    {onkeydown}
  >
    <span class="point" style:left="{hsv.s * 100}%" style:top="{(1 - hsv.v) * 100}%" style:background-color={value}></span>
  </div>

  <Slider.Root
    type="single"
    value={Math.round(hsv.h)}
    min={0}
    max={360}
    step={1}
    onValueChange={(h) => set({ ...hsv, h })}
    class="picos-hue"
  >
    <Slider.Thumb
      index={0}
      class="picos-hue-thumb"
      aria-label={t('colorPicker.hue')}
      aria-valuetext="{Math.round(hsv.h)}°"
      style="--hue: {hsv.h}"
    />
  </Slider.Root>

  <div class="row">
    <span class="sample" style:background-color={value}></span>
    <label class="hex">
      <span aria-hidden="true">#</span>
      <input
        class="tabular"
        type="text"
        value={text}
        maxlength={7}
        spellcheck="false"
        autocomplete="off"
        aria-label={t('colorPicker.hex')}
        oninput={(event) => ontyped(event.currentTarget.value)}
        onkeydown={(event) => event.key === 'Enter' && settle()}
        onblur={settle}
      />
    </label>
  </div>

  {#if recentColors.length > 0}
    <div class="recent">
      <span id="{uid}-recent" class="caption">{t('colorPicker.recent')}</span>
      <div class="swatches" role="group" aria-labelledby="{uid}-recent">
        {#each recentColors as color (color)}
          <button
            type="button"
            class="swatch"
            class:current={color === value}
            style:background-color={color}
            aria-label={t('colorPicker.color', { hex: color.toUpperCase() })}
            aria-pressed={color === value}
            onclick={() => setHex(color)}
          ></button>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .picker {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: calc(216px * var(--ui-scale));
  }

  /* White to the hue across, then black toward the bottom. */
  .area {
    position: relative;
    height: calc(144px * var(--ui-scale));
    border-radius: var(--radius-control);
    background:
      linear-gradient(to top, #000000, transparent),
      linear-gradient(to right, #ffffff, transparent),
      hsl(var(--hue) 100% 50%);
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.1);
    cursor: crosshair;
    touch-action: none;
  }

  .point {
    position: absolute;
    width: calc(14px * var(--ui-scale));
    height: calc(14px * var(--ui-scale));
    border: 2px solid #ffffff;
    border-radius: 50%;
    box-shadow:
      0 0 0 1px rgba(0, 0, 0, 0.3),
      0 1px 3px rgba(0, 0, 0, 0.3);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }

  :global(.picos-hue) {
    position: relative;
    display: flex;
    align-items: center;
    height: calc(14px * var(--ui-scale));
    border-radius: var(--radius-pill);
    background: linear-gradient(
      to right,
      #ff0000 0%,
      #ffff00 16.67%,
      #00ff00 33.33%,
      #00ffff 50%,
      #0000ff 66.67%,
      #ff00ff 83.33%,
      #ff0000 100%
    );
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.1);
    touch-action: none;
  }

  :global(.picos-hue-thumb) {
    display: block;
    width: calc(16px * var(--ui-scale));
    height: calc(16px * var(--ui-scale));
    border: 2px solid #ffffff;
    border-radius: 50%;
    background: hsl(var(--hue) 100% 50%);
    box-shadow:
      0 0 0 1px rgba(0, 0, 0, 0.3),
      0 1px 3px rgba(0, 0, 0, 0.3);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .sample {
    flex: none;
    width: calc(28px * var(--ui-scale));
    height: var(--control-height);
    border-radius: var(--radius-control);
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.12);
  }

  .hex {
    display: flex;
    flex: 1;
    min-width: 0;
    align-items: center;
    gap: var(--space-1);
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--text-secondary);
    font: var(--text-body);
  }

  .hex:focus-within {
    outline: 2px solid var(--accent-text);
    outline-offset: 1px;
  }

  .hex input {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    font: var(--text-body);
    outline: none;
  }

  .recent {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .caption {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .swatches {
    display: flex;
    gap: calc(6px * var(--ui-scale));
  }

  .swatch {
    width: calc(20px * var(--ui-scale));
    height: calc(20px * var(--ui-scale));
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.12);
    border-radius: 50%;
  }

  .swatch.current {
    box-shadow:
      0 0 0 2px var(--surface-raised),
      0 0 0 3px var(--accent);
  }
</style>
