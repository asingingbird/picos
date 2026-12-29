<script lang="ts">
  import {
    Camera,
    ChevronLeft,
    ChevronRight,
    Expand,
    Pause,
    Play,
    Repeat,
    RotateCw,
    Scan,
    StepBack,
    StepForward,
    Volume2,
    VolumeX,
  } from '@lucide/svelte';
  import { DropdownMenu } from 'bits-ui';

  import IconButton from '../../lib/design/IconButton.svelte';
  import { t } from '../../lib/i18n/index.svelte';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel, type ActionId } from '../../lib/shortcuts';
  import { formatTimecode, SPEED_STEPS, type VideoEditDocument } from './video-edit.svelte';

  interface Props {
    visible: boolean;
    playing: boolean;
    currentTime: number;
    duration: number;
    bufferedEnd: number;
    playbackRate: number;
    loop: boolean;
    muted: boolean;
    volume: number;
    hasAudio: boolean;
    audioStripped?: boolean;
    keyframes: readonly number[];
    trim?: VideoEditDocument | null;
    zoomPercent: number;
    fitted: boolean;
    canPrevious: boolean;
    canNext: boolean;
    onprevious: () => void;
    onnext: () => void;
    ontoggleplay: () => void;
    onprevframe: () => void;
    onnextframe: () => void;
    onseek: (time: number) => void;
    onratechange: (rate: number) => void;
    ontoggleloop: () => void;
    ontogglemute: () => void;
    onvolumechange: (volume: number) => void;
    oncaptureframe: () => void;
    ontogglefit: () => void;
    ontogglezoom: () => void;
    onturn: () => void;
    onhoverchange: (hovering: boolean) => void;
    onscrubchange?: (scrubbing: boolean) => void;
  }

  let {
    visible,
    playing,
    currentTime,
    duration,
    bufferedEnd,
    playbackRate,
    loop,
    muted,
    volume,
    hasAudio,
    audioStripped = false,
    keyframes,
    trim = null,
    zoomPercent,
    fitted,
    canPrevious,
    canNext,
    onprevious,
    onnext,
    ontoggleplay,
    onprevframe,
    onnextframe,
    onseek,
    onratechange,
    ontoggleloop,
    ontogglemute,
    onvolumechange,
    oncaptureframe,
    ontogglefit,
    ontogglezoom,
    onturn,
    onhoverchange,
    onscrubchange,
  }: Props = $props();

  const icon = { size: 15, strokeWidth: 1.6 };
  const key = (id: ActionId) => shortcutLabel(id, settings.value.shortcuts);

  let trackEl = $state<HTMLDivElement | null>(null);
  let dragKind = $state<'seek' | 'start' | 'end' | null>(null);
  let hoverFrac = $state<number | null>(null);
  let speedMenuOpen = $state(false);

  const safeDur = $derived(Number.isFinite(duration) && duration > 0 ? duration : 0);
  const editableTrim = $derived(trim?.editable ? trim : null);
  const progressPct = $derived(safeDur > 0 ? Math.max(0, Math.min(100, (currentTime / safeDur) * 100)) : 0);
  const bufferedPct = $derived(safeDur > 0 ? Math.max(0, Math.min(100, (bufferedEnd / safeDur) * 100)) : 0);
  const trimStartPct = $derived(
    editableTrim && safeDur > 0 ? Math.max(0, Math.min(100, (editableTrim.trimStart / safeDur) * 100)) : 0,
  );
  const trimEndPct = $derived(
    editableTrim && safeDur > 0 ? Math.max(0, Math.min(100, (editableTrim.trimEnd / safeDur) * 100)) : 100,
  );

  function fracAt(event: PointerEvent): number {
    if (!trackEl) return 0;
    const rect = trackEl.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    return Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
  }

  function startTrackDrag(kind: 'seek' | 'start' | 'end', event: PointerEvent): void {
    if (event.button !== 0 || safeDur <= 0 || !trackEl) return;
    event.stopPropagation();
    event.preventDefault();
    dragKind = kind;
    onscrubchange?.(true);
    trackEl.setPointerCapture(event.pointerId);
    if (kind === 'start' || kind === 'end') {
      editableTrim?.beginTrimDrag();
    }
    const time = fracAt(event) * safeDur;
    applyDrag(kind, time);
  }

  function moveTrackDrag(event: PointerEvent): void {
    const frac = fracAt(event);
    hoverFrac = frac;
    if (!dragKind || safeDur <= 0) return;
    applyDrag(dragKind, frac * safeDur);
  }

  function endTrackDrag(event: PointerEvent): void {
    if (!dragKind) return;
    const kind = dragKind;
    if (trackEl?.hasPointerCapture(event.pointerId)) trackEl.releasePointerCapture(event.pointerId);
    dragKind = null;
    if (kind === 'start' || kind === 'end') {
      editableTrim?.commitTrimDrag();
    }
    onscrubchange?.(false);
  }

  function applyDrag(kind: 'seek' | 'start' | 'end', time: number): void {
    if (kind === 'seek') {
      onseek(time);
    } else if (kind === 'start' && editableTrim) {
      editableTrim.previewIn(time);
      onseek(editableTrim.trimStart);
    } else if (kind === 'end' && editableTrim) {
      editableTrim.previewOut(time);
      onseek(editableTrim.trimEnd);
    }
  }

  function onScrubberKeydown(event: KeyboardEvent): void {
    if (safeDur <= 0) return;
    const step = event.shiftKey ? 1 : 5;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      event.stopPropagation();
      onseek(Math.max(0, currentTime - step));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      event.stopPropagation();
      onseek(Math.min(safeDur, currentTime + step));
    } else if (event.key === 'Home') {
      event.preventDefault();
      event.stopPropagation();
      onseek(0);
    } else if (event.key === 'End') {
      event.preventDefault();
      event.stopPropagation();
      onseek(safeDur);
    }
  }
