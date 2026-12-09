<script lang="ts">
  interface Props {
    /** The image as it lies on screen, in the viewer's CSS pixels. */
    rect: { x: number; y: number; width: number; height: number };
  }

  let { rect }: Props = $props();
</script>

<!--
  While OCR reads (DESIGN.md §6.9): a soft light sweeps down the image with a
  line at its foot, as buddy's does. Nothing moves when the system asks for
  reduced motion; the OCR bar says it is reading.
-->
<div
  class="sweep"
  style:left="{rect.x}px"
  style:top="{rect.y}px"
  style:width="{rect.width}px"
  style:height="{rect.height}px"
  style:--travel="{rect.height}px"
  aria-hidden="true"
>
  <div class="band"></div>
</div>

<style>
  .sweep {
    position: absolute;
    overflow: hidden;
    pointer-events: none;
  }

  /* 60 px of light, then the 2 px line, then 4 px of nothing: it starts 12 px
     above the image and ends 12 px below it. */
  .band {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 66px;
    background:
      linear-gradient(
        to bottom,
        color-mix(in srgb, var(--accent) 0%, transparent),
        color-mix(in srgb, var(--accent) 35%, transparent) 60px,
        transparent 60px
      ),
      linear-gradient(
        to bottom,
        transparent 60px,
        color-mix(in srgb, var(--accent) 90%, transparent) 60px,
        color-mix(in srgb, var(--accent) 90%, transparent) 62px,
        transparent 62px
      );
    animation: sweep 2400ms linear infinite;
  }

  @keyframes sweep {
    from {
      transform: translateY(-72px);
    }
    to {
      transform: translateY(calc(var(--travel) - 48px));
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sweep {
      display: none;
    }
  }
</style>
