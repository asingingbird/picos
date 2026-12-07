<script lang="ts">
  import { i18n, t } from '../../lib/i18n/index.svelte';
  import { api, type ImageMetadata, type OpenedImage } from '../../lib/ipc/api';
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
  {#each sections as section (section.id)}
    <section aria-labelledby="{uid}-{section.id}">
      <h2 id="{uid}-{section.id}">{section.title}</h2>
      {#if 'text' in section}
        <p class="value">{@render value(section.text)}</p>
      {:else}
        <dl>
          {#each section.rows as row (row.label)}
            <div class="row">
              <dt>{row.label}</dt>
              <dd class="value">{@render value(row.value)}</dd>
            </div>
          {/each}
        </dl>
      {/if}
    </section>
  {/each}
</aside>

<style>
  /*
   * One label column for the whole panel, as wide as the longest label up
   * to 40 %; sections, lists, and rows share it through subgrids so values
   * line up from section to section.
   */
  .inspector {
    display: grid;
    flex: none;
    grid-template-columns: fit-content(40%) minmax(0, 1fr);
    align-content: start;
    column-gap: var(--space-2);
    width: var(--inspector-width);
    height: 100%;
    overflow-y: auto;
    padding: var(--space-4);
    border-left: 1px solid var(--border);
    background: var(--surface);
    scrollbar-width: thin;
  }

  section,
  dl,
  .row {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }

  section + section {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }

  h2 {
    grid-column: 1 / -1;
    margin: 0 0 var(--space-2);
    color: var(--text);
    font: var(--text-headline);
  }

  dl {
    row-gap: var(--space-1);
    margin: 0;
  }

  p.value {
    grid-column: 1 / -1;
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
