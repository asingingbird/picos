<script lang="ts">
  import {
    CaretsToAxisDashedHorizontal,
    CaretsToAxisDashedVertical,
    Redo2,
    RotateCcw,
    RotateCw,
    Undo2,
  } from '@lucide/svelte';

  import Button from '../../lib/design/Button.svelte';
  import IconButton from '../../lib/design/IconButton.svelte';
  import Switch from '../../lib/design/Switch.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import type { ActionId } from '../../lib/shortcuts';
  import { formatTimecode, type VideoEditDocument } from './video-edit.svelte';

  interface Props {
    doc: VideoEditDocument;
    shortcut: (id: ActionId) => string | undefined;
    getCurrentTime: () => number;
    onexport: () => void;
    onsave: () => void;
    ondone: () => void;
  }

  let { doc, shortcut, getCurrentTime, onexport, onsave, ondone }: Props = $props();

  const uid = $props.id();
  const icon = { size: 16, strokeWidth: 1.5 };
  const summary = $derived(doc.summaryItems(t));
</script>

<aside class="panel" aria-labelledby="{uid}-title">
  <header>
    <h2 id="{uid}-title">{t('video.editTitle')}</h2>
    <div class="tools">
      <IconButton
        label={t('action.undo')}
        shortcut={shortcut('undo')}
        disabled={!doc.canUndo}
        onclick={() => doc.undo()}
      >
        <Undo2 {...icon} />
      </IconButton>
      <IconButton
        label={t('action.redo')}
        shortcut={shortcut('redo')}
        disabled={!doc.canRedo}
        onclick={() => doc.redo()}
      >
        <Redo2 {...icon} />
      </IconButton>
    </div>
  </header>

  <div class="panel-body">
    {#if !doc.editable}
      <section class="picos-card" aria-labelledby="{uid}-uneditable">
        <h3 id="{uid}-uneditable" class="picos-section-title">{t('video.notEditableTitle')}</h3>
        <p class="note">{t('video.notEditableBody')}</p>
      </section>
    {:else}
      <!-- Trim -->
      <section class="picos-card" aria-labelledby="{uid}-trim">
        <h3 id="{uid}-trim" class="picos-section-title">{t('video.trim')}</h3>
        <dl class="readouts">
          <div class="kv">
            <dt>{t('video.trimStart')}</dt>
            <dd class="tabular">{formatTimecode(doc.trimStart)}</dd>
          </div>
          <div class="kv">
            <dt>{t('video.trimEnd')}</dt>
            <dd class="tabular">{formatTimecode(doc.trimEnd)}</dd>
          </div>
          <div class="kv">
            <dt>{t('video.outputDuration')}</dt>
            <dd class="tabular">{formatTimecode(doc.trimmedDuration)}</dd>
          </div>
        </dl>
        <div class="trim-actions">
          <Button size="sm" onclick={() => doc.setIn(getCurrentTime())}>{t('video.setIn')}</Button>
          <Button size="sm" onclick={() => doc.setOut(getCurrentTime())}>{t('video.setOut')}</Button>
          <Button size="sm" disabled={!doc.hasTrim} onclick={() => doc.clearTrim()}>
            {t('video.clearTrim')}
          </Button>
        </div>
        {#if doc.trimStart > 0.001 && Math.abs(doc.snappedStart - doc.trimStart) > 0.01}
          <p class="note snap-note">
            {t('video.keyframeSnap', { time: formatTimecode(doc.snappedStart) })}
          </p>
        {/if}
      </section>

      <!-- Orientation -->
      <section class="picos-card" aria-labelledby="{uid}-orient">
        <h3 id="{uid}-orient" class="picos-section-title">{t('video.transform')}</h3>
        <div class="turns">
          <IconButton
            label={t('action.rotateLeft')}
            shortcut={shortcut('rotateLeft')}
            onclick={() => doc.turn(-1)}
          >
            <RotateCcw {...icon} />
          </IconButton>
          <IconButton
            label={t('action.rotateRight')}
            shortcut={shortcut('rotateRight')}
            onclick={() => doc.turn(1)}
          >
            <RotateCw {...icon} />
          </IconButton>
          <IconButton
            label={t('action.flipHorizontal')}
            shortcut={shortcut('flipHorizontal')}
            onclick={() => doc.flip('horizontal')}
          >
            <CaretsToAxisDashedVertical {...icon} />
          </IconButton>
          <IconButton
            label={t('action.flipVertical')}
            shortcut={shortcut('flipVertical')}
            onclick={() => doc.flip('vertical')}
          >
            <CaretsToAxisDashedHorizontal {...icon} />
          </IconButton>
        </div>
      </section>

      <!-- Audio -->
      <section class="picos-card" aria-labelledby="{uid}-audio">
        <h3 id="{uid}-audio" class="picos-section-title">{t('video.audio')}</h3>
        <div class="switch-row">
          <div class="switch-text">
            <span class="label" id="{uid}-mute-label">{t('video.removeAudio')}</span>
            <p class="note" id="{uid}-mute-detail">
              {doc.hasAudio ? t('video.removeAudioDetail') : t('video.noAudioTrack')}
            </p>
          </div>
          <Switch
            checked={doc.muteAudio}
            disabled={!doc.hasAudio}
            onCheckedChange={(checked) => doc.setMuteAudio(checked)}
            labelledby="{uid}-mute-label"
            describedby="{uid}-mute-detail"
          />
        </div>
      </section>

      <!-- Summary -->
      <section class="picos-card" aria-labelledby="{uid}-summary">
        <div class="row">
          <h3 id="{uid}-summary" class="picos-section-title">{t('video.summary')}</h3>
          <span class="picos-pill-badge tabular">{summary.length}</span>
        </div>
        {#if summary.length === 0}
          <p class="note">{t('video.summaryNone')}</p>
        {:else}
          <ul class="summary-list">
            {#each summary as item (item)}
              <li>{item}</li>
            {/each}
          </ul>
        {/if}
        <p class="note lossless">{t('video.losslessNote')}</p>
      </section>
    {/if}
  </div>

  <footer class="file">
    <Button onclick={onexport}>{t('action.export')}</Button>
    <Button disabled={!doc.editable || !doc.changed} onclick={onsave}>{t('action.save')}</Button>
    <Button disabled={!doc.editable || !doc.changed} onclick={() => doc.reset()}>{t('edit.reset')}</Button>
    <Button variant="primary" onclick={ondone}>{t('edit.done')}</Button>
  </footer>
</aside>

<style>
  .panel {
    display: flex;
    flex: none;
    flex-direction: column;
    width: var(--inspector-width);
    height: 100%;
    overflow: hidden;
    border-left: 1px solid var(--border);
    background: var(--surface);
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: calc(44px * var(--ui-scale));
    padding: calc(10px * var(--ui-scale)) calc(14px * var(--ui-scale));
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  header h2 {
    margin: 0;
    color: var(--text);
    font: var(--text-headline);
  }

  .tools,
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  .row {
    justify-content: space-between;
  }

  .panel-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: calc(10px * var(--ui-scale));
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-3);
    scrollbar-gutter: stable;
    scrollbar-width: thin;
  }

  .readouts {
    display: flex;
    flex-direction: column;
    gap: calc(5px * var(--ui-scale));
    margin: 0;
  }

  .kv {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
    font: var(--text-footnote);
  }

  dt {
    color: var(--text-secondary);
  }

  dd {
    margin: 0;
    color: var(--text);
    font-weight: 500;
  }

  .trim-actions {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: calc(5px * var(--ui-scale));
  }

  .turns {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    justify-items: center;
    padding: 3px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-control);
    background: var(--surface);
  }

  .switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .switch-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .label {
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
  }

  .note {
    margin: 0;
    color: var(--text-secondary);
    font: var(--text-footnote);
  }

  .snap-note {
    color: var(--accent-text);
  }

  .lossless {
    color: var(--success-text);
  }

  .summary-list {
    margin: 0;
    padding-left: calc(16px * var(--ui-scale));
    color: var(--text);
    font: var(--text-footnote);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  footer.file {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
    flex: none;
    padding: calc(10px * var(--ui-scale)) calc(14px * var(--ui-scale));
    border-top: 1px solid var(--border-subtle);
    background: var(--bg);
  }

  footer.file :global(.button) {
    width: 100%;
  }
</style>
