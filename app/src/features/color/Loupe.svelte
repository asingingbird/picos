<script lang="ts">
  import { LOUPE_CELL, LOUPE_SIZE, type LoupeLayer } from './pick';

  interface Props {
    /** The loupe's top-left corner in its parent's CSS pixels (`loupePlace`). */
    x: number;
    y: number;
    /** Drawn in order, later ones over earlier ones. */
    layers: readonly LoupeLayer[];
    /** Source pixels into the loupe (`loupeTransform`). */
    transform: string;
  }

  let { x, y, layers, transform }: Props = $props();
</script>

<!-- The eyedropper's magnifier (DESIGN.md §6.10): the pixels around the pick point, the middle one outlined. -->
<div
  class="loupe"
  aria-hidden="true"
  style:left="{x}px"
  style:top="{y}px"
  style:width="{LOUPE_SIZE}px"
  style:height="{LOUPE_SIZE}px"
>
  <div class="pixels" style:transform>
    {#each layers as layer (layer.key)}
      <img
        src={layer.url}
        alt=""
        draggable="false"
        decoding="async"
        style:left="{layer.left}px"
        style:top="{layer.top}px"
        style:width="{layer.width}px"
        style:height="{layer.height}px"
      />
    {/each}
  </div>
  <span class="center" style:width="{LOUPE_CELL + 2}px" style:height="{LOUPE_CELL + 2}px"></span>
</div>

<style>
  .loupe {
    position: absolute;
    z-index: 4;
    overflow: hidden;
    border-radius: 50%;
    background: var(--canvas);
    /* The ring is drawn outside, so the pixels are placed in the loupe's own box. */
    box-shadow:
      0 0 0 2px var(--surface-raised),
      var(--shadow-floating);
    pointer-events: none;
  }

  .pixels {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
  }

  .pixels img {
    position: absolute;
    max-width: none;
    image-rendering: pixelated;
  }

  /* The pixel a click takes: a dark ring inside a light one, seen on any color. */
  .center {
    position: absolute;
    top: 50%;
    left: 50%;
    box-sizing: border-box;
    border: 1px solid var(--text);
    box-shadow: 0 0 0 1px var(--bg);
    transform: translate(-50%, -50%);
  }
</style>
