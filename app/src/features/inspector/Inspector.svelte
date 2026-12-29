<script lang="ts">
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import { api, type ImageMetadata, type OpenedImage } from '../../lib/ipc/api';
  import { formatTimecode } from '../video/video-edit.svelte';
  import { inspectorSections } from './format';

  let { image }: { image: OpenedImage | null } = $props();

  /** The image the panel describes, with its metadata once loaded. */
  interface Described {
    image: OpenedImage;
    metadata: ImageMetadata | null;
  }

  /**
   * How long the previous image's details stay up while the next one's
   * metadata loads; after that the panel shows the new file's basics alone.
   */
  const KEEP_PREVIOUS_MS = 200;

  const uid = $props.id();
  let described = $state<Described | null>(null);

  const sections = $derived(
    described ? inspectorSections(described.image, described.metadata, i18n.locale, t) : [],
  );

  // Loads the metadata of each new image. The panel keeps the previous
  // image's details until the new ones arrive, so moving between images
  // swaps it in one step instead of emptying and refilling it. Only the
  // latest request may update the panel.
  $effect(() => {
    const current = image;
    if (!current) {
      described = null;
      return;
    }
    let latest = true;
    const show = (metadata: ImageMetadata | null) => {
      if (latest) described = { image: current, metadata };
    };
    const timer = setTimeout(() => show(null), KEEP_PREVIOUS_MS);
    api.imageMetadata(current.id).then(
      (metadata) => {
        clearTimeout(timer);
        show(metadata);
      },
      // The file section still shows what opening the image told.
      () => {
        clearTimeout(timer);
        show(null);
      },
    );
    return () => {
      latest = false;
      clearTimeout(timer);
    };
  });
</script>

<!-- Paths wrap after a separator before anywhere else; `<wbr>` adds nothing to copied text. -->
{#snippet value(text: string)}
  {#each text.split(/([\\/])/) as part, i (i)}{part}{#if i % 2 === 1}<wbr />{/if}{/each}
{/snippet}

<aside class="inspector" aria-label={t('inspector.label')}>
  {#if described}
    <div class="summary picos-card">
      <div class="summary-name" title={described.image.name}>{described.image.name}</div>
      <div class="badges">
        <span class="picos-pill-badge accent">{described.image.info.format.toUpperCase()}</span>
        {#if described.image.info.motion}
          <span class="picos-pill-badge accent">
            {t(described.image.info.motion === 'livePhoto' ? 'motion.live' : 'motion.motion')}
          </span>
        {/if}
        {#if described.image.info.video}
          <span class="picos-pill-badge accent tabular">
            {formatTimecode(described.image.info.video.durationSecs)}
          </span>
        {/if}
        <span class="picos-pill-badge tabular">{described.image.info.width} × {described.image.info.height}</span>
      </div>
    </div>
  {/if}

  {#each sections as section (section.id)}
    <section class="card picos-card" aria-labelledby="{uid}-{section.id}">
      <h2 id="{uid}-{section.id}" class="picos-section-title">{section.title}</h2>
      {#if 'text' in section}
        <p class="value">{@render value(section.text)}</p>
      {:else if section.id === 'exposure'}
        <div class="telemetry">
          {#each section.rows as row (row.label)}
            <div class="chip">
              <span class="chip-label">{row.label}</span>
              <span class="chip-value value tabular">{@render value(row.value)}</span>
            </div>
          {/each}
        </div>
      {:else}
        <dl>
          {#each section.rows as row (row.label)}
            <div class="row">
              <dt>{row.label}</dt>
              <dd class="value tabular">{@render value(row.value)}</dd>
            </div>
          {/each}
        </dl>
      {/if}
    </section>
  {/each}
</aside>

<style>
  .inspector {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: calc(10px * var(--ui-scale));
    width: var(--inspector-width);
    height: 100%;
    overflow-y: auto;
    padding: var(--space-3);
    scrollbar-gutter: stable;
    border-left: 1px solid var(--border);
    background: var(--surface);
    scrollbar-width: thin;
  }

  .summary {
    gap: var(--space-2);
  }

  .summary-name {
    overflow: hidden;
    color: var(--text);
    font: var(--text-headline);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: calc(5px * var(--ui-scale));
  }

  .card {
    gap: var(--space-2);
  }

  dl {
    display: flex;
    flex-direction: column;
    gap: calc(6px * var(--ui-scale));
    margin: 0;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 42%) minmax(0, 1fr);
    align-items: baseline;
    column-gap: var(--space-2);
  }

  .telemetry {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: calc(6px * var(--ui-scale));
  }

  .chip {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: calc(6px * var(--ui-scale)) var(--space-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
  }

  .chip-label {
    color: var(--text-secondary);
    font: var(--text-caption);
  }

  .chip-value {
    font-weight: 600;
  }

  dt {
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .value {
    margin: 0;
    color: var(--text);
    font: var(--text-footnote);
    overflow-wrap: anywhere;
    /* Values can be selected and copied; the rest of the chrome cannot. */
    user-select: text;
    -webkit-user-select: text;
    cursor: text;
  }
</style>
