/**
 * Geometry for compare mode (DESIGN.md §6.10, "Compare"). Pure functions, so
 * the shared view is unit-tested without a webview.
 *
 * Both images live in one shared *frame*: as wide as the wider image and as
 * tall as the taller one. Each image is fitted into the frame, centered, at
 * the largest scale that keeps it whole, so images of the same aspect ratio
 * cover the frame exactly and the same point of the scene lines up whatever
 * their pixel sizes. No image is ever shrunk to fit: the wider or taller one
 * keeps scale 1, so 100 % shows it pixel for pixel. A single `View` places
 * the frame in a pane, exactly as the viewer's places an image (`../viewer/zoom`),
 * and each image's own view follows from it; zoom and pan change only that
 * one view, which is what keeps the two images synchronized.
 */
import type { Point, Size, View } from '../viewer/zoom';

/** How the two images are shown. */
export type CompareLayout = 'sideBySide' | 'swipe' | 'onion';

/** Where an image sits in the frame: frame units per image pixel, and its top-left corner. */
export interface Placement {
  scale: number;
  x: number;
  y: number;
}

/** The shared frame of two images: the wider one's width and the taller one's height. */
export function frameOf(a: Size, b: Size): Size {
  return { width: Math.max(a.width, b.width), height: Math.max(a.height, b.height) };
}

/** `image` fitted into `frame` and centered in it. */
export function placeIn(image: Size, frame: Size): Placement {
  const scale = Math.min(frame.width / image.width, frame.height / image.height);
  return {
    scale,
    x: (frame.width - image.width * scale) / 2,
    y: (frame.height - image.height * scale) / 2,
  };
}

/** One image's own view, in its pixels, given the frame's view in the pane. */
export function imageView(view: View, place: Placement): View {
  return {
    scale: view.scale * place.scale,
    x: view.x + place.x * view.scale,
    y: view.y + place.y * view.scale,
  };
}

/** Each pane of `area`: two even halves side by side, otherwise the whole area. */
export function paneSize(area: Size, layout: CompareLayout): Size {
  return layout === 'sideBySide' ? { width: area.width / 2, height: area.height } : area;
}

/** `point` in the area, in the coordinates of the pane under it. */
export function toPane(point: Point, area: Size, layout: CompareLayout): Point {
  const half = area.width / 2;
  if (layout !== 'sideBySide' || point.x < half) return point;
  return { x: point.x - half, y: point.y };
}

/**
 * Moves the view by half of a pane's change in size, so the frame point at
 * the pane's center stays there; the caller clamps the result.
 */
export function recenter(view: View, from: Size, to: Size): View {
  return {
    scale: view.scale,
    x: view.x + (to.width - from.width) / 2,
    y: view.y + (to.height - from.height) / 2,
  };
}

/** The range of pane x where the swipe divider may sit. */
export interface Span {
  min: number;
  max: number;
}

/**
 * Where the swipe divider may sit: over the frame as it shows, within the
 * pane, so it never hides in the empty margin beside a narrow image. The
 * frame spans the wider image, so this is where either image shows.
 */
export function dividerSpan(view: View, frame: Size, pane: Size): Span {
  const min = Math.max(0, view.x);
  const max = Math.min(pane.width, view.x + frame.width * view.scale);
  return max > min ? { min, max } : { min: 0, max: Math.max(0, pane.width) };
}

/**
 * The divider's x in the pane: `fraction` of the pane's width, kept inside
 * `span`. The fraction stays as the user left it, so zooming out and back in
 * returns the divider to where it was.
 */
export function dividerX(fraction: number, pane: Size, span: Span): number {
  return Math.min(span.max, Math.max(span.min, fraction * pane.width));
}

/** The fraction of the pane's width that puts the divider at `x`, kept inside `span`. */
export function dividerFraction(x: number, pane: Size, span: Span): number {
  if (pane.width <= 0) return 0.5;
  return Math.min(span.max, Math.max(span.min, x)) / pane.width;
}

/**
 * The folder index of the image compare starts with beside the image at
 * `index`: the next one, or the previous one for the last image; -1 when the
 * folder has no other image.
 */
export function otherIndex(index: number, count: number): number {
  if (count < 2 || index < 0 || index >= count) return -1;
  return index < count - 1 ? index + 1 : index - 1;
}
