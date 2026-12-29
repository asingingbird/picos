<script lang="ts">
  import { CircleMinus, ImageDown, Settings } from '@lucide/svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { ContextMenu, Tooltip } from 'bits-ui';
  import { onMount, untrack } from 'svelte';

  import AboutSheet from './features/about/AboutSheet.svelte';
  import BatchSheet from './features/batch/BatchSheet.svelte';
  import { benchConfig, runBench } from './features/bench/bench';
  import ColorCard from './features/color/ColorCard.svelte';
  import PaletteSheet from './features/color/PaletteSheet.svelte';
  import { otherIndex } from './features/compare/compare';
  import CompareView from './features/compare/CompareView.svelte';
  import { trailingAdjustment } from './features/edit/adjust';
  import { AdjustTool } from './features/edit/adjust-tool.svelte';
  import { AnnotateTool, trailingAnnotation } from './features/edit/annotate-tool.svelte';
  import AnnotateStage from './features/edit/AnnotateStage.svelte';
  import { trailingCropSteps } from './features/edit/crop';
  import { CropTool } from './features/edit/crop-tool.svelte';
  import CropStage from './features/edit/CropStage.svelte';
  import EditPanel from './features/edit/EditPanel.svelte';
  import { fileName, savingFormat } from './features/edit/export';
  import ExportSheet from './features/edit/ExportSheet.svelte';
  import { opForAction } from './features/edit/ops';
  import { ResizeTool } from './features/edit/resize-tool.svelte';
  import type { EditTool } from './features/edit/tools';
  import { trailingWatermark } from './features/edit/watermark';
  import { WatermarkTool } from './features/edit/watermark-tool.svelte';
  import Filmstrip from './features/filmstrip/Filmstrip.svelte';
  import Inspector from './features/inspector/Inspector.svelte';
  import { ocrModels } from './features/ocr/ocr-models.svelte';
  import OcrBar from './features/ocr/OcrBar.svelte';
  import OcrDownloadSheet from './features/ocr/OcrDownloadSheet.svelte';
  import CommandPalette from './features/palette/CommandPalette.svelte';
  import MoreMenu from './features/palette/MoreMenu.svelte';
  import type { PaletteItem } from './features/palette/types';
  import PdfSheet from './features/pdf/PdfSheet.svelte';
  import QrCreateSheet from './features/qr/QrCreateSheet.svelte';
  import QrScanChooser from './features/qr/QrScanChooser.svelte';
  import CaptureChooser from './features/capture/CaptureChooser.svelte';
  import QrScanSheet from './features/qr/QrScanSheet.svelte';
  import ScrubSheet from './features/scrub/ScrubSheet.svelte';
  import SettingsSheet from './features/settings/SettingsSheet.svelte';
  import { checkNow, onInstallRequested, startUpdateChecks } from './features/settings/updates';
  import UpdateSheet from './features/settings/UpdateSheet.svelte';
  import StitchSheet from './features/stitch/StitchSheet.svelte';
  import CustomizeTitleBar from './features/titlebar/CustomizeTitleBar.svelte';
  import { setTray, trayLabels } from './features/tray/tray';
  import UpscaleSheet from './features/upscale/UpscaleSheet.svelte';
  import { VideoEditDocument } from './features/video/video-edit.svelte';
  import VideoEditPanel from './features/video/VideoEditPanel.svelte';
  import VideoExportSheet from './features/video/VideoExportSheet.svelte';
  import { Slideshow } from './features/viewer/slideshow.svelte';
  import type { DisplayEvent } from './features/viewer/types';
  import Viewer from './features/viewer/Viewer.svelte';
  import { ViewerState } from './features/viewer/viewer-state.svelte';
  import TitleBar from './lib/chrome/TitleBar.svelte';
  import { TOOL_ICONS } from './lib/chrome/tool-icons';
  import Checkbox from './lib/design/Checkbox.svelte';
  import ConfirmDialog from './lib/design/ConfirmDialog.svelte';
  import { Copied } from './lib/design/copied.svelte';
  import CopyIcon from './lib/design/CopyIcon.svelte';
  import IconButton from './lib/design/IconButton.svelte';
  import Toast from './lib/design/Toast.svelte';
  import { setLanguage, t, type MessageKey } from './lib/i18n/index.svelte';
  import {
    ABOUT_REQUESTED,
    api,
    CAPTURE_FAILED,
    CAPTURE_PICKED,
    CAPTURE_SAVED,
    CAPTURE_SCANNED,
    errorKind,
    OPEN_REQUESTED,
    PINS_CHANGED,
    TRAY_ACTION,
    type AvailableUpdate,
    type CapturePurpose,
    type EditOp,
    type EditState,
    type OcrDocument,
    type OpenedImage,
    type PickedColor,
    type PinsState,
    type Point,
    type QrFound,
    type RecentFile,
  } from './lib/ipc/api';
  import { defaultOpenDir, defaultSaveDir, rememberOpenPath, rememberSavePath } from './lib/last-dirs';
  import { isMac, offersPhotosPicker, platform } from './lib/platform';
  import { settings } from './lib/settings.svelte';
  import {
    ACTIONS,
    actionSpec,
    actionFor,
    chordFromEvent,
    chordLabel,
    shortcutLabel,
    type ActionId,
  } from './lib/shortcuts';
  import { BAR_TOOLS, barLayout, removeTool } from './lib/title-bar';
  import { showToast } from './lib/toast.svelte';

  type SettingsTab = 'general' | 'appearance' | 'shortcuts';

  const appWindow = getCurrentWindow();
  /** System Settings' Screen Recording list. */
  const SCREEN_RECORDING_SETTINGS = 'x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture';
  const viewer = new ViewerState();
  let viewerView = $state<ReturnType<typeof Viewer>>();
  let dropping = $state(false);
  let fullscreen = $state(false);
  let paletteOpen = $state(false);
  let settingsOpen = $state(false);
  let settingsTab = $state<SettingsTab>('general');
  /** The image the trash confirmation asks about; the dialog shows while it is set. */
  let trashTarget = $state<OpenedImage | null>(null);
  let confirmingTrash = $state(false);
  /** The alert saying that macOS has not given picos the screen (DESIGN.md §6.5). */
  let captureDenied = $state(false);
  let exporting = $state(false);
  let videoExporting = $state(false);
  let videoExportMode = $state<'video' | 'frame'>('video');
  let stitching = $state(false);
  /** The Customize Title Bar sheet (DESIGN.md §7.2). */
  let customizing = $state(false);
  /** The tool the title bar's right-click menu was opened on, if any. */
  let barMenuTool = $state<ActionId | null>(null);
  /** The title bar's tools a narrow window has no room for; the ⋯ menu offers them. */
  let barHidden = $state<ActionId[]>([]);
  /** The Make PDF sheet (DESIGN.md §6.10). */
  let makingPdf = $state(false);
  /** The Batch Convert sheet (DESIGN.md §6.10). */
  let batching = $state(false);
  /** The Remove Metadata sheet (DESIGN.md §6.10). */
  let scrubbing = $state(false);
  let creatingQr = $state(false);
  /** The codes the last scan found, which the results sheet lists. */
  let scanned = $state<QrFound[]>([]);
  let showingScan = $state(false);
  /** The small 3-option Scan QR chooser panel (Image / Screen / Clipboard). */
  let showingScanChooser = $state(false);
  let showingCaptureChooser = $state(false);
  /** The pins open (DESIGN.md §6.5), for Make Pins Clickable and Close All Pins. */
  let pins = $state<PinsState>({ count: 0, clickThrough: 0 });
  /**
   * The text layer (DESIGN.md §6.9) while it is on: the image it reads, and
   * what OCR read there once it has.
   */
  let ocr = $state.raw<{ id: number; result: OcrDocument | null } | null>(null);
  /** Increments per recognition and close, so a result for a layer since gone is dropped. */
  let ocrToken = 0;
  /** The sheet asking before OCR's first download. */
  let downloadingOcr = $state(false);
  /** The AI upscale sheet (DESIGN.md §6.8). */
  let upscaling = $state(false);
  let confirmingSave = $state(false);
  let confirmingDiscardVideo = $state(false);
  let savingVideo = $state(false);
  /** Save asks before replacing the file until the user says not to, for this run of picos. */
  let askBeforeSave = true;
  let dontAskAgain = $state(false);
  /** Recent files offered by the palette, loaded each time it opens. */
  let recent = $state<RecentFile[]>([]);
  /** Whether the window was in full screen before the slideshow took it there. */
  let fullscreenBeforeSlideshow = false;
  /** In full screen, the title bar slides in while the pointer is at the top edge. */
  let barRevealed = $state(false);
  let menuOpen = $state(false);
  /** Edit mode's document while it is on (DESIGN.md §6.2); null in the viewer. */
  let edit = $state<EditState | null>(null);
  /** Lossless container edit session when editing a video. */
  let videoEdit = $state<VideoEditDocument | null>(null);
  let videoEditSource = -1;
  /** The ID of the file being edited, as the viewer opened it. */
  let editSource = -1;
  /** The edit tool while one is open (crop over the viewer, or resize in the panel). */
  let tool = $state<EditTool | null>(null);
  /** Compare mode while it is on (DESIGN.md §6.10): the viewer's image, and the one it starts beside. */
  let comparing = $state.raw<{ base: OpenedImage; other: OpenedImage } | null>(null);
  let compareView = $state<ReturnType<typeof CompareView>>();
  /** The eyedropper (DESIGN.md §6.10) while it is on, over the viewer. */
  let picking = $state(false);
  /** The ID of the image the eyedropper picks from; another image ends it. */
  let pickingFrom: number | null = null;
  /** The color card while it shows: the color picked last, or null before the first pick. */
  let colorCard = $state.raw<{ color: PickedColor | null } | null>(null);
  /** The Extract Palette sheet (DESIGN.md §6.10). */
  let extractingPalette = $state(false);
  /** The About sheet (DESIGN.md §10.5), which macOS's menu bar opens too (`menu.rs`). */
  let showingAbout = $state(false);
  // The language chosen in Settings, as it changes; until they load, the system's.
  $effect.pre(() => setLanguage(settings.value.language));
  $effect(() => {
    const stop = listen(ABOUT_REQUESTED, () => (showingAbout = true));
    return () => void stop.then((unlisten) => unlisten());
  });
  /** The release the update sheet installs (DESIGN.md §10.4) while it shows. */
  let installingUpdate = $state.raw<AvailableUpdate | null>(null);
  let showingUpdate = $state(false);
  onInstallRequested((update) => {
    installingUpdate = update;
    showingUpdate = true;
  });
  const displayListeners = new Set<(event: DisplayEvent) => void>();

  const slideshow = new Slideshow({
    seconds: () => settings.value.slideshowSeconds,
    advance: async () => {
      const entries = viewer.entries;
      if (entries.length === 0) return;
      const start = viewer.index < 0 ? 0 : viewer.index;
      for (let step = 1; step <= entries.length; step++) {
        const nextIdx = (start + step) % entries.length;
        if (!entries[nextIdx]?.video) {
          await viewer.goTo(nextIdx);
          return;
        }
      }
      await stopSlideshow();
    },
  });

  const overrides = $derived(settings.value.shortcuts);

  /** The tray icon (DESIGN.md §5.3) while the Settings switch is on, its menu in the language picos shows. */
  const tray = $derived(
    settings.loaded && settings.value.trayIcon
      ? trayLabels(viewer.current !== null && !viewer.error && !viewer.current.info.video)
      : null,
  );
  $effect(() => setTray(tray));

  /** The title bar's buttons, as the user arranged them (DESIGN.md §7.2). */
  const bar = $derived(barLayout(settings.value.titleBar, (id) => ACTIONS.some((action) => action.id === id)));

  /** Whether a title bar button's action is on, for those that toggle; undefined for the rest. */
  function barPressed(id: ActionId): boolean | undefined {
    switch (id) {
      case 'edit':
        return edit !== null || videoEdit !== null;
      case 'info':
        return settings.value.inspector;
      case 'filmstrip':
        return settings.value.filmstrip;
      case 'pickColor':
        return picking;
      case 'compare':
        return comparing !== null;
      case 'slideshow':
        return slideshow.playing;
      case 'fullscreen':
        return fullscreen;
      default:
        return undefined;
    }
  }

  /** Whether a title bar button can be pressed: when its action is available, but the bar's first buttons as they always were. */
  function barEnabled(id: ActionId): boolean {
    switch (id) {
      case 'open':
      case 'openPhotos':
      case 'screenshot':
      case 'commandPalette':
      case 'info':
        return true;
      case 'edit':
        return image !== null && comparing === null;
      default:
        return available(id);
    }
  }

  const image = $derived(viewer.error ? null : viewer.current);
  const isVideo = $derived(Boolean(image?.info.video));
  const stillEntries = $derived(viewer.entries.filter((entry) => !entry.video));
  const title = $derived(viewer.current?.name ?? 'picos');
  const detail = $derived.by(() => {
    const current = viewer.current;
    if (!current) return undefined;
    const shown = edit?.image ?? current;
    const size = `${shown.info.width} × ${shown.info.height}`;
    if (viewer.index < 0 || viewer.entries.length < 2) return size;
    const position = t('viewer.position', {
      index: viewer.index + 1,
      total: viewer.entries.length,
    });
    return `${size}  ·  ${position}`;
  });
  const showFilmstrip = $derived(settings.value.filmstrip && !fullscreen && viewer.entries.length > 1);
  const showInspector = $derived(settings.value.inspector && !fullscreen);

  // Prompts mounted outside the app (the update question) step aside for
  // the info or edit panel at the right.
  $effect(() => {
    const panel = !fullscreen && (edit !== null || videoEdit !== null || settings.value.inspector);
    document.documentElement.style.setProperty('--side-panel', panel ? 'var(--inspector-width)' : '0px');
  });

  /** What stays available in compare mode: its zoom, leaving it, and the window around it. */
  const COMPARE_ACTIONS: readonly ActionId[] = [
    'compare',
    'zoomIn',
    'zoomOut',
    'fit',
    'actualSize',
    'fullscreen',
    'info',
    'filmstrip',
    'commandPalette',
    'settings',
    'shortcuts',
    'about',
    'checkUpdates',
  ];

  function available(id: ActionId): boolean {
    // An open tool holds the image until Apply or Cancel.
    if (tool) return id === 'settings' || id === 'shortcuts';
    // Compare holds the canvas until Done, leaving the viewer as it was.
    if (comparing) return COMPARE_ACTIONS.includes(id);
    switch (id) {
      // Edit mode stays on one image until it is done.
      case 'previous':
        return edit === null && videoEdit === null && viewer.hasPrevious;
      case 'next':
        return edit === null && videoEdit === null && viewer.hasNext;
      case 'first':
      case 'last':
        return edit === null && videoEdit === null && viewer.entries.length > 1;
      case 'slideshow':
        return slideshow.playing || (edit === null && videoEdit === null && !isVideo && stillEntries.length > 1);
      case 'removeMetadata':
        return edit === null && !isVideo && image !== null;
      case 'trash':
        return edit === null && videoEdit === null && image !== null;
      case 'save':
        if (videoEdit) return videoEdit.editable && videoEdit.changed;
        return edit !== null && edit.ops.length > 0;
      case 'undo':
        return videoEdit ? videoEdit.canUndo : (edit?.canUndo ?? false);
      case 'redo':
        return videoEdit ? videoEdit.canRedo : (edit?.canRedo ?? false);
      case 'zoomIn':
      case 'zoomOut':
      case 'fit':
      case 'actualSize':
      case 'rotateRight':
      case 'rotateLeft':
      case 'flipHorizontal':
      case 'flipVertical':
      case 'copyImage':
      case 'copyPath':
      case 'reveal':
      case 'edit':
      case 'export':
        return image !== null;
      case 'crop':
      case 'annotate':
      case 'resize':
      case 'adjust':
      case 'watermark':
      case 'pin':
      case 'recognizeText':
      case 'upscale':
      case 'extractPalette':
      case 'pickColor':
        return image !== null && !isVideo;
      case 'playLivePhoto':
        if (isVideo) return !comparing && !picking;
        return edit === null && !comparing && !picking && !slideshow.playing && Boolean(image?.info.motion);
      case 'exportLiveVideo':
        return edit === null && !isVideo && Boolean(image?.info.motion);
      case 'videoPrevFrame':
      case 'videoNextFrame':
      case 'videoSlower':
      case 'videoFaster':
      case 'videoMute':
      case 'videoLoop':
      case 'exportVideoFrame':
        return isVideo && image !== null;
      case 'compare':
        return (
          edit === null &&
          !isVideo &&
          image !== null &&
          !slideshow.playing &&
          otherIndex(
            stillEntries.findIndex((entry) => entry.path === image.path),
            stillEntries.length,
          ) >= 0
        );
      case 'stitch':
      case 'makePdf':
        return edit === null && videoEdit === null;
      case 'batch':
        return edit === null && videoEdit === null && stillEntries.length > 0;
      case 'releasePins':
        return pins.clickThrough > 0;
      case 'closePins':
        return pins.count > 0;
      default:
        return true;
    }
  }

  function run(id: ActionId): void {
    const op = edit ? opForAction(id) : null;
    if (op) return void changeEdit((target) => api.editPush(target, op));
    switch (id) {
      case 'open':
        return void openDialog();
      case 'openPhotos':
        return void openPhotosDialog();
      case 'previous':
        return void viewer.go(-1);
      case 'next':
        return void viewer.go(1);
      case 'first':
        return void viewer.goTo(0);
      case 'last':
        return void viewer.goTo(viewer.entries.length - 1);
      case 'zoomIn':
        return (comparing ? compareView : viewerView)?.zoomIn();
      case 'zoomOut':
        return (comparing ? compareView : viewerView)?.zoomOut();
      case 'fit':
        return (comparing ? compareView : viewerView)?.toggleFit();
      case 'actualSize':
        return (comparing ? compareView : viewerView)?.actualSize();
      case 'rotateRight':
        if (videoEdit) return videoEdit.editable ? videoEdit.turn(1) : undefined;
        return viewerView?.turn(1);
      case 'rotateLeft':
        if (videoEdit) return videoEdit.editable ? videoEdit.turn(-1) : undefined;
        return viewerView?.turn(-1);
      case 'flipHorizontal':
        if (videoEdit) return videoEdit.editable ? videoEdit.flip('horizontal') : undefined;
        return viewerView?.flip('horizontal');
      case 'flipVertical':
        if (videoEdit) return videoEdit.editable ? videoEdit.flip('vertical') : undefined;
        return viewerView?.flip('vertical');
      case 'fullscreen':
        return void setFullscreen(!fullscreen);
      case 'slideshow':
        return void (slideshow.playing ? stopSlideshow() : startSlideshow());
      case 'info':
        return settings.update({ inspector: !settings.value.inspector });
      case 'filmstrip':
        return settings.update({ filmstrip: !settings.value.filmstrip });
      case 'copyImage':
        return void fileAction('copyImage');
      case 'copyPath':
        return void fileAction('copyPath');
      case 'reveal':
        return void fileAction('reveal');
      case 'trash':
        return askToTrash();
      case 'commandPalette':
        paletteOpen = true;
        return;
      case 'settings':
        return openSettings('general');
      case 'shortcuts':
        return openSettings('shortcuts');
      case 'customizeTitleBar':
        customizing = true;
        return;
      case 'about':
        showingAbout = true;
        return;
      case 'checkUpdates':
        return void checkNow();
      case 'edit':
        if (isVideo) return void (videoEdit ? requestFinishVideoEditing() : startVideoEditing());
        return void (edit ? finishEditing() : startEditing());
      case 'undo':
        if (videoEdit) return videoEdit.undo();
        return void changeEdit(api.editUndo);
      case 'redo':
        if (videoEdit) return videoEdit.redo();
        return void changeEdit(api.editRedo);
      case 'crop':
      case 'annotate':
      case 'resize':
      case 'adjust':
      case 'watermark':
        return void openTool(id);
      case 'export':
        if (isVideo) {
          videoExportMode = 'video';
          videoExporting = true;
          return;
        }
        exporting = true;
        return;
      case 'exportVideoFrame':
        if (isVideo) {
          viewerView?.pauseVideo();
          videoExportMode = 'frame';
          videoExporting = true;
        }
        return;
      case 'playLivePhoto':
        if (isVideo) return viewerView?.toggleVideoPlayback();
        return viewerView?.toggleMotion();
      case 'videoPrevFrame':
        return viewerView?.stepVideoFrame(-1);
      case 'videoNextFrame':
        return viewerView?.stepVideoFrame(1);
      case 'videoSlower':
        return viewerView?.stepVideoSpeed(-1);
      case 'videoFaster':
        return viewerView?.stepVideoSpeed(1);
      case 'videoMute':
        return viewerView?.toggleVideoMute();
      case 'videoLoop':
        return viewerView?.toggleVideoLoop();
      case 'exportLiveVideo':
        return void exportLiveVideo();
      case 'save':
        return askToSave();
      case 'removeMetadata':
        scrubbing = true;
        return;
      case 'screenshot':
        showingCaptureChooser = true;
        return;
      case 'scanQr':
        showingScanChooser = true;
        return;
      case 'recognizeText':
        return void recognizeText();
      case 'upscale':
        upscaling = true;
        return;
      case 'createQr':
        creatingQr = true;
        return;
      case 'pickColor':
        return void startCapture('pickColor');
      case 'extractPalette':
        extractingPalette = true;
        return;
      case 'stitch':
        stitching = true;
        return;
      case 'makePdf':
        makingPdf = true;
        return;
      case 'batch':
        batching = true;
        return;
      case 'compare':
        if (comparing) comparing = null;
        else void startCompare();
        return;
      case 'pin':
        return void pinShown();
      case 'releasePins':
        return void api.releasePins();
      case 'closePins':
        return void api.closePins();
    }
  }

  function startVideoEditing(): void {
    const current = image;
    if (!current?.info.video) return;
    edit = null;
    videoEditSource = current.id;
    videoEdit = new VideoEditDocument({
      duration: current.info.video.durationSecs,
      keyframes: current.info.video.keyframes,
      hasAudio: current.info.video.hasAudio,
      editable: current.info.video.editable,
    });
  }

  function requestFinishVideoEditing(): void {
    if (videoEdit?.changed) {
      confirmingDiscardVideo = true;
      return;
    }
    finishVideoEditing();
  }

  function finishVideoEditing(): void {
    videoEdit = null;
    videoEditSource = -1;
  }

  async function startEditing(): Promise<void> {
    const current = image;
    if (!current) return;
    try {
      const state = await api.editState(current.id);
      if (viewer.current?.id !== current.id) return;
      editSource = current.id;
      edit = state;
    } catch {
      showToast(t('toast.editFailed'));
    }
  }

  /** Leaves edit mode; the document keeps its operations for the next time. */
  function finishEditing(): void {
    const open = tool;
    const current = edit;
    tool = null;
    edit = null;
    if (current) void putBack(open, current.image.id).catch(() => showToast(t('toast.editFailed')));
  }

  /**
   * Changes the document being edited, showing its new state if edit mode is still on.
   * Resolves to whether the change went in.
   */
  async function changeEdit(call: (id: number) => Promise<EditState>): Promise<boolean> {
    const current = edit;
    if (!current) return false;
    try {
      const next = await call(current.image.id);
      if (edit) edit = next;
      return true;
    } catch {
      showToast(t('toast.editFailed'));
      return false;
    }
  }

  /** Prevents overlapping async openTool/applyTool/cancelTool transitions (#49). */
  let toolBusy = $state(false);

  /**
   * Opens a tool on the image as edited so far, entering edit mode first if needed. The crop,
   * annotate, adjust, and watermark tools open on what their own last steps started from, so
   * those steps are edited, not stacked.
   */
  async function openTool(kind: EditTool['kind']): Promise<void> {
    if (toolBusy) return;
    toolBusy = true;
    try {
      if (!edit) await startEditing();
      if (!edit) return;
      if (kind === 'resize') {
        const { width, height } = edit.image.info;
        tool = { kind, resize: new ResizeTool({ width, height }) };
        return;
      }
      const crop = kind === 'crop' ? trailingCropSteps(edit.ops) : null;
      const annotation = kind === 'annotate' ? trailingAnnotation(edit.ops) : null;
      const adjustment = kind === 'adjust' ? trailingAdjustment(edit.ops) : null;
      const watermark = kind === 'watermark' ? trailingWatermark(edit.ops) : null;
      const steps = crop?.count ?? (annotation || adjustment || watermark ? 1 : 0);
      const before = edit.image;
      const sourceId = editSource;
      let state = edit;
      let undone = 0;
      try {
        for (let step = 0; step < steps; step++) {
          state = await api.editUndo(state.image.id);
          undone += 1;
        }
      } catch {
        for (let step = 0; step < undone; step++) {
          await api.editRedo(state.image.id).catch(() => {});
        }
        showToast(t('toast.editFailed'));
        return;
      }
      if (!edit || editSource !== sourceId) {
        for (let step = 0; step < undone; step++) {
          await api.editRedo(state.image.id).catch(() => {});
        }
        return;
      }
      edit = state;
      if (kind === 'adjust') {
        const { image } = state;
        // Until the first preview arrives, the reopened step shows as it was.
        const earlier = adjustment && { settings: adjustment, shown: before };
        tool = { kind, adjust: new AdjustTool(image, (op) => previewOn(image, op), earlier) };
        return;
      }
      if (kind === 'watermark') {
        const { image } = state;
        const earlier = watermark && { settings: watermark, shown: before };
        const { width, height } = image.info;
        tool = {
          kind,
          watermark: new WatermarkTool(
            image,
            (op) => previewOn(image, op),
            (mark) => api.watermarkArea(mark, width, height),
            earlier,
            (mark) => api.watermarkStamp(mark, width, height),
          ),
        };
        return;
      }
      tool = crop
        ? { kind: 'crop', crop: new CropTool(state.image, crop) }
        : { kind: 'annotate', annotate: new AnnotateTool(state.image, annotation) };
    } finally {
      toolBusy = false;
    }
  }

  /**
   * `op` applied to `image` on a copy fitted inside the screen's longer side in device pixels
   * (`api.editPreview`), once the viewer can show it at once: each preview then reaches the
   * screen before the next one replaces it.
   */
  async function previewOn(image: OpenedImage, op: EditOp): Promise<OpenedImage> {
    const side = Math.round(Math.max(screen.width, screen.height) * (window.devicePixelRatio || 1));
    const preview = await api.editPreview(image.id, op, side);
    await viewerView?.preload(preview);
    return preview;
  }

  /** Puts back the steps the tool `open` took back to open, when it closes without Apply. */
  async function putBack(open: EditTool | null, id: number): Promise<EditState | null> {
    const steps =
      open?.kind === 'crop'
        ? open.crop.reopened
        : open?.kind === 'annotate'
          ? open.annotate.reopened
          : open?.kind === 'adjust'
            ? open.adjust.reopened
            : open?.kind === 'watermark'
              ? open.watermark.reopened
              : 0;
    let state: EditState | null = null;
    for (let step = 0; step < steps; step++) state = await api.editRedo(id);
    return state;
  }

  /** Closes the open tool without applying it. */
  async function cancelTool(): Promise<void> {
    if (toolBusy) return;
    toolBusy = true;
    try {
      const open = tool;
      const current = edit;
      const sourceId = editSource;
      tool = null;
      if (!current) return;
      try {
        const state = await putBack(open, current.image.id);
        if (state && edit && editSource === sourceId) edit = state;
      } catch {
        showToast(t('toast.editFailed'));
      }
    } finally {
      toolBusy = false;
    }
  }

  /** Adds what the open tool does to the document, then closes it; a failed change keeps it open. */
  async function applyTool(): Promise<void> {
    if (toolBusy) return;
    const open = tool;
    if (!open) return;
    toolBusy = true;
    try {
      if (open.kind === 'crop') {
        const { crop } = open;
        if (crop.changed && !(await changeEdit((id) => api.editCrop(id, crop.tenths, crop.area, crop.aspect)))) return;
      } else if (open.kind === 'annotate') {
        // Applied with nothing drawn, a reopened annotation is left out.
        const op = open.annotate.op;
        if (open.annotate.changed && op && !(await changeEdit((id) => api.editPush(id, op)))) return;
      } else if (open.kind === 'adjust') {
        // Applied with every setting at 0, a reopened adjustment is left out.
        const op = open.adjust.op;
        if (open.adjust.changed && op && !(await changeEdit((id) => api.editPush(id, op)))) return;
      } else if (open.kind === 'watermark') {
        // Nothing to draw (no text, no image) keeps the tool open; Apply is off then.
        const op = open.watermark.op;
        if (!op || !(await changeEdit((id) => api.editPush(id, op)))) return;
      } else {
        const op = open.resize.op;
        if (open.resize.target === null) return;
        if (op && !(await changeEdit((id) => api.editPush(id, op)))) return;
      }
      if (tool === open) tool = null;
    } finally {
      toolBusy = false;
    }
  }

  // Another file opened from outside (a drop, "Open with") ends edit mode.
  $effect(() => {
    if (edit && viewer.current?.id !== editSource) finishEditing();
    if (videoEdit && viewer.current?.id !== videoEditSource) finishVideoEditing();
  });

  // Another image in the viewer (a drop, "Open with", a screenshot) ends compare mode.
  $effect(() => {
    if (comparing && (viewer.error || viewer.current?.id !== comparing.base.id)) comparing = null;
  });

  /** Compares the image shown with its neighbor: the next one, or the previous one at the end. */
  async function startCompare(): Promise<void> {
    const base = image;
    if (!base || isVideo) return;
    const baseIdx = stillEntries.findIndex((entry) => entry.path === base.path);
    const entry = stillEntries[otherIndex(baseIdx, stillEntries.length)];
    if (!entry) return;
    try {
      const other = await api.openImage(entry.path);
      if (!comparing && viewer.current?.id === base.id && available('compare')) comparing = { base, other };
    } catch {
      showToast(t('compare.openFailed', { name: entry.name }));
    }
  }

  // The text layer belongs to the image it read; another image, or an edit, ends it.
  $effect(() => {
    const shownId = (edit?.image ?? image)?.id ?? null;
    untrack(() => {
      if (ocr && ocr.id !== shownId) closeText();
    });
  });

  // The eyedropper picks from one image; another image, an edit, a tool, or compare ends it.
  $effect(() => {
    const shownId = (edit?.image ?? image)?.id ?? null;
    const blocked = tool !== null || comparing !== null;
    untrack(() => {
      if (picking && (blocked || shownId !== pickingFrom)) setPicking(false);
    });
  });

  function openSettings(tab: SettingsTab): void {
    settingsTab = tab;
    settingsOpen = true;
  }

  const actionItems = $derived<PaletteItem[]>(
    ACTIONS.map((action) => ({
      id: action.id,
      label: action.id === 'playLivePhoto' && isVideo ? t('video.playPause') : t(action.label),
      group: t(`action.group.${action.group}`),
      shortcut: shortcutLabel(action.id, overrides),
      disabled: !available(action.id),
      run: () => run(action.id),
    })),
  );

  const paletteItems = $derived<PaletteItem[]>([
    ...actionItems,
    ...recent.map((file) => ({
      id: `recent:${file.path}`,
      label: file.name,
      group: t('recent.title'),
      detail: file.path,
      keywords: [file.path],
      run: () => void openFrom(file.path, true),
    })),
  ]);

  /** The ⋯ menu: what the HUD does not show, and the title bar tools the user left out of the bar or a narrow window hides. */
  const MENU: readonly ActionId[] = [
    'rotateLeft',
    'rotateRight',
    'flipHorizontal',
    'flipVertical',
    'compare',
    'playLivePhoto',
    'videoPrevFrame',
    'videoNextFrame',
    'videoSlower',
    'videoFaster',
    'videoMute',
    'videoLoop',
    'edit',
    'adjust',
    'watermark',
    'export',
    'exportVideoFrame',
    'exportLiveVideo',
    'save',
    'removeMetadata',
    'scanQr',
    'createQr',
    'pickColor',
    'extractPalette',
    'recognizeText',
    'upscale',
    'stitch',
    'makePdf',
    'batch',
    'pin',
    'releasePins',
    'closePins',
    'fullscreen',
    'slideshow',
    'filmstrip',
    'copyImage',
    'copyPath',
    'reveal',
    'trash',
    'settings',
    'shortcuts',
    'customizeTitleBar',
    'about',
    'checkUpdates',
  ];
  /** Shown in the ⋯ menu only while there are pins to act on. */
  const WHILE_PINNED: readonly ActionId[] = ['releasePins', 'closePins'];
  /** Shown in the ⋯ menu only for Live Photo / Motion Photo files. */
  const WHILE_MOTION: readonly ActionId[] = ['playLivePhoto', 'exportLiveVideo'];
  /** Shown in the ⋯ menu only when viewing a standalone video. */
  const WHILE_VIDEO: readonly ActionId[] = [
    'videoPrevFrame',
    'videoNextFrame',
    'videoSlower',
    'videoFaster',
    'videoMute',
    'videoLoop',
    'exportVideoFrame',
  ];
  const menuItems = $derived.by(() => {
    const inBar = new Set<string>([...bar.leading, ...bar.trailing].filter((id) => !barHidden.includes(id)));
    return actionItems.filter((item) => {
      const id = item.id as ActionId;
      if (WHILE_PINNED.includes(id) && item.disabled) return false;
      if (WHILE_MOTION.includes(id) && (isVideo ? id !== 'playLivePhoto' : item.disabled)) return false;
      if (WHILE_VIDEO.includes(id) && !isVideo) return false;
      return MENU.includes(id) || (BAR_TOOLS.includes(id) && !inBar.has(id));
    });
  });

  $effect(() => {
    if (!paletteOpen) return;
    api
      .recentFiles()
      .then((files) => (recent = files))
      .catch(() => (recent = []));
  });

  async function openDialog(): Promise<void> {
    const extensions = await api.supportedExtensions();
    const [path] = await api.dialogOpenFiles({
      multiple: false,
      defaultPath: defaultOpenDir(),
      filters: [{ name: t('dialog.imageFiles'), extensions }],
    });
    if (path) {
      rememberOpenPath(path);
      await openFrom(path, false);
    }
  }

  let pickingPhotos = $state(false);

  async function openPhotosDialog(): Promise<void> {
    if (!offersPhotosPicker || pickingPhotos) return;
    pickingPhotos = true;
    viewerView?.pauseVideo();
    try {
      const paths = await api.dialogOpenPhotos();
      const [first] = paths;
      if (first) await viewer.openFile(first);
    } catch {
      showToast(t('toast.photosFailed'));
    } finally {
      pickingPhotos = false;
    }
  }

  /**
   * Opens what the user chose (the dialog, a drop, a recent file, "Open
   * with"); `resolve` also accepts a folder. The file shown is remembered as
   * recent.
   */
  async function openFrom(path: string, resolve: boolean): Promise<void> {
    await (resolve ? viewer.openPath(path) : viewer.openFile(path));
    const opened = viewer.current;
    if (opened && !viewer.error) void api.addRecent(opened.path).catch(() => {});
  }

  /** Opens a file picos was asked to open by the OS or a second launch. */
  async function openPending(): Promise<void> {
    const path = await api.takePendingOpen();
    if (path) await openFrom(path, true);
  }

  /**
   * Captures every monitor, picos included, and lets the user choose an area: to keep, or to read codes or a color
   * from.
   */
  async function startCapture(purpose: CapturePurpose): Promise<void> {
    // The palette or the ⋯ menu that started it leaves the screen first.
    await nextFrame();
    await nextFrame();
    try {
      await api.startCapture(purpose);
    } catch (error) {
      captureFailed(error);
    }
  }

  /** Says why the screen could not be captured: on macOS, the Screen Recording alert when that is why. */
  function captureFailed(error: unknown): void {
    if (isMac && errorKind(error) === 'capture') captureDenied = true;
    else showToast(t('toast.captureFailed'));
  }

  /** Lists the codes a scan found (DESIGN.md §6.6), or says with `none` that there were none. */
  function showScan(found: QrFound[], none: MessageKey): void {
    if (found.length === 0) return showToast(t(none));
    scanned = found;
    showingScan = true;
  }

  /** Reads the codes in the image as it shows, edits included. */
  async function scanImage(): Promise<void> {
    if (isVideo) return;
    const shown = edit?.image ?? image;
    if (!shown) return;
    try {
      showScan(await api.qrScan(shown.id), 'qr.noneInImage');
    } catch {
      showToast(t('qr.scanFailed'));
    }
  }

  async function scanClipboard(): Promise<void> {
    try {
      showScan(await api.qrScanClipboard(), 'qr.noneOnClipboard');
    } catch {
      showToast(t('qr.scanFailed'));
    }
  }

  /** Pins the image as it shows, edits included, above every other window. */
  async function pinShown(): Promise<void> {
    const shown = edit?.image ?? image;
    if (!shown) return;
    try {
      await api.pinImage(shown.id);
    } catch {
      showToast(t('toast.pinFailed'));
    }
  }

  /**
   * Reads the text in the image as it shows, edits included, and lays it
   * over the image; asks to download OCR first if it is not yet. Run again
   * on the same image, it hides the layer.
   */
  async function recognizeText(): Promise<void> {
    const shown = edit?.image ?? image;
    if (!shown) return;
    if (ocr?.id === shown.id) return closeText();
    await ocrModels.refresh().catch(() => {});
    if (!ocrModels.installed) {
      downloadingOcr = true;
      return;
    }
    const token = ++ocrToken;
    ocr = { id: shown.id, result: null };
    try {
      const result = await api.ocrRecognize(shown.id);
      if (token !== ocrToken) return;
      if (result.lines.length === 0) {
        ocr = null;
        showToast(t('ocr.none'));
        return;
      }
      ocr = { id: shown.id, result };
    } catch (error) {
      if (token !== ocrToken) return;
      ocr = null;
      if (errorKind(error) !== 'cancelled') showToast(t('ocr.failed'));
    }
  }

  /** Hides the text layer, stopping a recognition still running. */
  function closeText(): void {
    ocrToken++;
    if (ocr && !ocr.result) void api.ocrCancel();
    ocr = null;
  }

  /**
   * Puts `text` on the clipboard and resolves whether it did, telling a
   * failure in a toast. `message` tells a success too, for a copy no button
   * shows with its check (DESIGN.md §7.4).
   */
  async function copyToClipboard(text: string, message?: string): Promise<boolean> {
    try {
      await api.copyText(text);
      if (message) showToast(message);
      return true;
    } catch {
      showToast(t('toast.copyFailed'));
      return false;
    }
  }

  /**
   * Turns the eyedropper on, showing the color card with how to pick, or off, keeping the card
   * only when it holds a color.
   */
  function setPicking(on: boolean): void {
    picking = on;
    pickingFrom = on ? ((edit?.image ?? image)?.id ?? null) : null;
    if (on) colorCard ??= { color: null };
    else if (colorCard && !colorCard.color) colorCard = null;
  }

  /** Reads `pixel` of `target`, the image shown, as the viewer shows it, into the color card. */
  async function pickAt(target: OpenedImage, pixel: Point): Promise<void> {
    try {
      const color = await api.colorSample(target.id, pixel.x, pixel.y);
      if (color) colorCard = { color };
    } catch {
      showToast(t('color.pickFailed'));
    }
  }

  /** The title bar's copy button that shows its check. */
  const copiedAction = new Copied<FileAction>();

  /** Opens the screenshot saved at `path` in the annotate tool, leaving any edit in progress. */
  async function annotateCapture(path: string): Promise<void> {
    if (edit) finishEditing();
    await openFrom(path, false);
    if (viewer.current?.path === path && !viewer.error) await openTool('annotate');
  }

  async function setFullscreen(on: boolean): Promise<void> {
    await appWindow.setFullscreen(on);
    fullscreen = on;
    barRevealed = false;
    if (!on && slideshow.playing) slideshow.stop();
  }

  async function startSlideshow(): Promise<void> {
    fullscreenBeforeSlideshow = fullscreen;
    if (!fullscreen) await setFullscreen(true);
    slideshow.start();
    showToast(t('slideshow.started', { key: chordLabel('Escape') }));
  }

  async function stopSlideshow(): Promise<void> {
    slideshow.stop();
    if (!fullscreenBeforeSlideshow && fullscreen) await setFullscreen(false);
  }

  type FileAction = 'copyImage' | 'copyPath' | 'reveal';

  const FILE_ACTIONS: Record<FileAction, { call: (id: number) => Promise<void>; done?: MessageKey; failed: MessageKey }> = {
    copyImage: { call: api.copyImage, done: 'toast.copiedImage', failed: 'toast.copyFailed' },
    copyPath: { call: api.copyPath, done: 'toast.copiedPath', failed: 'toast.copyFailed' },
    reveal: { call: api.revealInFolder, failed: 'toast.revealFailed' },
  };

  /** Runs a file action; a copy also shows the check on its title bar button. */
  async function fileAction(kind: FileAction): Promise<void> {
    const target = edit?.image ?? image;
    if (!target) return;
    if (kind === 'copyImage' && isVideo) {
      try {
        const bytes = await viewerView?.captureVideoFrame('png');
        if (!bytes) throw new Error('frame capture failed');
        await api.copyVideoFrame(bytes);
        showToast(t('video.frameCaptured'));
        copiedAction.show(kind);
      } catch {
        showToast(t('video.frameFailed'));
      }
      return;
    }
    const { call, done, failed } = FILE_ACTIONS[kind];
    try {
      await call(target.id);
      if (done) showToast(t(done));
      if (kind !== 'reveal') copiedAction.show(kind);
    } catch {
      showToast(t(failed));
    }
  }

  /** Moving to the trash asks first; the trash can undo it, but a stray key should not. */
  function askToTrash(): void {
    if (!image) return;
    trashTarget = image;
    confirmingTrash = true;
  }

  /** Saves the paired Live Photo `.mov` or embedded Motion Photo `.mp4` clip. */
  async function exportLiveVideo(): Promise<void> {
    const target = image;
    if (!target?.info.motion) return;
    const ext = target.info.motion === 'livePhoto' ? 'mov' : 'mp4';
    const name = fileName(target.path);
    const dot = name.lastIndexOf('.');
    const stem = dot > 0 ? name.slice(0, dot) : name;
    const folder = defaultSaveDir(target.path.slice(0, Math.max(0, target.path.length - name.length)));
    const sep = target.path.includes('\\') && !target.path.includes('/') ? '\\' : '/';
    const baseDir = folder ? folder.replace(/[\\/]+$/, '') + sep : '';
    const path = await api.dialogSaveFile({
      defaultPath: `${baseDir}${stem}-live.${ext}`,
      filters: [{ name: t('dialog.videoFiles'), extensions: [ext] }],
    });
    if (!path) return;
    rememberSavePath(path);
    try {
      await api.exportMotionVideo(target.id, path);
      showToast(t('toast.exported', { name: fileName(path) }));
      void viewer.refreshFolder();
    } catch (error) {
      showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.exportFailed'));
    }
  }

  /** Save replaces the file, so it asks first unless the user said not to. */
  function askToSave(): void {
    if (videoEdit && viewer.current) {
      if (!videoEdit.editable) return showToast(t('video.saveUnsupported'));
      if (!askBeforeSave) return void saveVideoEdits();
      dontAskAgain = false;
      confirmingSave = true;
      return;
    }
    if (!edit || !viewer.current) return;
    if (!savingFormat(viewer.current.info.format) || viewer.current.info.animated) {
      return showToast(t('toast.saveUnsupported'));
    }
    if (!askBeforeSave) return void saveEdits();
    dontAskAgain = false;
    confirmingSave = true;
  }

  /** Writes lossless container edits over the original video file and reloads it. */
  async function saveVideoEdits(): Promise<void> {
    if (savingVideo) return;
    const doc = videoEdit;
    const file = viewer.current;
    if (!doc || !file) return;
    savingVideo = true;
    viewerView?.pauseVideo();
    try {
      await api.saveVideo(file.id, doc.toPlan());
    } catch (error) {
      const kind = errorKind(error);
      const message: MessageKey =
        kind === 'unsupportedFormat'
          ? 'video.saveUnsupported'
          : kind === 'denied'
            ? 'toast.saveDenied'
            : 'video.saveFailed';
      showToast(t(message));
      return;
    } finally {
      savingVideo = false;
    }
    if (viewer.current?.id === file.id) {
      finishVideoEditing();
      showToast(t('video.saved', { name: file.name }));
      await viewer.openFile(file.path);
    } else {
      showToast(t('video.saved', { name: file.name }));
    }
  }

  /** Writes the edits into the file, then shows the file as it now is. */
  async function saveEdits(): Promise<void> {
    const current = edit;
    const file = viewer.current;
    if (!current || !file) return;
    try {
      await api.saveImage(current.image.id);
    } catch (error) {
      const kind = errorKind(error);
      const message: MessageKey =
        kind === 'unsupportedFormat' ? 'toast.saveUnsupported' : kind === 'denied' ? 'toast.saveDenied' : 'toast.saveFailed';
      showToast(t(message));
      return;
    }
    finishEditing();
    showToast(t('toast.saved', { name: file.name }));
    // The file is a new version now, with new pixels and a new thumbnail.
    await viewer.openFile(file.path);
  }

  async function moveToTrash(target: OpenedImage): Promise<void> {
    try {
      await api.moveToTrash(target.id);
    } catch {
      showToast(t('toast.trashFailed'));
      return;
    }
    showToast(t(platform === 'windows' ? 'toast.trashedWindows' : 'toast.trashed', { name: target.name }));
    await viewer.remove(target.path);
  }

  function nextFrame(): Promise<void> {
    return new Promise((resolve) => requestAnimationFrame(() => resolve()));
  }

  /**
   * Keys typed into fields, menus, and dialogs belong to them, not to the viewer. A widget marked
   * `data-passes-shortcuts` (the filmstrip) stops the keys it handles itself and lets the others through.
   */
  function ownsKeys(target: EventTarget | null): boolean {
    const owner =
      target instanceof Element
        ? target.closest(
            'input, textarea, select, [contenteditable="true"], [role="menu"], [role="listbox"], [role="dialog"], [role="alertdialog"]',
          )
        : null;
    return owner !== null && !owner.hasAttribute('data-passes-shortcuts');
  }

  /** Whether any modal sheet or confirmation dialog is open, blocking background viewer/tool shortcuts (#47). */
  const modalOpen = $derived(
    paletteOpen ||
      settingsOpen ||
      customizing ||
      showingScanChooser ||
      confirmingTrash ||
      captureDenied ||
      exporting ||
      videoExporting ||
      upscaling ||
      stitching ||
      makingPdf ||
      batching ||
      scrubbing ||
      creatingQr ||
      extractingPalette ||
      showingScan ||
      showingCaptureChooser ||
      downloadingOcr ||
      showingAbout ||
      showingUpdate ||
      confirmingSave ||
      confirmingDiscardVideo,
  );

  function onkeydown(event: KeyboardEvent): void {
    if (
      event.defaultPrevented ||
      modalOpen ||
      document.querySelector('[role="dialog"], [role="alertdialog"]') !== null
    ) {
      return;
    }
    // A tool's number field keeps its keys, but Escape still cancels the tool.
    if (tool && event.key === 'Escape' && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      void cancelTool();
      return;
    }
    if (ownsKeys(event.target)) return;
    // The eyedropper's keys come first: Escape stops picking, the arrows move the point, and
    // Return picks, except on a button, which it presses.
    if (picking) {
      if (event.key === 'Escape') {
        event.preventDefault();
        setPicking(false);
        return;
      }
      const onButton = event.target instanceof Element && event.target.closest('button') !== null;
      if (!(event.key === 'Enter' && onButton) && viewerView?.pickKey(event)) {
        event.preventDefault();
        return;
      }
    }
    if (event.key === 'Escape' && slideshow.playing) {
      event.preventDefault();
      void stopSlideshow();
      return;
    }
    if (event.key === 'Escape' && comparing) {
      event.preventDefault();
      comparing = null;
      return;
    }
    // The annotate tool's own keys: its kinds, Delete, Escape to deselect, and undo and redo of the drawing.
    if (tool?.kind === 'annotate') {
      const chord = chordFromEvent(event);
      const action = chord ? actionFor(chord, overrides) : null;
      let handled = true;
      if (action === 'undo') tool.annotate.undo();
      else if (action === 'redo') tool.annotate.redo();
      else handled = tool.annotate.key(chord);
      if (handled) {
        event.preventDefault();
        return;
      }
    }
    if (tool && event.key === 'Escape') {
      event.preventDefault();
      void cancelTool();
      return;
    }
    // Enter applies, except where it presses a button or picks a preset.
    if (tool && event.key === 'Enter' && !(event.target instanceof Element && event.target.closest('button'))) {
      event.preventDefault();
      void applyTool();
      return;
    }
    // Escape hides the text layer first, then leaves edit mode, and finally exits fullscreen.
    if (event.key === 'Escape' && ocr && !tool) {
      event.preventDefault();
      closeText();
      return;
    }
    if (event.key === 'Escape' && edit) {
      event.preventDefault();
      finishEditing();
      return;
    }
    if (event.key === 'Escape' && videoEdit) {
      event.preventDefault();
      requestFinishVideoEditing();
      return;
    }
    if (isVideo && event.shiftKey && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        viewerView?.seekVideoBy(-5);
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        viewerView?.seekVideoBy(5);
        return;
      }
    }
    if (event.key === 'Escape' && fullscreen) {
      event.preventDefault();
      void setFullscreen(false);
      return;
    }
    if (event.key === ' ' && slideshow.playing) {
      event.preventDefault();
      slideshow.togglePause();
      showToast(t(slideshow.paused ? 'slideshow.paused' : 'slideshow.resumed'));
      return;
    }
    const chord = chordFromEvent(event);
    const id = chord ? actionFor(chord, overrides) : null;
    if (!id || !available(id)) return;
    // Let focused buttons, switches, and checkboxes handle Space natively.
    if (
      id === 'playLivePhoto' &&
      event.key === ' ' &&
      event.target instanceof Element &&
      event.target.closest('button, [role="switch"], [role="checkbox"], [role="menuitem"], a[href]')
    ) {
      return;
    }
    // Selected text (the info panel's values) copies as text.
    if (id === 'copyImage' && !(window.getSelection()?.isCollapsed ?? true)) return;
    event.preventDefault();
    run(id);
  }

  /**
   * Pointer distance from the top that reveals the title bar in full screen,
   * and hides it again. On macOS the top edge itself brings in the menu bar
   * and a strip with the traffic lights, which cover the bar, so there the
   * bar also comes in as the pointer reaches its height from below, where
   * nothing covers it.
   */
  const REVEAL_PX = isMac ? 44 : 4;
  const CONCEAL_PX = 72;

  function onpointermove(event: PointerEvent): void {
    if (!fullscreen || slideshow.playing) return;
    if (event.clientY <= REVEAL_PX) barRevealed = true;
    else if (event.clientY > CONCEAL_PX && !menuOpen) barRevealed = false;
  }

  function ondisplay(event: DisplayEvent): void {
    if (event.variant === 'display' && event.image.id === viewer.current?.id) slideshow.shown();
    displayListeners.forEach((listener) => listener(event));
  }

  onMount(() => {
    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === 'leave') dropping = false;
      else if (payload.type !== 'drop') dropping = true;
      else {
        dropping = false;
        const [first] = payload.paths;
        if (first) void openFrom(first, true);
      }
    });

    // Check after listening, so a request arriving in between is not missed.
    const unlistenOpen = listen(OPEN_REQUESTED, () => void openPending()).then((stop) => {
      void openPending();
      return stop;
    });

    // A saved screenshot opens straight into the annotate tool (DESIGN.md §6.5).
    const unlistenCapture = listen<string>(CAPTURE_SAVED, ({ payload }) => void annotateCapture(payload));
    const unlistenScan = listen<QrFound[]>(CAPTURE_SCANNED, ({ payload }) => showScan(payload, 'qr.noneOnScreen'));
    const unlistenPicked = listen<PickedColor>(CAPTURE_PICKED, ({ payload }) => (colorCard = { color: payload }));
    const unlistenFailed = listen<unknown>(CAPTURE_FAILED, ({ payload }) => captureFailed(payload));
    const unlistenPins = listen<PinsState>(PINS_CHANGED, ({ payload }) => (pins = payload));
    // The tray menu's items that need this window (Open, Settings, QR from Image/Clipboard), which Rust has brought forward.
    const unlistenTray = listen<string>(TRAY_ACTION, ({ payload }) => {
      if (payload === 'scanImageQr') void scanImage();
      else if (payload === 'scanClipboardQr') void scanClipboard();
      else run(payload as ActionId);
    });
    // Pins outlive a reload of this window (Rust keeps them), so ask once.
    void api.pinsState().then((state) => (pins = state));

    // The OS can leave full screen on its own (macOS's green button, its Esc).
    const unlistenResize = appWindow.onResized(async () => {
      const now = await appWindow.isFullscreen();
      // Leaving full screen on macOS leaves the keyboard on the window, not
      // the page, so no key works until a click (DESIGN.md §7.6).
      if (!now && !document.hasFocus()) void getCurrentWebview().setFocus();
      if (now === fullscreen) return;
      fullscreen = now;
      barRevealed = false;
      if (!now && slideshow.playing) slideshow.stop();
    });

    // The window starts hidden (window.rs) and is shown once a frame is
    // painted, so it never shows an empty page. WKWebView paints nothing for
    // a hidden window and reports the page as hidden; there the window is
    // shown first, or it would wait for the fallback in window.rs. Settings
    // load first so the first frame already has the user's theme.
    void (async () => {
      await settings.load();
      const paintsWhileHidden = document.visibilityState === 'visible';
      if (!paintsWhileHidden) await appWindow.show();
      await nextFrame();
      await nextFrame();
      if (paintsWhileHidden) await appWindow.show();
      const start = await benchConfig();
      if (start && viewerView) {
        const controls = viewerView;
        void runBench(start, {
          viewer,
          controls: () => controls,
          nextDisplay: (accept) =>
            new Promise((resolve) => {
              const listener = (event: DisplayEvent) => {
                if (!accept(event)) return;
                displayListeners.delete(listener);
                resolve(event);
              };
              displayListeners.add(listener);
            }),
        });
      } else {
        startUpdateChecks();
      }
    })();

    return () => {
      slideshow.stop();
      void unlisten.then((stop) => stop());
      void unlistenOpen.then((stop) => stop());
      void unlistenCapture.then((stop) => stop());
      void unlistenScan.then((stop) => stop());
      void unlistenPicked.then((stop) => stop());
      void unlistenFailed.then((stop) => stop());
      void unlistenPins.then((stop) => stop());
      void unlistenTray.then((stop) => stop());
      void unlistenResize.then((stop) => stop());
    };
  });
