<script lang="ts">
  import { untrack } from 'svelte';

  import { t } from '../../lib/i18n/index.svelte';
  import { api, type OpenedImage } from '../../lib/ipc/api';
  import { decodeImage, displayUrl, fullUrl, tileUrl } from '../../lib/ipc/protocol';
  import { pastRendition, tileLevel, visibleTiles } from '../viewer/tiles';
  import type { Size, View } from '../viewer/zoom';

  interface Props {
    image: OpenedImage;
    /** Where the image sits in its pane, as the viewer's view places an image. */
    view: View;
    pane: Size;
    dpr: number;
    /** The display rendition's box in device pixels, read when the image changes. */
    rendition: Size;
  }

  let { image, view, pane, dpr, rendition }: Props = $props();

  /** What the `<img>` element shows: the display rendition, or the original. */
  interface Shown {
    id: number;
    url: string;
    /** Width of the decoded bitmap in pixels. */
    pixels: number;
    full: boolean;
  }

  let shown = $state.raw<Shown | null>(null);
  let failed = $state(false);
  /** Increments per image so results for an image no longer shown are dropped. */
  let token = 0;
  let fullRequestedFor = -1;
  /** The image whose decoded pixels Rust keeps for its tiles. */
  let tiledImage: number | null = null;

  const size = $derived<Size>({ width: image.info.width, height: image.info.height });
  /** The rendition of this image; nothing shows while another image's is still up. */
  const current = $derived(shown?.id === image.id ? shown : null);
  const zoom = $derived(view.scale * dpr);
  const zoomedPast = $derived(current !== null && !current.full && pastRendition(zoom, size.width, current.pixels));
  // As in the viewer: tiles for formats Rust decodes, the original for the rest (DESIGN.md §6.1, item 4).
  const tiles = $derived(
    zoomedPast && !image.webviewNative ? visibleTiles(size, view, pane, tileLevel(zoom), 1) : [],
  );
  const transform = $derived(`translate(${view.x}px, ${view.y}px) scale(${view.scale})`);

  $effect(() => {
    const target = image;
    untrack(() => void show(target));
  });

  $effect(() => {
    if (zoomedPast && image.webviewNative) untrack(loadFull);
  });

  $effect(() => {
    if (tiles.length > 0) tiledImage = image.id;
  });

  $effect(() => () => {
    token++;
    releaseTiles();
  });

  async function show(target: OpenedImage): Promise<void> {
    const request = ++token;
    if (tiledImage !== target.id) releaseTiles();
    const url = displayUrl(target.id, rendition.width, rendition.height);
    try {
      const bitmap = await decodeImage(url);
      if (request !== token) return;
      failed = false;
      shown = { id: target.id, url, pixels: bitmap.naturalWidth, full: false };
    } catch {
      if (request !== token) return;
      failed = true;
      shown = null;
    }
  }

  /** Swaps in the original for a format the webview decodes. */
  function loadFull(): void {
    const target = current;
    if (!target || fullRequestedFor === token) return;
    fullRequestedFor = token;
    const request = token;
    const url = fullUrl(target.id);
    decodeImage(url)
      .then((bitmap) => {
        if (request === token) shown = { ...target, url, pixels: bitmap.naturalWidth, full: true };
      })
      // The display rendition stays on screen.
      .catch(() => {});
  }

  /** Lets Rust drop the decoded image once its tiles are no longer needed. */
  function releaseTiles(): void {
    if (tiledImage === null) return;
    void api.releaseTiles(tiledImage);
    tiledImage = null;
  }
</script>

{#if current}
  <img
    class="image"
    src={current.url}
    alt={image.name}
    draggable="false"
    class:pixelated={zoom >= 4}
    style:width="{size.width}px"
    style:height="{size.height}px"
    style:transform={transform}
  />
  {#if tiles.length > 0}
    <div
      class="tiles"
      class:pixelated={zoom >= 4}
      style:width="{size.width}px"
      style:height="{size.height}px"
      style:transform={transform}
    >
      {#each tiles as tile (tile.key)}
        <img
          src={tileUrl(image.id, tile.level, tile.x, tile.y)}
          alt=""
          draggable="false"
          decoding="async"
          style:left="{tile.left}px"
          style:top="{tile.top}px"
          style:width="{tile.width}px"
          style:height="{tile.height}px"
        />
      {/each}
    </div>
  {/if}
{:else if failed}
  <p class="message">{t('error.decode')}</p>
{/if}

<style>
  .image,
  .tiles {
    position: absolute;
    top: 0;
    left: 0;
    max-width: none;
    transform-origin: 0 0;
    will-change: transform;
    pointer-events: none;
  }

  .tiles img {
    position: absolute;
    max-width: none;
    will-change: transform;
  }

  .pixelated {
    image-rendering: pixelated;
  }

  .message {
    display: grid;
    place-items: center;
    height: 100%;
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-callout);
    text-align: center;
  }
</style>