</script>

<div
  class="video-hud"
  class:visible={visible || !playing || dragKind !== null || speedMenuOpen || trim !== null}
  role="region"
  aria-label={t('video.seek')}
  onpointerdown={(event) => event.stopPropagation()}
  onpointerenter={() => onhoverchange(true)}
  onpointerleave={() => {
    hoverFrac = null;
    onhoverchange(false);
  }}
>
  <!-- Timeline scrubber -->
  <div
    bind:this={trackEl}
    class="scrubber"
    role="slider"
    tabindex="0"
    aria-label={t('video.seek')}
    aria-valuemin={0}
    aria-valuemax={safeDur}
    aria-valuenow={currentTime}
    onpointerdown={(e) => startTrackDrag('seek', e)}
    onpointermove={moveTrackDrag}
    onpointerup={endTrackDrag}
    onpointercancel={endTrackDrag}
    onpointerleave={() => (hoverFrac = null)}
    onkeydown={onScrubberKeydown}
  >
    <div class="rail">
      <div class="buffered" style:width="{bufferedPct}%"></div>
      <div class="played" style:width="{progressPct}%"></div>

      {#if editableTrim && safeDur > 0}
        <div class="excluded left" style:width="{trimStartPct}%"></div>
        <div class="excluded right" style:left="{trimEndPct}%" style:width="{100 - trimEndPct}%"></div>
        {#each keyframes as kf, i (i)}
          <span class="kf-tick" style:left="{Math.max(0, Math.min(100, (kf / safeDur) * 100))}%"></span>
        {/each}
      {/if}
    </div>

    <div class="playhead" style:left="{progressPct}%"></div>

    {#if editableTrim && safeDur > 0}
      <button
        type="button"
        class="trim-handle start"
        aria-label={t('video.trimStartHandle')}
        style:left="{trimStartPct}%"
        onpointerdown={(e) => startTrackDrag('start', e)}
      ></button>
      <button
        type="button"
        class="trim-handle end"
        aria-label={t('video.trimEndHandle')}
        style:left="{trimEndPct}%"
        onpointerdown={(e) => startTrackDrag('end', e)}
      ></button>
    {/if}

    {#if hoverFrac !== null && safeDur > 0}
      <div class="hover-time tabular" style:left="{hoverFrac * 100}%">
        {formatTimecode(hoverFrac * safeDur)}
      </div>
    {/if}
  </div>

  <!-- Control bar -->
  <div class="controls">
    <div class="group left">
      {#if !trim}
        <IconButton
          label={t('viewer.previous')}
          shortcut={key('previous')}
          disabled={!canPrevious}
          onclick={onprevious}
        >
          <ChevronLeft {...icon} />
        </IconButton>
        <IconButton
          label={t('viewer.next')}
          shortcut={key('next')}
          disabled={!canNext}
          onclick={onnext}
        >
          <ChevronRight {...icon} />
        </IconButton>
        <span class="sep"></span>
      {/if}

      <IconButton
        label={t(playing ? 'video.pause' : 'video.play')}
        shortcut={key('playLivePhoto')}
        pressed={playing}
        onclick={ontoggleplay}
      >
        {#if playing}
          <Pause {...icon} />
        {:else}
          <Play {...icon} />
        {/if}
      </IconButton>

      <IconButton
        label={t('video.prevFrame')}
        shortcut={key('videoPrevFrame')}
        onclick={onprevframe}
      >
        <StepBack {...icon} />
      </IconButton>

      <IconButton
        label={t('video.nextFrame')}
        shortcut={key('videoNextFrame')}
        onclick={onnextframe}
      >
        <StepForward {...icon} />
      </IconButton>

      <span class="timecode tabular">
        {formatTimecode(currentTime)} <span class="dim">/ {formatTimecode(safeDur)}</span>
      </span>
    </div>

    <div class="group right">
      <DropdownMenu.Root bind:open={speedMenuOpen}>
        <DropdownMenu.Trigger>
          {#snippet child({ props })}
            <button
              {...props}
              type="button"
              class="pill-btn tabular"
              title={t('video.speed')}
              aria-label={t('video.speed')}
            >
              {playbackRate}×
            </button>
          {/snippet}
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content class="menu" side="top" sideOffset={8}>
            {#each SPEED_STEPS as rate (rate)}
              <DropdownMenu.Item
                class="menu-item"
                onSelect={() => onratechange(rate)}
              >
                <span class="tabular" class:active-rate={rate === playbackRate}>{rate}×</span>
              </DropdownMenu.Item>
            {/each}
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>

      <IconButton
        label={t('video.loop')}
        shortcut={key('videoLoop')}
        pressed={loop}
        onclick={ontoggleloop}
      >
        <Repeat {...icon} />
      </IconButton>

      {#if hasAudio}
        <IconButton
          label={t(muted ? 'video.unmute' : 'video.mute')}
          shortcut={key('videoMute')}
          pressed={muted}
          disabled={audioStripped}
          onclick={ontogglemute}
        >
          {#if muted || volume === 0}
            <VolumeX {...icon} />
          {:else}
            <Volume2 {...icon} />
          {/if}
        </IconButton>
        <input
          class="volume"
          type="range"
          min="0"
          max="1"
          step="0.05"
          disabled={audioStripped}
          data-passes-shortcuts
          aria-label={t('video.volume')}
          value={muted ? 0 : volume}
          oninput={(e) => onvolumechange(Number((e.currentTarget as HTMLInputElement).value))}
          onkeydown={(e) => {
            if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) {
              e.stopPropagation();
            }
          }}
        />
      {/if}

      <span class="sep"></span>

      <IconButton
        label={t('video.captureFrame')}
        onclick={oncaptureframe}
      >
        <Camera {...icon} />
      </IconButton>

      <button
        type="button"
        class="pill-btn tabular"
        title={t('viewer.actualSize')}
        onclick={ontogglezoom}
      >
        {zoomPercent}%
      </button>

      <IconButton
        label={t(fitted ? 'viewer.fill' : 'viewer.fit')}
        shortcut={key('fit')}
        onclick={ontogglefit}
      >
        {#if fitted}
          <Expand {...icon} />
        {:else}
          <Scan {...icon} />
        {/if}
      </IconButton>

      <IconButton
        label={t('action.rotateRight')}
        shortcut={key('rotateRight')}
        onclick={onturn}
      >
        <RotateCw {...icon} />
      </IconButton>
    </div>
  </div>
</div>

<style>
  .video-hud {
    position: absolute;
    bottom: var(--space-4);
    left: 50%;
    z-index: 3;
    display: flex;
    flex-direction: column;
    gap: calc(6px * var(--ui-scale));
    width: min(calc(760px * var(--ui-scale)), calc(100% - 2 * var(--space-4)));
    padding: calc(8px * var(--ui-scale)) calc(12px * var(--ui-scale));
    border: 1px solid var(--border);
    border-radius: calc(12px * var(--ui-scale));
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    transform: translateX(-50%);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--duration-medium) var(--ease);
  }

  .video-hud.visible {
    opacity: 1;
    pointer-events: auto;
  }

  .scrubber {
    position: relative;
    height: calc(18px * var(--ui-scale));
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
  }

  .rail {
    position: relative;
    width: 100%;
    height: calc(5px * var(--ui-scale));
    border-radius: 999px;
    background: var(--fill-hover);
    overflow: hidden;
  }

  .buffered {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    background: var(--border-strong);
    opacity: 0.4;
  }

  .played {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    background: var(--accent);
  }

  .excluded {
    position: absolute;
    top: 0;
    bottom: 0;
    background: rgba(0, 0, 0, 0.42);
    pointer-events: none;
  }

  .excluded.left {
    left: 0;
  }

  .kf-tick {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1.5px;
    background: var(--surface);
    opacity: 0.7;
    transform: translateX(-50%);
    pointer-events: none;
  }

  .playhead {
    position: absolute;
    top: 50%;
    width: calc(11px * var(--ui-scale));
    height: calc(11px * var(--ui-scale));
    border: 2px solid var(--surface);
    border-radius: 50%;
    background: var(--accent);
    transform: translate(-50%, -50%);
    pointer-events: none;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.3);
  }

  .trim-handle {
    position: absolute;
    top: 50%;
    z-index: 2;
    width: calc(8px * var(--ui-scale));
    height: calc(18px * var(--ui-scale));
    padding: 0;
    border: 1.5px solid var(--surface);
    border-radius: 3px;
    background: var(--accent-text);
    transform: translate(-50%, -50%);
    cursor: ew-resize;
  }

  .hover-time {
    position: absolute;
    bottom: calc(100% + 4px);
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--surface-raised);
    border: 1px solid var(--border);
    color: var(--text);
    font: var(--text-caption);
    transform: translateX(-50%);
    pointer-events: none;
    white-space: nowrap;
  }

  .controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-width: 0;
    flex-wrap: wrap;
  }

  .group {
    display: flex;
    align-items: center;
    gap: calc(3px * var(--ui-scale));
  }

  .sep {
    width: 1px;
    height: calc(16px * var(--ui-scale));
    margin-inline: calc(3px * var(--ui-scale));
    background: var(--border);
  }

  .timecode {
    margin-left: calc(4px * var(--ui-scale));
    color: var(--text);
    font: var(--text-footnote);
    white-space: nowrap;
  }

  .dim {
    color: var(--text-secondary);
  }

  .pill-btn {
    height: calc(26px * var(--ui-scale));
    padding: 0 calc(7px * var(--ui-scale));
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font: var(--text-footnote);
    font-weight: 500;
    white-space: nowrap;
  }

  .pill-btn:hover {
    background: var(--fill-hover);
  }

  .volume {
    width: calc(56px * var(--ui-scale));
    accent-color: var(--accent);
    cursor: pointer;
  }

  .active-rate {
    color: var(--accent-text);
    font-weight: 600;
  }
</style>
