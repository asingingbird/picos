/**
 * Zoom and pan geometry for the viewer canvas. Pure functions, so the
 * interaction code stays small and the math is unit-tested.
 *
 * `scale` is CSS pixels per image pixel. The zoom level users see is device
 * pixels per image pixel (`scale × devicePixelRatio`), so 100 % means one
 * image pixel per screen pixel.
 */

export interface Size {
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

/** Where the image sits in the viewport: its top-left corner and scale. */
export interface View {
  scale: number;
  x: number;
  y: number;
}

/** Zoom levels the zoom buttons step through, in device pixels per image pixel. */
export const ZOOM_STEPS = [
  0.02, 0.05, 0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16, 24, 32,
] as const;

export const MIN_ZOOM = ZOOM_STEPS[0];
export const MAX_ZOOM = ZOOM_STEPS[ZOOM_STEPS.length - 1]!;

/** Scale that fits the whole image, never enlarging it beyond 100 %. */
export function fitScale(image: Size, viewport: Size, dpr: number): number {
  const ratio = dpr > 0 ? dpr : 1;
  if (image.width <= 0 || image.height <= 0 || viewport.width <= 0 || viewport.height <= 0) {
    return 1 / ratio;
  }
  const fit = Math.min(viewport.width / image.width, viewport.height / image.height);
  return Math.min(fit, 1 / ratio);
}

/** The image centered in the viewport at `scale`. */
export function centered(image: Size, viewport: Size, scale: number): View {
  return {
    scale,
    x: (viewport.width - image.width * scale) / 2,
    y: (viewport.height - image.height * scale) / 2,
  };
}

export function fitView(image: Size, viewport: Size, dpr: number): View {
  return centered(image, viewport, fitScale(image, viewport, dpr));
}

/** Scale that covers the whole viewport, cropping the longer side; small images are enlarged. */
export function fillScale(image: Size, viewport: Size, dpr: number): number {
  const fill = Math.max(viewport.width / image.width, viewport.height / image.height);
  return clampScale(fill, dpr);
}

/** A zoom mode the view keeps while the window resizes. */
export type ZoomMode = 'fit' | 'fill';

export function modeView(mode: ZoomMode, image: Size, viewport: Size, dpr: number): View {
  const scale = mode === 'fit' ? fitScale(image, viewport, dpr) : fillScale(image, viewport, dpr);
  return centered(image, viewport, scale);
}

export function distance(a: Point, b: Point): number {
  return Math.hypot(a.x - b.x, a.y - b.y);
}

export function midpoint(a: Point, b: Point): Point {
  return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
}

/**
 * Changes the scale and moves the image so the point that was under `from`
 * ends up under `to`; a pinch that also slides uses both.
 */
export function anchorAt(view: View, scale: number, from: Point, to: Point): View {
  if (view.scale <= 0 || !Number.isFinite(view.scale)) {
    return { scale, x: to.x, y: to.y };
  }
  return {
    scale,
    x: to.x - ((from.x - view.x) / view.scale) * scale,
    y: to.y - ((from.y - view.y) / view.scale) * scale,
  };
}

/** Changes the scale while keeping the image point under `anchor` in place. */
export function zoomAround(view: View, scale: number, anchor: Point): View {
  return anchorAt(view, scale, anchor, anchor);
}

/**
 * Keeps the image on screen: an axis smaller than the viewport is centered,
 * a larger one may not leave a gap at either edge.
 */
export function clampView(view: View, image: Size, viewport: Size): View {
  const axis = (offset: number, imageSide: number, viewportSide: number) => {
    const shown = imageSide * view.scale;
    if (shown <= viewportSide) return (viewportSide - shown) / 2;
    return Math.min(0, Math.max(viewportSide - shown, offset));
  };
  return {
    scale: view.scale,
    x: axis(view.x, image.width, viewport.width),
    y: axis(view.y, image.height, viewport.height),
  };
}

/**
 * `view` carried over from a picture `from` pixels big to one `to` pixels big of the same image (a
 * tool's preview, made on a copy fitted to the screen), so the image covers the same part of the
 * screen; null when their proportions differ by more than rounding each side to whole pixels does.
 */
export function carryView(view: View, from: Size, to: Size): View | null {
  const rounding = (from.width + from.height + to.width + to.height) / 2;
  if (Math.abs(from.width * to.height - to.width * from.height) > rounding) return null;
  return { scale: (view.scale * from.width) / to.width, x: view.x, y: view.y };
}

/** Clamps a CSS scale to the supported zoom range. */
export function clampScale(scale: number, dpr: number): number {
  return Math.min(MAX_ZOOM / dpr, Math.max(MIN_ZOOM / dpr, scale));
}

/** The next zoom step above (`direction` 1) or below (-1) the current zoom. */
export function stepScale(scale: number, direction: 1 | -1, dpr: number): number {
  const zoom = scale * dpr;
  const epsilon = 1e-6;
  const step =
    direction > 0
      ? ZOOM_STEPS.find((candidate) => candidate > zoom + epsilon)
      : [...ZOOM_STEPS].reverse().find((candidate) => candidate < zoom - epsilon);
  return (step ?? (direction > 0 ? MAX_ZOOM : MIN_ZOOM)) / dpr;
}

/** The zoom level shown to users, in percent. */
export function zoomPercent(scale: number, dpr: number): number {
  return Math.round(scale * dpr * 100);
}

/** Pixels per line for wheel events that count lines. */
export const WHEEL_LINE_PX = 16;

/**
 * Largest zoom delta one wheel event applies, in pixels. A pinch sends many
 * small deltas and a mouse notch one of about 100; capping each event at
 * this keeps a Ctrl + wheel notch to a step of about 20 %.
 */
const WHEEL_ZOOM_CAP_PX = 20;

/** What a wheel event does: zoom by a factor around the pointer, or pan. */
export type WheelAction = { zoom: number } | { pan: Point };

/**
 * A wheel event with Ctrl (also how WebView2 reports a trackpad pinch) or ⌘
 * zooms; any other wheel, mouse or two-finger scroll alike, pans the image
 * the way a scroll moves a page, as in Preview (DESIGN.md §6.1, item 5).
 * `pageHeight` is what one page of a page-counting wheel moves.
 */
export function wheelAction(
  event: Pick<WheelEvent, 'deltaX' | 'deltaY' | 'deltaMode' | 'ctrlKey' | 'metaKey'>,
  pageHeight: number,
): WheelAction {
  const unit = event.deltaMode === 1 ? WHEEL_LINE_PX : event.deltaMode === 2 ? pageHeight : 1;
  if (event.ctrlKey || event.metaKey) {
    const delta = Math.min(WHEEL_ZOOM_CAP_PX, Math.max(-WHEEL_ZOOM_CAP_PX, event.deltaY * unit));
    return { zoom: Math.exp(-delta * 0.01) };
  }
  return { pan: { x: -event.deltaX * unit, y: -event.deltaY * unit } };
}
