<script lang="ts">
  import { CircleDot, TriangleExclamationPoint, Volume2, VolumeX } from '@lucide/svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { Tooltip } from 'bits-ui';
  import { untrack } from 'svelte';

  import Button from '../../lib/design/Button.svelte';
  import TooltipContent from '../../lib/design/TooltipContent.svelte';
  import { t, type MessageKey } from '../../lib/i18n/index.svelte';
  import { api, type CodecHint, type OcrDocument, type OpenedImage } from '../../lib/ipc/api';
  import { decodeImage, displayUrl, fullUrl, motionUrl, tileUrl, videoUrl } from '../../lib/ipc/protocol';
  import { reducedMotion } from '../../lib/motion';
  import { settings } from '../../lib/settings.svelte';
  import { shortcutLabel } from '../../lib/shortcuts';
  import PickLayer from '../color/PickLayer.svelte';
  import WatermarkLayer from '../edit/WatermarkLayer.svelte';
  import type { WatermarkTool } from '../edit/watermark-tool.svelte';
  import ScanSweep from '../ocr/ScanSweep.svelte';
  import TextLayer from '../ocr/TextLayer.svelte';
  import { frameStepTime, stepSpeedRate, type VideoEditDocument } from '../video/video-edit.svelte';
  import VideoControls from '../video/VideoControls.svelte';
  import EmptyState from './EmptyState.svelte';
  import Hud from './Hud.svelte';
  import { glide, isMoving, recentSamples, releaseVelocity, type Sample } from './inertia';
  import { LatestLoader, SKIPPED } from './latest';
  import {
    cssMatrix,
    flipHorizontal,
    flipVertical,
    orientationMatrix,
    orientedSize,
    reorientView,
    rotate,
    UPRIGHT,
    type Orientation,
  } from './orientation';
  import { pastRendition, tileLevel, visibleTiles } from './tiles';
  import type { DisplayEvent } from './types';
  import type { ViewerState } from './viewer-state.svelte';
  import {
    anchorAt,
    carryView,
    clampScale,
    clampView,
    distance,
    midpoint,
    modeView,
    stepScale,
    wheelAction,
    zoomAround,
    zoomPercent,
    type Point,
    type Size,
    type View,
    type ZoomMode,
  } from './zoom';

  /** WebKit's trackpad pinch event on macOS; not in the DOM typings. */
  interface GestureEvent extends UIEvent {
    readonly scale: number;
    readonly clientX: number;
    readonly clientY: number;
  }

  interface Props {
    viewer: ViewerState;
    onopen: () => void;
    onopenphotos?: () => void;
    pickingPhotos?: boolean;
    /** Opens a file from the empty state's recent list. */
    onopenrecent: (path: string) => void;
    /** Fires when a rendition reaches the screen (used by the P0 measurements and the slideshow). */
    ondisplay?: (event: DisplayEvent) => void;
    /**
     * A file is being dragged over the window; the empty state and error
     * messages step aside so they do not show through the drop prompt.
     */
    dropping?: boolean;
    /** Full screen: the pointer hides along with the HUD. */
    immersive?: boolean;
    /** Shown instead of `viewer.current` while editing: its edit state's image. */
    edited?: OpenedImage | null;
    /** Turns the image for the HUD's turn button instead of turning the view (edit mode). */
    onturn?: () => void;
    /** The HUD's turn button works; off while an edit tool holds the image. */
    turnable?: boolean;
    /** What OCR read in the image shown (DESIGN.md §6.9), drawn as selectable text over it. */
    text?: OcrDocument | null;
    /** OCR is reading the image shown: a light sweeps down it. */
    reading?: boolean;
    /** Copies formatted text from the text layer (`TextLayer`'s `oncopy`). */
    oncopytext?: (text: string, announce: boolean) => Promise<boolean>;
    /** The eyedropper (DESIGN.md §6.10): a crosshair and loupe over the image, where clicks pick instead of panning. */
    picking?: boolean;
    /** A click or Return picked `pixel` of `image`, the image shown. */
    onpick?: (image: OpenedImage, pixel: Point) => void;
    /**
     * A new image of the same proportions keeps the zoom and position the user chose, rather than
     * fitting: the adjust and watermark tools' previews, so a detail stays in view while a slider
     * moves and a mark can be dragged on a zoomed image.
     */
    keepView?: boolean;
    /** The watermark tool's mark, or its tiles, which a drag on the image moves (DESIGN.md §6.10). */
    watermark?: WatermarkTool | null;
    /** Called when a Live Photo or Motion Photo video fails to play. */
    onmotionerror?: () => void;
    /** Active lossless video edit session (`VideoEditPanel`), when open. */
    videoEdit?: VideoEditDocument | null;
    /** Called when the user clicks "Save Current Frame" in the video controls. */
    oncaptureframe?: () => void;
    /** Called when a standalone video fails to load or play. */
    onvideoerror?: () => void;
    /** Suspends Live Photo / video playback while overlays like Compare are open. */
    paused?: boolean;
  }

  let {
    viewer,
    onopen,
    onopenphotos,
    pickingPhotos = false,
    onopenrecent,
    ondisplay,
    dropping = false,
    immersive = false,
    edited = null,
    onturn,
    turnable = true,
    text = null,
    reading = false,
    oncopytext = async () => false,
    picking = false,
    onpick,
    keepView = false,
    watermark = null,
    onmotionerror,
    videoEdit = null,
    oncaptureframe,
    onvideoerror,
    paused = false,
  }: Props = $props();

  /** The image to show. */
  const target = $derived(edited ?? viewer.current);

  /** What the `<img>` element shows: the display rendition, or the original. */
  interface Shown {
    image: OpenedImage;
    url: string;
    /** Width of the decoded bitmap in pixels. */
    pixels: number;
    full: boolean;
  }

  const HUD_HIDE_DELAY_MS = 1600;
  /** Neighbors whose display renditions are decoded ahead, nearest first. */
  const PREFETCH_OFFSETS = [1, -1, 2, -2];

  let canvas: HTMLDivElement;
  let viewport = $state<Size>({ width: 0, height: 0 });
  let dpr = $state(window.devicePixelRatio || 1);
  let view = $state<View>({ scale: 1, x: 0, y: 0 });
  /** How the view turns and flips the current image; every image opens upright. */
  let orientation = $state<Orientation>(UPRIGHT);
  /** The mode the view keeps while the window resizes; null after the user zooms or pans. */
  let mode = $state<ZoomMode | null>('fit');
  let shown = $state<Shown | null>(null);
  let failed = $state(false);
  let hudRecent = $state(true);
  let hudHovered = $state(false);
  /** A one-pointer pan, in canvas coordinates. */
  let drag = $state<{ x: number; y: number; view: View } | null>(null);
  /** Pointers on the canvas, in canvas coordinates, in the order they went down. */
  const pointers = new Map<number, Point>();
  /** A two-finger pinch: the view and finger positions when it started. */
  let pinch: { base: View; from: [Point, Point] } | null = null;
  /** A WebKit trackpad pinch in progress. */
  let gesture: { base: View; anchor: Point } | null = null;
  /** Recent pointer positions of the drag, for the glide after release. */
  let samples: Sample[] = [];
  let glideFrame = 0;

  /** Increments per image so results for an image no longer selected are dropped. */
  let loadToken = 0;
  /** Display renditions, one at a time: images skipped past are never decoded. */
  const displays = new LatestLoader(decodeImage);
  let fullRequestedFor: number | null = null;
  /** The image whose decoded pixels Rust keeps for its tiles. */
  let tiledImage: number | null = null;
  /** Tiles of the current image that have loaded, by key. */
  let loadedTiles = new Set<string>();
  /** The image the pick loupe draws tiles of, whose decoded copy Rust drops once picking ends. */
  let pickedImage: number | null = null;
  let pickLayer = $state<ReturnType<typeof PickLayer>>();
  let hudTimer: ReturnType<typeof setTimeout> | undefined;
  let motionPlaying = $state(false);
  let motionMuted = $state(false);
  let videoEl = $state<HTMLVideoElement | null>(null);

  // Standalone video playback state.
  let standaloneVideoEl = $state<HTMLVideoElement | null>(null);
  let videoPlaying = $state(false);
  let videoTime = $state(0);
  let videoDuration = $state(0);
  let videoBuffered = $state(0);
  let videoRate = $state(1);
  let videoLoop = $state(false);
  let videoMuted = $state(false);
  let videoVolume = $state(1);
  let videoDims = $state<Size | null>(null);
  let videoScrubbing = $state(false);
  let videoRaf = 0;

  const isVideo = $derived(Boolean(shown?.image.info.video));
  const videoInfo = $derived(shown?.image.info.video ?? null);

  const motionKind = $derived(
    shown && !isVideo && !paused && edited === null && !picking && !watermark && !text
      ? (shown.image.info.motion ?? null)
      : null,
  );
  const motionShortcut = $derived(shortcutLabel('playLivePhoto', settings.value.shortcuts));

  const ready = $derived(viewport.width > 0 && viewport.height > 0);
  /** The image's or video's own size, which the media element and the tiles use. */
  const imageSize = $derived<Size | null>(
    shown
      ? isVideo && videoDims
        ? videoDims
        : { width: shown.image.info.width, height: shown.image.info.height }
      : null,
  );
  /** The size on screen, after turning; all zoom and pan math uses this. */
  const size = $derived<Size | null>(imageSize && orientedSize(imageSize, orientation));
  const matrix = $derived(imageSize && orientationMatrix(orientation, imageSize));
  const transform = $derived(
    matrix ? `translate(${view.x}px, ${view.y}px) scale(${view.scale}) ${cssMatrix(matrix)}` : 'none',
  );
  /** The part of the image on screen, for the scan sweep. */
  const onScreen = $derived.by(() => {
    if (!size) return null;
    const left = Math.max(view.x, 0);
    const top = Math.max(view.y, 0);
    const right = Math.min(view.x + size.width * view.scale, viewport.width);
    const bottom = Math.min(view.y + size.height * view.scale, viewport.height);
    return right > left && bottom > top ? { x: left, y: top, width: right - left, height: bottom - top } : null;
  });
  const zoom = $derived(view.scale * dpr);
  /** Zoomed past the pixels the `<img>` element holds. */
  const zoomedPast = $derived(
    shown !== null &&
      !isVideo &&
      !shown.full &&
      pastRendition(zoom, shown.image.info.width, shown.pixels),
  );
  /**
   * Formats decoded in Rust get full-resolution tiles over the rendition
   * instead of a re-encoded original; formats the webview decodes swap in
   * the original, which is faster and lighter for them (docs/perf/p1.md).
   */
  const tiles = $derived(
    zoomedPast && shown !== null && imageSize !== null && !shown.image.webviewNative
      ? visibleTiles(imageSize, view, viewport, tileLevel(zoom), 1, orientation)
      : [],
  );
  const pannable = $derived(
    size !== null &&
      (size.width * view.scale > viewport.width + 0.5 ||
        size.height * view.scale > viewport.height + 0.5),
  );
  const errorKey = $derived.by<MessageKey>(() => {
    if (viewer.error === 'noPreview') return 'format.noPreview';
    if (viewer.error === 'codecMissing') return `format.codecMissing.${viewer.codecHint}`;
    return `error.${viewer.error ?? 'decode'}`;
  });

  /**
   * The Microsoft Store page of each extension Windows' HEIF decoder needs
   * (DESIGN.md §6.1), opened in the Store app; the main window may open only these.
   */
  const STORE_PAGES: Partial<Record<CodecHint, string>> = {
    heifImageExtensions: 'ms-windows-store://pdp/?ProductId=9PMMSR1CGPWG',
    hevcVideoExtensions: 'ms-windows-store://pdp/?ProductId=9NMZLZ57R3T7',
  };
  const storePage = $derived(viewer.error === 'codecMissing' ? STORE_PAGES[viewer.codecHint] : undefined);

  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      // Ignore 0×0 measurements when the window is minimized so `ready` stays
      // true and zoom/pan/rotation are preserved on restore (#46).
      if (width > 0 && height > 0) viewport = { width, height };
    });
    observer.observe(canvas);
    return () => observer.disconnect();
  });

  // The device pixel ratio changes when the window moves between displays.
  $effect(() => {
    const query = matchMedia(`(resolution: ${dpr}dppx)`);
    const update = () => (dpr = window.devicePixelRatio || 1);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });

  // Registered by hand because they must not be passive. WebKit on macOS
  // reports trackpad pinches as gesture events rather than wheel events.
  $effect(() => {
    const gestureStart = ongesturestart as EventListener;
    const gestureChange = ongesturechange as EventListener;
    canvas.addEventListener('wheel', onwheel, { passive: false });
    canvas.addEventListener('gesturestart', gestureStart, { passive: false });
    canvas.addEventListener('gesturechange', gestureChange, { passive: false });
    canvas.addEventListener('gestureend', ongestureend);
    return () => {
      canvas.removeEventListener('wheel', onwheel);
      canvas.removeEventListener('gesturestart', gestureStart);
      canvas.removeEventListener('gesturechange', gestureChange);
      canvas.removeEventListener('gestureend', ongestureend);
    };
  });

  $effect(() => () => {
    clearTimeout(hudTimer);
    stopGlide();
    cancelAnimationFrame(videoRaf);
    releaseTiles();
  });

  // Keep standalone video orientation synced with the active lossless edit session,
  // resetting back to UPRIGHT when exiting edit mode or switching to a non-editable video.
  $effect(() => {
    if (!isVideo) return;
    const next = videoEdit?.editable ? videoEdit.orientation : UPRIGHT;
    untrack(() => {
      if (next.turns !== orientation.turns || next.mirrored !== orientation.mirrored) {
        reorient({ turns: next.turns, mirrored: next.mirrored });
      }
    });
  });

  // Reflect audio stripping immediately during edit preview.
  $effect(() => {
    if (!standaloneVideoEl || !isVideo) return;
    standaloneVideoEl.muted = videoMuted || Boolean(videoEdit?.editable && videoEdit.muteAudio);
  });

  // Smooth playhead updates and edit-trim loop clamping while playing.
  $effect(() => {
    if (!videoPlaying || !standaloneVideoEl) {
      cancelAnimationFrame(videoRaf);
      videoRaf = 0;
      return;
    }
    const tick = () => {
      const el = standaloneVideoEl;
      if (!el || !videoPlaying) return;
      videoTime = el.currentTime;
      if (videoEdit?.editable && !el.seeking && !videoScrubbing && el.currentTime >= videoEdit.trimEnd - 0.005) {
        if (videoLoop) {
          el.currentTime = videoEdit.trimStart;
          videoTime = videoEdit.trimStart;
        } else {
          el.pause();
          el.currentTime = videoEdit.trimEnd;
          videoTime = videoEdit.trimEnd;
          return;
        }
      }
      videoRaf = requestAnimationFrame(tick);
    };
    videoRaf = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(videoRaf);
      videoRaf = 0;
    };
  });

  // A newly selected image, or a new edit of it: decode its display
  // rendition, then fit it.
  $effect(() => {
    const image = target;
    if (image && ready) untrack(() => void show(image));
  });

  // An error, or no image left (the last one went to the trash).
  $effect(() => {
    if (viewer.error || !target) {
      untrack(() => {
        loadToken++;
        fullRequestedFor = null;
        shown = null;
        releaseTiles();
      });
    }
  });

  $effect(() => {
    if (tiles.length > 0 && shown) tiledImage = shown.image.id;
  });

  // Keep the zoom mode while the window resizes; otherwise keep the image in bounds.
  $effect(() => {
    const area = viewport;
    const ratio = dpr;
    untrack(() => {
      if (size) view = mode ? modeView(mode, size, area, ratio) : clampView(view, size, area);
    });
  });

  $effect(() => {
    if (zoomedPast && !isVideo && shown?.image.webviewNative) untrack(loadFull);
  });

  // Decode the neighbors' display renditions ahead of time when browsing; skip live edit preview ticks and videos.
  $effect(() => {
    const id = viewer.current?.id;
    if (id === undefined || edited !== null) return;
    untrack(() => {
      const width = viewport.width * dpr;
      const height = viewport.height * dpr;
      for (const offset of PREFETCH_OFFSETS) {
        const entry = viewer.entries[viewer.index + offset];
        if (!entry || entry.video) continue;
        viewer
          .neighbor(offset)
          ?.then((next) => {
            if (!next.info.video) return decodeImage(displayUrl(next.id, width, height));
          })
          .catch(() => {});
      }
    });
  });

  async function show(image: OpenedImage): Promise<void> {
    const token = ++loadToken;
    if (tiledImage !== image.id) releaseTiles();
    loadedTiles = new Set();

    if (image.info.video) {
      failed = false;
      stopGlide();
      videoPlaying = false;
      videoTime = 0;
      videoDuration = image.info.video.durationSecs;
      videoBuffered = 0;
      videoDims =
        image.info.width > 0 && image.info.height > 0
          ? { width: image.info.width, height: image.info.height }
          : null;
      const next = videoDims ?? { width: 1, height: 1 };
      mode = mode === 'fill' ? 'fill' : 'fit';
      orientation = UPRIGHT;
      view = videoDims ? modeView(mode, next, viewport, dpr) : { scale: 1, x: 0, y: 0 };
      shown = { image, url: videoUrl(image.id), pixels: next.width, full: true };
      fullRequestedFor = null;
      ondisplay?.({ image, variant: 'display' });
      return;
    }

    standaloneVideoEl?.pause();
    videoDims = null;
    videoPlaying = false;
    const url = displayUrl(image.id, viewport.width * dpr, viewport.height * dpr);
    try {
      const bitmap = await displays.request(url);
      if (bitmap === SKIPPED || token !== loadToken) return;
      failed = false;
      stopGlide();
      const next = { width: image.info.width, height: image.info.height };
      const kept =
        keepView && mode === null && shown
          ? carryView(view, { width: shown.image.info.width, height: shown.image.info.height }, next)
          : null;
      if (kept) {
        view = clampView(kept, orientedSize(next, orientation), viewport);
      } else {
        // Fill stays on from one image to the next; anything else fits.
        mode = mode === 'fill' ? 'fill' : 'fit';
        orientation = UPRIGHT;
        view = modeView(mode, next, viewport, dpr);
      }
      shown = { image, url, pixels: bitmap.naturalWidth, full: false };
      fullRequestedFor = null;
      ondisplay?.({ image, variant: 'display' });
    } catch {
      if (token !== loadToken) return;
      failed = true;
      fullRequestedFor = null;
      shown = null;
    }
  }

  /** Swaps in the original for a format the webview decodes. */
  function loadFull(): void {
    const target = shown;
    if (!target || fullRequestedFor === target.image.id) return;
    const imageId = target.image.id;
    fullRequestedFor = imageId;
    const token = loadToken;
    const url = fullUrl(imageId);
    decodeImage(url)
      .then((bitmap) => {
        if (token !== loadToken || shown?.image.id !== imageId) return;
        shown = { ...target, url, pixels: bitmap.naturalWidth, full: true };
        ondisplay?.({ image: target.image, variant: 'full' });
      })
      // The display rendition stays on screen; clear the flag so a later retry can run.
      .catch(() => {
        if (fullRequestedFor === imageId) fullRequestedFor = null;
      });
  }

  /** Reports full resolution on screen once every wanted tile has loaded. */
  function tileLoaded(key: string): void {
    loadedTiles.add(key);
    if (shown && tiles.every((tile) => loadedTiles.has(tile.key))) {
      ondisplay?.({ image: shown.image, variant: 'full' });
    }
  }

  /** Lets Rust drop the decoded image once its tiles are no longer needed. */
  function releaseTiles(): void {
    if (tiledImage === null) return;
    void api.releaseTiles(tiledImage);
    tiledImage = null;
  }

  // The loupe's tiles and the picks share Rust's decoded copy of the image; it goes when
  // picking ends, unless the viewer draws its own tiles from it.
  $effect(() => {
    const id = picking && shown ? shown.image.id : null;
    untrack(() => {
      if (pickedImage !== null && pickedImage !== id && pickedImage !== tiledImage) {
        void api.releaseTiles(pickedImage);
      }
      pickedImage = id;
    });
  });

  // Stop Live/Motion Photo playback when switching images or entering tools/overlays.
  $effect(() => {
    const active = motionKind !== null;
    const _targetId = target?.id;
    const _paused = paused;
    void _targetId;
    void _paused;
    if (!active) untrack(stopMotion);
    else untrack(stopMotion);
  });

  function stopMotion(): void {
    motionPlaying = false;
    if (videoEl) {
      videoEl.pause();
      try {
        videoEl.currentTime = 0;
      } catch {
        // Metadata may not be loaded yet.
      }
    }
  }

  function toggleMute(event: MouseEvent): void {
    event.stopPropagation();
    motionMuted = !motionMuted;
    if (videoEl) videoEl.muted = motionMuted;
  }

  /** Starts or stops Live Photo / Motion Photo video playback. */
  export function toggleMotion(): void {
    if (!motionKind || !videoEl) return;
    if (motionPlaying) {
      stopMotion();
      return;
    }
    const video = videoEl;
    motionPlaying = true;
    try {
      video.currentTime = 0;
    } catch {
      // Metadata may still be loading.
    }
    video.muted = motionMuted;
    const play = video.play();
    if (!play) return;
    play.catch((error: unknown) => {
      if (!motionPlaying || video !== videoEl) return;
      const name = error instanceof DOMException ? error.name : '';
      if (name === 'AbortError') return;
      if (name === 'NotAllowedError' && !motionMuted) {
        motionMuted = true;
        video.muted = true;
        video.play().catch((retryError: unknown) => {
          if (!motionPlaying || video !== videoEl) return;
          const retryName = retryError instanceof DOMException ? retryError.name : '';
          if (retryName === 'AbortError') return;
          stopMotion();
          onmotionerror?.();
        });
        return;
      }
      stopMotion();
      onmotionerror?.();
    });
  }

  /** Zooms around `anchor`, the viewport center by default. */
  function zoomTo(
    scale: number,
    anchor: Point = { x: viewport.width / 2, y: viewport.height / 2 },
  ): void {
    if (!size) return;
    stopGlide();
    mode = null;
    view = clampView(zoomAround(view, clampScale(scale, dpr), anchor), size, viewport);
  }

  function pointIn(event: { clientX: number; clientY: number }): Point {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function onwheel(event: WheelEvent): void {
    if (!size) return;
    event.preventDefault();
    // WebKit may send wheel events during its own pinch gesture; that one wins.
    if (gesture) return;
    const action = wheelAction(event, viewport.height);
    if ('zoom' in action) {
      zoomTo(view.scale * action.zoom, pointIn(event));
    } else if (pannable) {
      stopGlide();
      mode = null;
      view = clampView(
        { scale: view.scale, x: view.x + action.pan.x, y: view.y + action.pan.y },
        size,
        viewport,
      );
    }
  }

  function onpointerdown(event: PointerEvent): void {
    // Only an image on screen pans; capturing the pointer over the empty
    // state would retarget its buttons' clicks to the canvas.
    if (!shown || viewer.error || failed) return;
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    stopGlide();
    canvas.setPointerCapture(event.pointerId);
    const at = pointIn(event);
    pointers.set(event.pointerId, at);
    if (pointers.size === 2) startPinch();
    else if (pointers.size === 1 && pannable) startDrag(at, event.timeStamp);
  }

  function startDrag(at: Point, time: number): void {
    drag = { x: at.x, y: at.y, view };
    samples = [{ t: time, ...at }];
  }

  function startPinch(): void {
    const [a, b] = [...pointers.values()];
    if (!a || !b) return;
    drag = null;
    pinch = { base: view, from: [a, b] };
  }

  function onpointermove(event: PointerEvent): void {
    revealHud();
    if (!pointers.has(event.pointerId) || !size) return;
    const at = pointIn(event);
    pointers.set(event.pointerId, at);
    if (pinch) {
      const [a, b] = [...pointers.values()];
      if (!a || !b) return;
      const [from0, from1] = pinch.from;
      const ratio = distance(a, b) / Math.max(1, distance(from0, from1));
      const scale = clampScale(pinch.base.scale * ratio, dpr);
      mode = null;
      view = clampView(anchorAt(pinch.base, scale, midpoint(from0, from1), midpoint(a, b)), size, viewport);
    } else if (drag) {
      mode = null;
      samples.push({ t: event.timeStamp, ...at });
      if (samples.length > 32) samples = recentSamples(samples, event.timeStamp);
      view = clampView(
        { scale: drag.view.scale, x: drag.view.x + at.x - drag.x, y: drag.view.y + at.y - drag.y },
        size,
        viewport,
      );
    }
  }

  function onpointerup(event: PointerEvent): void {
    if (!pointers.delete(event.pointerId)) return;
    if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
    if (pinch) {
      if (pointers.size < 2) {
        pinch = null;
        // A finger still down keeps panning from where it is.
        const [rest] = [...pointers.values()];
        if (rest && pannable) startDrag(rest, event.timeStamp);
      }
      return;
    }
    if (!drag || pointers.size > 0) return;
    const velocity = releaseVelocity(samples, event.timeStamp);
    drag = null;
    if (event.type === 'pointerup' && isMoving(velocity) && !reducedMotion()) startGlide(velocity);
  }

  /** Keeps a released pan moving and slows it down, stopping at the image's edges. */
  function startGlide(initial: Point): void {
    let velocity = initial;
    let last = performance.now();
    const step = (now: number) => {
      glideFrame = 0;
      if (!size) return;
      const moved = glide(velocity, Math.max(0, now - last));
      last = now;
      const target = { scale: view.scale, x: view.x + moved.dx, y: view.y + moved.dy };
      const next = clampView(target, size, viewport);
      velocity = {
        x: next.x === target.x ? moved.velocity.x : 0,
        y: next.y === target.y ? moved.velocity.y : 0,
      };
      view = next;
      if (isMoving(velocity)) glideFrame = requestAnimationFrame(step);
    };
    glideFrame = requestAnimationFrame(step);
  }

  function stopGlide(): void {
    cancelAnimationFrame(glideFrame);
    glideFrame = 0;
  }

  function ongesturestart(event: GestureEvent): void {
    event.preventDefault();
    stopGlide();
    gesture = { base: view, anchor: pointIn(event) };
  }

  function ongesturechange(event: GestureEvent): void {
    event.preventDefault();
    if (!gesture || !size) return;
    mode = null;
    const scale = clampScale(gesture.base.scale * event.scale, dpr);
    view = clampView(zoomAround(gesture.base, scale, gesture.anchor), size, viewport);
  }

  function ongestureend(): void {
    gesture = null;
  }

  function ondblclick(event: MouseEvent): void {
    if (!size) return;
    if (mode !== 'fit') return fit();
    zoomTo((zoom < 0.999 ? 1 : 2) / dpr, pointIn(event));
  }

  function revealHud(): void {
    hudRecent = true;
    clearTimeout(hudTimer);
    hudTimer = setTimeout(() => (hudRecent = false), HUD_HIDE_DELAY_MS);
  }

  export function zoomIn(): void {
    zoomTo(stepScale(view.scale, 1, dpr));
  }

  export function zoomOut(): void {
    zoomTo(stepScale(view.scale, -1, dpr));
  }

  export function fit(): void {
    setMode('fit');
  }

  /** Fit, or fill when the image already fits (the `0` key and the HUD button). */
  export function toggleFit(): void {
    setMode(mode === 'fit' ? 'fill' : 'fit');
  }

  function setMode(next: ZoomMode): void {
    if (!size) return;
    stopGlide();
    mode = next;
    view = modeView(next, size, viewport, dpr);
  }

  export function actualSize(): void {
    zoomTo(1 / dpr);
  }

  export function toggleZoom(): void {
    if (zoomPercent(view.scale, dpr) === 100) fit();
    else actualSize();
  }

  /** Turns the view a quarter clockwise (1) or counterclockwise (-1). */
  export function turn(direction: 1 | -1): void {
    reorient(rotate(orientation, direction));
  }

  export function flip(axis: 'horizontal' | 'vertical'): void {
    reorient(axis === 'horizontal' ? flipHorizontal(orientation) : flipVertical(orientation));
  }

  /**
   * Decodes the display rendition `image` would be shown with, so showing it next is immediate.
   * A tool previewing its changes waits for this before handing over each preview, since a
   * rendition still loading when the next image comes is dropped.
   */
  export async function preload(image: OpenedImage): Promise<void> {
    await decodeImage(displayUrl(image.id, viewport.width * dpr, viewport.height * dpr));
  }

  /** Keeps the zoom mode, or the zoom and the point at the center, across a turn or flip. */
  function reorient(next: Orientation): void {
    if (!imageSize) return;
    stopGlide();
    const previous = orientation;
    orientation = next;
    const shownSize = orientedSize(imageSize, next);
    const center = { x: viewport.width / 2, y: viewport.height / 2 };
    view = mode
      ? modeView(mode, shownSize, viewport, dpr)
      : clampView(reorientView(view, previous, next, imageSize, center), shownSize, viewport);
  }

  /** Measurement hook: places the image directly. */
  export function setView(next: View): void {
    stopGlide();
    mode = null;
    view = next;
  }

  /** Measurement hook: the current geometry. */
  export function snapshot(): { view: View; viewport: Size; dpr: number } {
    return { view: $state.snapshot(view), viewport: $state.snapshot(viewport), dpr };
  }

  /** Hands a key to the eyedropper while it is on; whether it took it (arrows and Return). */
  export function pickKey(event: KeyboardEvent): boolean {
    return pickLayer?.key(event) ?? false;
  }

  function onVideoMetadata(): void {
    const el = standaloneVideoEl;
    if (!el || !shown?.image.info.video) return;
    if (Number.isFinite(el.duration) && el.duration > 0) videoDuration = el.duration;
    el.playbackRate = videoRate;
    el.loop = videoLoop && !videoEdit;
    el.volume = videoVolume;
    el.muted = videoMuted || Boolean(videoEdit?.muteAudio);
    if (!videoDims && el.videoWidth > 0 && el.videoHeight > 0) {
      const next = { width: el.videoWidth, height: el.videoHeight };
      videoDims = next;
      mode = 'fit';
      view = modeView('fit', orientedSize(next, orientation), viewport, dpr);
    }
  }

  function onVideoProgress(): void {
    const el = standaloneVideoEl;
    if (!el || el.buffered.length === 0) return;
    videoBuffered = el.buffered.end(el.buffered.length - 1);
  }

  export function toggleVideoPlayback(): void {
    const el = standaloneVideoEl;
    if (!el || !isVideo) return;
    if (el.paused) {
      if (videoEdit && (el.currentTime < videoEdit.trimStart || el.currentTime >= videoEdit.trimEnd - 0.01)) {
        el.currentTime = videoEdit.trimStart;
      } else if (el.ended) {
        el.currentTime = 0;
      }
      el.playbackRate = videoRate;
      el.muted = videoMuted || Boolean(videoEdit?.muteAudio);
      el.play().catch((error: unknown) => {
        const name = error instanceof DOMException ? error.name : '';
        if (name === 'AbortError') return;
        if (name === 'NotAllowedError' && !videoMuted) {
          videoMuted = true;
          el.muted = true;
          el.play().catch(() => onvideoerror?.());
          return;
        }
        onvideoerror?.();
      });
    } else {
      el.pause();
    }
  }

  export function seekVideoTo(time: number): void {
    const el = standaloneVideoEl;
    if (!el || !isVideo) return;
    const maxTime = videoDuration > 0 ? videoDuration : el.duration || 0;
    const clamped = Math.max(0, Math.min(maxTime, time));
    el.currentTime = clamped;
    videoTime = clamped;
    revealHud();
  }

  export function seekVideoBy(deltaSecs: number): void {
    seekVideoTo((standaloneVideoEl?.currentTime ?? videoTime) + deltaSecs);
  }

  export function stepVideoFrame(delta: -1 | 1): void {
    const el = standaloneVideoEl;
    if (!el || !isVideo) return;
    el.pause();
    const fps = videoInfo?.fps || 30;
    const next = frameStepTime(el.currentTime, videoDuration || el.duration || 0, fps, delta);
    el.currentTime = next;
    videoTime = next;
    revealHud();
  }

  export function setVideoRate(rate: number): void {
    videoRate = rate;
    if (standaloneVideoEl) standaloneVideoEl.playbackRate = rate;
    revealHud();
  }

  export function stepVideoSpeed(delta: -1 | 1): void {
    setVideoRate(stepSpeedRate(videoRate, delta));
  }

  export function toggleVideoMute(): void {
    if (videoEdit?.editable && videoEdit.muteAudio) return;
    videoMuted = !videoMuted;
    if (standaloneVideoEl) {
      standaloneVideoEl.muted = videoMuted;
    }
    revealHud();
  }

  export function setVideoVolume(vol: number): void {
    if (videoEdit?.editable && videoEdit.muteAudio) return;
    const clamped = Math.max(0, Math.min(1, vol));
    videoVolume = clamped;
    if (clamped > 0 && videoMuted) videoMuted = false;
    if (standaloneVideoEl) {
      standaloneVideoEl.volume = clamped;
      standaloneVideoEl.muted = videoMuted;
    }
    revealHud();
  }

  export function pauseVideo(): void {
    standaloneVideoEl?.pause();
  }

  export function toggleVideoLoop(): void {
    videoLoop = !videoLoop;
    if (standaloneVideoEl) standaloneVideoEl.loop = videoLoop && !videoEdit?.editable;
    revealHud();
  }

  export function getVideoCurrentTime(): number {
    return standaloneVideoEl?.currentTime ?? videoTime;
  }

  export async function captureVideoFrame(
    format: 'png' | 'jpeg' = 'png',
    quality = 92,
  ): Promise<Uint8Array | null> {
    const el = standaloneVideoEl;
    if (
      !el ||
      !isVideo ||
      el.readyState < HTMLMediaElement.HAVE_CURRENT_DATA ||
      el.videoWidth === 0 ||
      el.videoHeight === 0
    ) {
      return null;
    }
    const w = el.videoWidth;
    const h = el.videoHeight;
    const outSize = orientedSize({ width: w, height: h }, orientation);
    const canvasEl = document.createElement('canvas');
    canvasEl.width = outSize.width;
    canvasEl.height = outSize.height;
    const ctx = canvasEl.getContext('2d');
    if (!ctx) return null;
    const mat = orientationMatrix(orientation, { width: w, height: h });
    ctx.setTransform(mat.a, mat.b, mat.c, mat.d, mat.e, mat.f);
    ctx.drawImage(el, 0, 0, w, h);
    const mime = format === 'jpeg' ? 'image/jpeg' : 'image/png';
    const blob = await new Promise<Blob | null>((resolve) =>
      canvasEl.toBlob(resolve, mime, format === 'jpeg' ? quality / 100 : undefined),
    );
    if (!blob) return null;
    return new Uint8Array(await blob.arrayBuffer());
  }
</script>

<div class="viewer">
  <div
    bind:this={canvas}
    class="canvas"
    class:pannable
    class:dragging={drag !== null}
    class:no-cursor={immersive && !hudRecent && !hudHovered && drag === null}
    role="presentation"
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={onpointerup}
    {ondblclick}
  >
    {#if viewer.error || failed}
      <div class="message" class:covered={dropping}>
        <TriangleExclamationPoint size={32} strokeWidth={1.25} />
        <p>{t(errorKey)}</p>
        {#if storePage}
          {@const page = storePage}
          <Button variant="primary" onclick={() => void openUrl(page)}>{t('format.getFromStore')}</Button>
        {/if}
      </div>
    {:else if shown}
      {#if isVideo && imageSize}
        {#key shown.image.id}
          <video
            bind:this={standaloneVideoEl}
            class="image"
            class:pixelated={zoom >= 4}
            src={shown.url}
            crossorigin="anonymous"
            playsinline
            preload="auto"
            loop={videoLoop && !videoEdit?.editable}
            muted={videoMuted || Boolean(videoEdit?.editable && videoEdit.muteAudio)}
            style:width="{imageSize.width}px"
            style:height="{imageSize.height}px"
            style:transform={transform}
            onloadedmetadata={onVideoMetadata}
            onprogress={onVideoProgress}
            onplay={() => (videoPlaying = true)}
            onpause={() => (videoPlaying = false)}
            onended={() => {
              if (videoEdit?.editable && videoLoop && standaloneVideoEl) {
                standaloneVideoEl.currentTime = videoEdit.trimStart;
                videoTime = videoEdit.trimStart;
                standaloneVideoEl.play().catch(() => {
                  videoPlaying = false;
                });
                return;
              }
              videoPlaying = false;
              videoTime = standaloneVideoEl?.currentTime ?? videoDuration;
            }}
            ontimeupdate={() => {
              if (!videoPlaying && standaloneVideoEl) videoTime = standaloneVideoEl.currentTime;
            }}
            onerror={() => onvideoerror?.()}
          ></video>
        {/key}
      {:else}
        <img
          class="image"
          src={shown.url}
          alt={shown.image.name}
          draggable="false"
          class:pixelated={zoom >= 4}
          style:width="{shown.image.info.width}px"
          style:height="{shown.image.info.height}px"
          style:transform={transform}
        />
      {/if}
      {#if tiles.length > 0}
        <div
          class="tiles"
          class:pixelated={zoom >= 4}
          style:width="{shown.image.info.width}px"
          style:height="{shown.image.info.height}px"
          style:transform={transform}
        >
          {#each tiles as tile (tile.key)}
            <img
              src={tileUrl(shown.image.id, tile.level, tile.x, tile.y)}
              alt=""
              draggable="false"
              decoding="async"
              style:left="{tile.left}px"
              style:top="{tile.top}px"
              style:width="{tile.width}px"
              style:height="{tile.height}px"
              onload={() => tileLoaded(tile.key)}
            />
          {/each}
        </div>
      {/if}
      {#if motionKind}
        {#key shown.image.id}
          <video
            bind:this={videoEl}
            class="motion-video"
            class:playing={motionPlaying}
            src={motionUrl(shown.image.id)}
            playsinline
            preload="metadata"
            muted={motionMuted}
            style:width="{shown.image.info.width}px"
            style:height="{shown.image.info.height}px"
            style:transform={transform}
            onended={stopMotion}
            onerror={() => {
              if (motionPlaying) {
                stopMotion();
                onmotionerror?.();
              }
            }}
          ></video>
        {/key}
      {/if}
      {#if matrix && text && text.width === shown.image.info.width && text.height === shown.image.info.height}
        <TextLayer result={text} {transform} {matrix} {view} oncopy={oncopytext} />
      {:else if reading && onScreen}
        <ScanSweep rect={onScreen} />
      {/if}
      {#if picking && matrix}
        {@const image = shown.image}
        {#key image.id}
          <PickLayer
            bind:this={pickLayer}
            {image}
            url={shown.url}
            {view}
            {matrix}
            {viewport}
            onpick={(pixel) => onpick?.(image, pixel)}
          />
        {/key}
      {/if}
      {#if watermark && matrix && imageSize}
        <WatermarkLayer tool={watermark} {view} {matrix} size={imageSize} />
      {/if}
    {:else if !viewer.current}
      <div class="message" class:covered={dropping}><EmptyState {onopen} {onopenphotos} {pickingPhotos} {onopenrecent} /></div>
    {/if}
  </div>

  {#if shown && motionKind && !viewer.error && !failed && !dropping}
    <div
      class="motion-pill"
      class:playing={motionPlaying}
      class:faded={immersive && !hudRecent && !hudHovered && !motionPlaying}
      role="group"
      aria-label={t(motionKind === 'livePhoto' ? 'motion.live' : 'motion.motion')}
      onpointerdown={(event) => event.stopPropagation()}
      onpointerenter={() => (hudHovered = true)}
      onpointerleave={() => (hudHovered = false)}
    >
      <Tooltip.Root>
        <Tooltip.Trigger>
          {#snippet child({ props })}
            <button
              {...props}
              type="button"
              class="motion-toggle"
              aria-pressed={motionPlaying}
              onclick={() => toggleMotion()}
            >
              <CircleDot size={14} strokeWidth={1.75} />
              <span>{t(motionKind === 'livePhoto' ? 'motion.live' : 'motion.motion')}</span>
            </button>
          {/snippet}
        </Tooltip.Trigger>
        <TooltipContent
          text={t(motionPlaying ? 'motion.stopTooltip' : 'motion.playTooltip')}
          shortcut={motionShortcut}
          side="bottom"
        />
      </Tooltip.Root>
      <span class="motion-divider"></span>
      <Tooltip.Root>
        <Tooltip.Trigger>
          {#snippet child({ props })}
            <button
              {...props}
              type="button"
              class="motion-mute"
              aria-label={t(motionMuted ? 'motion.unmute' : 'motion.mute')}
              aria-pressed={motionMuted}
              onclick={toggleMute}
            >
              {#if motionMuted}
                <VolumeX size={13} strokeWidth={1.75} />
              {:else}
                <Volume2 size={13} strokeWidth={1.75} />
              {/if}
            </button>
          {/snippet}
        </Tooltip.Trigger>
        <TooltipContent text={t(motionMuted ? 'motion.unmute' : 'motion.mute')} side="bottom" />
      </Tooltip.Root>
    </div>
  {/if}

  {#if shown && !viewer.error && !failed}
    {#if isVideo && videoInfo}
      <VideoControls
        visible={hudRecent || hudHovered}
        playing={videoPlaying}
        currentTime={videoTime}
        duration={videoDuration}
        bufferedEnd={videoBuffered}
        playbackRate={videoRate}
        loop={videoLoop}
        muted={videoMuted || Boolean(videoEdit?.editable && videoEdit.muteAudio)}
        volume={videoVolume}
        hasAudio={videoInfo.hasAudio}
        audioStripped={Boolean(videoEdit?.editable && videoEdit.muteAudio)}
        keyframes={videoInfo.keyframes}
        trim={videoEdit}
        zoomPercent={zoomPercent(view.scale, dpr)}
        fitted={mode === 'fit'}
        canPrevious={!videoEdit && viewer.hasPrevious}
        canNext={!videoEdit && viewer.hasNext}
        onprevious={() => viewer.go(-1)}
        onnext={() => viewer.go(1)}
        ontoggleplay={toggleVideoPlayback}
        onprevframe={() => stepVideoFrame(-1)}
        onnextframe={() => stepVideoFrame(1)}
        onseek={seekVideoTo}
        onratechange={setVideoRate}
        ontoggleloop={toggleVideoLoop}
        ontogglemute={toggleVideoMute}
        onvolumechange={setVideoVolume}
        oncaptureframe={() => oncaptureframe?.()}
        ontogglefit={toggleFit}
        ontogglezoom={toggleZoom}
        onturn={onturn ?? (() => turn(1))}
        onhoverchange={(hovering) => (hudHovered = hovering)}
        onscrubchange={(scrubbing) => (videoScrubbing = scrubbing)}
      />
    {:else}
      <Hud
        visible={hudRecent || hudHovered}
        zoomPercent={zoomPercent(view.scale, dpr)}
        canPrevious={edited === null && viewer.hasPrevious}
        canNext={edited === null && viewer.hasNext}
        onprevious={() => viewer.go(-1)}
        onnext={() => viewer.go(1)}
        onzoomin={zoomIn}
        onzoomout={zoomOut}
        fitted={mode === 'fit'}
        ontogglefit={toggleFit}
        ontogglezoom={toggleZoom}
        onzoompercent={(percent) => zoomTo(percent / 100 / dpr)}
        onturn={onturn ?? (() => turn(1))}
        canTurn={turnable}
        onhoverchange={(hovering) => (hudHovered = hovering)}
        onrecenter={revealHud}
      />
    {/if}
  {/if}
</div>

<style>
  .viewer {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  .canvas {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: var(--canvas);
    touch-action: none;
  }

  .pannable {
    cursor: grab;
  }

  .no-cursor {
    cursor: none;
  }

  .dragging {
    cursor: grabbing;
  }

  .image,
  .motion-video,
  .tiles {
    position: absolute;
    top: 0;
    left: 0;
    max-width: none;
    transform-origin: 0 0;
    will-change: transform;
    pointer-events: none;
  }

  .motion-video {
    z-index: 2;
    object-fit: contain;
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .motion-video.playing {
    opacity: 1;
  }

  .motion-pill {
    position: absolute;
    top: var(--space-4);
    left: var(--space-4);
    z-index: 2;
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-raised);
    box-shadow: var(--shadow-floating);
    color: var(--text);
    overflow: hidden;
    transition:
      opacity var(--duration-medium) var(--ease),
      border-color var(--duration-fast) var(--ease),
      background-color var(--duration-fast) var(--ease);
  }

  .motion-pill.playing {
    border-color: var(--accent-text);
  }

  .motion-pill.faded {
    opacity: 0;
    pointer-events: none;
  }

  .motion-toggle,
  .motion-mute {
    display: inline-flex;
    align-items: center;
    gap: calc(5px * var(--ui-scale));
    height: calc(28px * var(--ui-scale));
    border: 0;
    background: transparent;
    color: inherit;
    font: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.04em;
    cursor: default;
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .motion-toggle {
    padding: 0 calc(8px * var(--ui-scale)) 0 calc(10px * var(--ui-scale));
  }

  .motion-pill.playing .motion-toggle {
    color: var(--accent-text);
  }

  .motion-mute {
    padding: 0 calc(9px * var(--ui-scale)) 0 calc(7px * var(--ui-scale));
    color: var(--text-secondary);
  }

  .motion-toggle:hover,
  .motion-mute:hover {
    background: var(--fill-hover);
  }

  .motion-toggle:active,
  .motion-mute:active {
    background: var(--fill-pressed);
  }

  .motion-divider {
    width: 1px;
    height: calc(14px * var(--ui-scale));
    background: var(--border);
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
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    height: 100%;
    color: var(--text-secondary);
    text-align: center;
    transition: opacity var(--duration-fast) var(--ease);
  }

  .covered {
    opacity: 0;
  }

  .message p {
    margin: 0;
    font: var(--text-callout);
  }
</style>