</script>

<svelte:window {onkeydown} {onpointermove} />

<!-- A title bar button, as Customize Title Bar placed it. -->
{#snippet barButton(id: ActionId)}
  {@const Icon = TOOL_ICONS[id]}
  {#if Icon}
    {@const copied = (id === 'copyImage' || id === 'copyPath') && copiedAction.is(id)}
    <!-- Names the tool for the title bar's right-click menu; it takes no room of its own. -->
    <span class="bar-tool" data-tool={id}>
      <IconButton
        label={copied ? t('copy.copied') : t(actionSpec(id).label)}
        shortcut={shortcutLabel(id, overrides)}
        pressed={barPressed(id)}
        disabled={!barEnabled(id)}
        onclick={() => run(id)}
      >
        {#if id === 'copyImage' || id === 'copyPath'}
          <CopyIcon {copied} icon={Icon} />
        {:else}
          <Icon size={16} strokeWidth={1.5} />
        {/if}
      </IconButton>
    </span>
  {/if}
{/snippet}

<!-- Focus returning from a native dialog must not pop a tooltip open. -->
<Tooltip.Provider delayDuration={500} ignoreNonKeyboardFocus>
  <div class="app">
    {#if !fullscreen || barRevealed}
      <!-- A right-click on the bar offers to customize it, and to remove the tool under the pointer. -->
      <ContextMenu.Root>
        <ContextMenu.Trigger>
          {#snippet child({ props })}
            <div
              {...props}
              class="bar"
              class:overlay={fullscreen}
              oncontextmenucapture={(event) => {
                const tool = event.target instanceof Element ? event.target.closest('[data-tool]') : null;
                barMenuTool = BAR_TOOLS.find((id) => id === tool?.getAttribute('data-tool')) ?? null;
              }}
            >
              <TitleBar
                {title}
                {detail}
                leading={bar.leading}
                trailing={bar.trailing}
                button={barButton}
                bind:hidden={barHidden}
              >
                {#snippet start()}
                  <IconButton
                    label={t('action.settings')}
                    shortcut={shortcutLabel('settings', overrides)}
                    pressed={settingsOpen}
                    onclick={() => openSettings('general')}
                  >
                    <Settings size={16} strokeWidth={1.5} />
                  </IconButton>
                {/snippet}
                {#snippet end()}
                  <MoreMenu items={menuItems} bind:open={menuOpen} />
                {/snippet}
              </TitleBar>
            </div>
          {/snippet}
        </ContextMenu.Trigger>
        <ContextMenu.Portal>
          <ContextMenu.Content class="menu">
            {@const Customize = TOOL_ICONS.customizeTitleBar}
            {#if barMenuTool}
              {@const tool = barMenuTool}
              <ContextMenu.Item
                class="menu-item"
                onSelect={() => settings.update({ titleBar: removeTool(bar, tool) })}
              >
                <CircleMinus size={16} strokeWidth={1.5} />
                <span>{t('titleBar.removeTool', { tool: t(actionSpec(tool).label) })}</span>
              </ContextMenu.Item>
            {/if}

            <ContextMenu.Item class="menu-item" onSelect={() => (customizing = true)}>
              {#if Customize}<Customize size={16} strokeWidth={1.5} />{/if}
              <span>{t('action.customizeTitleBar')}</span>
            </ContextMenu.Item>
          </ContextMenu.Content>
        </ContextMenu.Portal>
      </ContextMenu.Root>
    {/if}

    <main class="body">
      <div class="stage">
        <div class="canvas-area">
          <Viewer
            bind:this={viewerView}
            {viewer}
            onopen={openDialog}
            onopenphotos={offersPhotosPicker ? openPhotosDialog : undefined}
            {pickingPhotos}
            onopenrecent={(path) => void openFrom(path, true)}
            {ondisplay}
            {dropping}
            immersive={fullscreen}
            edited={(tool?.kind === 'adjust'
              ? tool.adjust.preview
              : tool?.kind === 'watermark'
                ? tool.watermark.dragging
                  ? tool.watermark.image
                  : tool.watermark.preview
                : null) ??
              edit?.image ??
              null}
            onturn={edit ? () => run('rotateRight') : videoEdit?.editable ? () => videoEdit?.turn(1) : undefined}
            turnable={!tool}
            text={tool ? null : (ocr?.result ?? null)}
            reading={!tool && ocr !== null && ocr.result === null}
            oncopytext={(text, announce) => copyToClipboard(text, announce ? t('toast.copiedText') : undefined)}
            picking={picking && !tool && !comparing}
            onpick={(target, pixel) => void pickAt(target, pixel)}
            keepView={tool?.kind === 'watermark' || tool?.kind === 'adjust'}
            watermark={tool?.kind === 'watermark' ? tool.watermark : null}
            onmotionerror={() => showToast(t('motion.playbackFailed'))}
            {videoEdit}
            paused={comparing !== null}
            oncaptureframe={() => {
              viewerView?.pauseVideo();
              videoExportMode = 'frame';
              videoExporting = true;
            }}
            onvideoerror={() => showToast(t('video.playbackFailed'))}
          />
          {#if tool?.kind === 'crop'}<CropStage tool={tool.crop} />{/if}
          {#if tool?.kind === 'annotate'}<AnnotateStage tool={tool.annotate} />{/if}
          {#if ocr && !tool}
            <OcrBar result={ocr.result} oncopy={(text) => copyToClipboard(text)} ondone={closeText} />
          {/if}
          {#if colorCard}
            <ColorCard
              color={colorCard.color}
              oncopy={(value) => copyToClipboard(value)}
              onclose={() => {
                setPicking(false);
                colorCard = null;
              }}
            />
          {/if}
          {#if comparing}
            <CompareView
              bind:this={compareView}
              base={comparing.base}
              other={comparing.other}
              entries={stillEntries}
              onpairchange={([base, other]) => (comparing = { base, other })}
              ondone={() => (comparing = null)}
            />
          {/if}
        </div>
        {#if edit && !fullscreen}
          <EditPanel
            state={edit}
            {tool}
            shortcut={(id) => shortcutLabel(id, overrides)}
            onaction={(id) => {
              if (available(id)) run(id);
            }}
            onrevert={() => void changeEdit(api.editRevert)}
            ondone={finishEditing}
            onapply={() => void applyTool()}
            oncancel={() => void cancelTool()}
          />
        {:else if videoEdit && !fullscreen}
          <VideoEditPanel
            doc={videoEdit}
            shortcut={(id) => shortcutLabel(id, overrides)}
            getCurrentTime={() => viewerView?.getVideoCurrentTime() ?? 0}
            onexport={() => {
              videoExportMode = 'video';
              videoExporting = true;
            }}
            onsave={askToSave}
            ondone={requestFinishVideoEditing}
          />
        {:else if showInspector}
          <Inspector {image} />
        {/if}
      </div>
      {#if showFilmstrip}
        {@const comparePath = comparing?.other.path}
        <Filmstrip
          entries={viewer.entries}
          index={comparePath !== undefined
            ? viewer.entries.findIndex((entry) => entry.path === comparePath)
            : viewer.index}
          onselect={(index) => {
            // In compare mode a thumbnail becomes the image compared with.
            const entry = viewer.entries[index];
            if (comparing) {
              if (entry && !entry.video) void compareView?.choose(entry.path);
            } else if (!edit && !videoEdit) void viewer.goTo(index);
          }}
        />
      {/if}
    </main>

    {#if dropping}
      <div class="drop" class:fullscreen>
        <ImageDown size={32} strokeWidth={1.25} />
        <span>{t('viewer.dropToOpen')}</span>
      </div>
    {/if}

    <Toast />
  </div>

  <CommandPalette bind:open={paletteOpen} items={paletteItems} />
  <SettingsSheet
    bind:open={settingsOpen}
    bind:tab={settingsTab}
    oncustomize={() => {
      settingsOpen = false;
      customizing = true;
    }}
  />
  {#if customizing}
    <CustomizeTitleBar bind:open={customizing} />
  {/if}
  <QrScanChooser
    bind:open={showingScanChooser}
    hasImage={!isVideo && (edit?.image ?? image) !== null}
    onimage={() => void scanImage()}
    onscreen={() => void startCapture('scanQr')}
    onclipboard={() => void scanClipboard()}
  />
  {#if trashTarget}
    {@const target = trashTarget}
    {@const windows = platform === 'windows'}
    <ConfirmDialog
      bind:open={confirmingTrash}
      title={t(windows ? 'trash.confirmTitleWindows' : 'trash.confirmTitle', { name: target.name })}
      description={t(windows ? 'trash.confirmBodyWindows' : 'trash.confirmBody')}
      confirmLabel={t(windows ? 'action.trashWindows' : 'action.trash')}
      cancelLabel={t('trash.cancel')}
      destructive
      onconfirm={() => void moveToTrash(target)}
    />
  {/if}
  <ConfirmDialog
    bind:open={captureDenied}
    title={t('capture.deniedTitle')}
    description={t('capture.deniedBody')}
    confirmLabel={t('capture.openSettings')}
    cancelLabel={t('capture.notNow')}
    onconfirm={() => void openUrl(SCREEN_RECORDING_SETTINGS)}
  />
  {#if exporting && image}
    <ExportSheet
      bind:open={exporting}
      image={edit?.image ?? image}
      source={image}
      ops={edit?.ops ?? []}
      onexported={(path) => {
        showToast(t('toast.exported', { name: fileName(path) }));
        void viewer.refreshFolder();
      }}
      onfailed={(error) => showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.exportFailed'))}
    />
  {/if}
  {#if upscaling && image}
    {@const file = image}
    <UpscaleSheet
      bind:open={upscaling}
      image={edit?.image ?? file}
      source={file}
      onupscaled={(path) => {
        showToast(t('upscale.saved', { name: fileName(path) }));
        if (edit) finishEditing();
        void openFrom(path, false);
      }}
      onfailed={(error) => showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'upscale.failed'))}
    />
  {/if}
  {#if videoExporting && image && isVideo}
    <VideoExportSheet
      bind:open={videoExporting}
      {image}
      initialMode={videoExportMode}
      editDoc={videoEdit}
      getCurrentTime={() => viewerView?.getVideoCurrentTime() ?? 0}
      oncaptureframe={(fmt, qual) => viewerView?.captureVideoFrame(fmt, qual) ?? Promise.resolve(null)}
      onexported={(path) => {
        showToast(t('toast.exported', { name: fileName(path) }));
        void viewer.refreshFolder();
      }}
      onfailed={(error) =>
        showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.exportFailed'))}
    />
  {/if}
  {#if stitching}
    <StitchSheet
      bind:open={stitching}
      entries={stillEntries}
      current={stillEntries.find((entry) => entry.path === viewer.current?.path) ?? null}
      onexported={(path) => {
        showToast(t('toast.exported', { name: fileName(path) }));
        void viewer.refreshFolder();
      }}
      onfailed={(error) => showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.stitchFailed'))}
    />
  {/if}
  {#if makingPdf}
    <PdfSheet
      bind:open={makingPdf}
      entries={stillEntries}
      current={stillEntries.find((entry) => entry.path === viewer.current?.path) ?? null}
      onexported={(path) =>
        showToast(t('toast.exported', { name: fileName(path) }), {
          action: {
            label: t(actionSpec('reveal').label),
            run: () => void api.pdfReveal().catch(() => showToast(t('toast.revealFailed'))),
          },
        })}
      onfailed={(error) => showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'pdf.failed'))}
    />
  {/if}
  {#if batching}
    <BatchSheet bind:open={batching} entries={stillEntries} onwritten={() => void viewer.refreshFolder()} />
  {/if}
  {#if scrubbing && image}
    {@const file = image}
    <ScrubSheet
      bind:open={scrubbing}
      image={file}
      oncopied={(path) => {
        showToast(t('scrub.saved', { name: fileName(path) }));
        void openFrom(path, false);
      }}
      onremoved={() => {
        showToast(t('scrub.removedFrom', { name: file.name }));
        // The file is a new version now, which the info panel describes afresh.
        void viewer.openFile(file.path);
      }}
      onfailed={(error, original) => {
        const denied = errorKind(error) === 'denied';
        showToast(t(denied ? (original ? 'toast.saveDenied' : 'toast.exportDenied') : 'scrub.failed'));
      }}
    />
  {/if}
  {#if creatingQr}
    <QrCreateSheet
      bind:open={creatingQr}
      imageId={isVideo ? null : ((edit?.image ?? image)?.id ?? null)}
      onexported={() => void viewer.refreshFolder()}
    />
  {/if}
  {#if extractingPalette && image}
    <PaletteSheet
      bind:open={extractingPalette}
      image={edit?.image ?? image}
      oncopy={(text, message) => copyToClipboard(text, message)}
      onexported={(path) => {
        showToast(t('toast.exported', { name: fileName(path) }));
        void viewer.refreshFolder();
      }}
      onfailed={(error) => showToast(t(errorKind(error) === 'denied' ? 'toast.exportDenied' : 'toast.exportFailed'))}
    />
  {/if}
  {#if showingScan}
    <QrScanSheet bind:open={showingScan} found={scanned} />
  {/if}
  {#if showingCaptureChooser}
    <CaptureChooser
      bind:open={showingCaptureChooser}
      onchoose={(purpose) => {
        // Give the chooser sheet a moment to leave the screen before capturing,
        // while picos's main window itself stays visible.
        setTimeout(() => void startCapture(purpose), 140);
      }}
    />
  {/if}
  {#if downloadingOcr}
    <OcrDownloadSheet bind:open={downloadingOcr} ondownloaded={() => void recognizeText()} />
  {/if}
  {#if showingAbout}
    <AboutSheet bind:open={showingAbout} />
  {/if}
  {#if installingUpdate}
    <UpdateSheet
      bind:open={showingUpdate}
      update={installingUpdate}
      unsaved={(edit !== null && edit.ops.length > 0) || Boolean(videoEdit?.changed)}
    />
  {/if}
  <ConfirmDialog
    bind:open={confirmingDiscardVideo}
    title={t('video.discardTitle')}
    description={t('video.discardBody')}
    confirmLabel={t('video.discardConfirm')}
    cancelLabel={t('trash.cancel')}
    destructive
    onconfirm={finishVideoEditing}
  />
  {#if viewer.current}
    <ConfirmDialog
      bind:open={confirmingSave}
      title={t('save.confirmTitle', { name: viewer.current.name })}
      description={t('save.confirmBody')}
      confirmLabel={t('save.confirm')}
      cancelLabel={t('trash.cancel')}
      onconfirm={() => {
        if (dontAskAgain) askBeforeSave = false;
        void (videoEdit ? saveVideoEdits() : saveEdits());
      }}
    >
      <Checkbox checked={dontAskAgain} onCheckedChange={(checked) => (dontAskAgain = checked)} label={t('save.dontAsk')} />
    </ConfirmDialog>
  {/if}
</Tooltip.Provider>

<style>
  .app {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .stage {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  /* The viewer, and the crop tool over it. */
  .canvas-area {
    position: relative;
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  .bar-tool {
    display: contents;
  }

  .overlay {
    position: absolute;
    inset: 0 0 auto;
    z-index: 40;
    box-shadow: var(--shadow-floating);
    animation: bar-in var(--duration-medium) var(--ease);
  }

  @keyframes bar-in {
    from {
      transform: translateY(calc(-100% * var(--motion)));
    }
  }

  .drop {
    position: absolute;
    inset: calc(var(--titlebar-height) + var(--space-3)) var(--space-3) var(--space-3);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 2px dashed var(--accent);
    border-radius: var(--radius-sheet);
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    color: var(--accent-text);
    font: var(--text-callout);
    pointer-events: none;
  }

  .drop.fullscreen {
    inset: var(--space-3);
  }
</style>
