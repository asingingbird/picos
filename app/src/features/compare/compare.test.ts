import { describe, expect, it } from 'vitest';

import { clampView, modeView, zoomAround, type Point, type Size, type View } from '../viewer/zoom';
import {
  dividerFraction,
  dividerSpan,
  dividerX,
  frameOf,
  imageView,
  otherIndex,
  paneSize,
  placeIn,
  recenter,
  toPane,
} from './compare';

/** Where image pixel `point` lands in the pane under `view`. */
function onScreen(view: View, point: Point): Point {
  return { x: view.x + point.x * view.scale, y: view.y + point.y * view.scale };
}

/** The views of two images in a shared view of their frame. */
function views(a: Size, b: Size, view: View): [View, View] {
  const frame = frameOf(a, b);
  return [imageView(view, placeIn(a, frame)), imageView(view, placeIn(b, frame))];
}

describe('frameOf and placeIn', () => {
  it('lines up the same point of two sizes of one photo', () => {
    const large = { width: 6000, height: 4000 };
    const small = { width: 1500, height: 1000 };
    expect(frameOf(large, small)).toEqual(large);
    expect(placeIn(large, large)).toEqual({ scale: 1, x: 0, y: 0 });
    expect(placeIn(small, large)).toEqual({ scale: 4, x: 0, y: 0 });
    const [first, second] = views(large, small, { scale: 0.2, x: 30, y: -40 });
    // The center and a corner of the scene land on the same screen point in both.
    expect(onScreen(first, { x: 3000, y: 2000 })).toEqual(onScreen(second, { x: 750, y: 500 }));
    expect(onScreen(first, { x: 6000, y: 4000 })).toEqual(onScreen(second, { x: 1500, y: 1000 }));
  });

  it('is the same whichever image comes first, so Swap keeps the view', () => {
    const a = { width: 4000, height: 3000 };
    const b = { width: 3000, height: 4000 };
    expect(frameOf(a, b)).toEqual(frameOf(b, a));
    expect(frameOf(a, b)).toEqual({ width: 4000, height: 4000 });
  });

  it('centers images of other aspect ratios in the frame, at their own pixels', () => {
    const landscape = { width: 4000, height: 3000 };
    const portrait = { width: 3000, height: 4000 };
    const frame = frameOf(landscape, portrait);
    expect(placeIn(landscape, frame)).toEqual({ scale: 1, x: 0, y: 500 });
    expect(placeIn(portrait, frame)).toEqual({ scale: 1, x: 500, y: 0 });
    // Their centers line up.
    const [first, second] = views(landscape, portrait, { scale: 0.25, x: 10, y: 20 });
    expect(onScreen(first, { x: 2000, y: 1500 })).toEqual(onScreen(second, { x: 1500, y: 2000 }));
  });

  it('enlarges a smaller image of another shape to touch the frame, never shrinks one', () => {
    const photo = { width: 6000, height: 4000 };
    const square = { width: 1000, height: 1000 };
    const frame = frameOf(photo, square);
    expect(placeIn(square, frame)).toEqual({ scale: 4, x: 1000, y: 0 });
    expect(placeIn(photo, frame).scale).toBe(1);
  });
});

describe('the shared view', () => {
  const pane = { width: 1000, height: 800 };
  const a = { width: 6000, height: 4000 };
  const b = { width: 3000, height: 2000 };

  it('zooms both images around the same point', () => {
    const frame = frameOf(a, b);
    const fitted = modeView('fit', frame, pane, 1);
    const anchor = { x: 700, y: 300 };
    const zoomed = clampView(zoomAround(fitted, fitted.scale * 4, anchor), frame, pane);
    const [first, second] = views(a, b, zoomed);
    expect(second.scale).toBeCloseTo(first.scale * 2);
    // The scene point under the pointer before is still under it in both images.
    const [before] = views(a, b, fitted);
    const scene = { x: (anchor.x - before.x) / before.scale, y: (anchor.y - before.y) / before.scale };
    const there = onScreen(first, scene);
    expect(there.x).toBeCloseTo(anchor.x);
    expect(there.y).toBeCloseTo(anchor.y);
    const other = onScreen(second, { x: scene.x / 2, y: scene.y / 2 });
    expect(other.x).toBeCloseTo(anchor.x);
    expect(other.y).toBeCloseTo(anchor.y);
  });

  it('pans both images by the same distance', () => {
    const start = { scale: 0.5, x: -100, y: -50 };
    const moved = { scale: 0.5, x: -160, y: -20 };
    const [first0, second0] = views(a, b, start);
    const [first1, second1] = views(a, b, moved);
    expect(first1.x - first0.x).toBe(-60);
    expect(second1.x - second0.x).toBe(-60);
    expect(second1.y - second0.y).toBe(30);
  });

  it('splits the area into two even panes side by side, and maps the pointer into the one under it', () => {
    const area = { width: 1200, height: 700 };
    expect(paneSize(area, 'sideBySide')).toEqual({ width: 600, height: 700 });
    expect(paneSize(area, 'swipe')).toEqual(area);
    expect(toPane({ x: 250, y: 40 }, area, 'sideBySide')).toEqual({ x: 250, y: 40 });
    expect(toPane({ x: 850, y: 40 }, area, 'sideBySide')).toEqual({ x: 250, y: 40 });
    expect(toPane({ x: 850, y: 40 }, area, 'onion')).toEqual({ x: 850, y: 40 });
  });

  it('keeps the point at the pane center when the pane changes size', () => {
    const frame = frameOf(a, b);
    const view = { scale: 0.5, x: -1000, y: -600 };
    const half = { width: 600, height: 700 };
    const whole = { width: 1200, height: 700 };
    const centerBefore = { x: (300 - view.x) / view.scale, y: (350 - view.y) / view.scale };
    const after = clampView(recenter(view, half, whole), frame, whole);
    expect((600 - after.x) / after.scale).toBeCloseTo(centerBefore.x);
    expect((350 - after.y) / after.scale).toBeCloseTo(centerBefore.y);
  });
});

describe('the swipe divider', () => {
  const pane = { width: 1000, height: 800 };

  it('stays over the images when they are narrower than the pane', () => {
    // A 600 px wide frame centered in a 1000 px pane.
    const view = { scale: 0.2, x: 200, y: 0 };
    const frame = { width: 3000, height: 4000 };
    const span = dividerSpan(view, frame, pane);
    expect(span).toEqual({ min: 200, max: 800 });
    expect(dividerX(0.5, pane, span)).toBe(500);
    expect(dividerX(0.05, pane, span)).toBe(200);
    expect(dividerX(1, pane, span)).toBe(800);
  });

  it('may cross the whole pane when the images cover it', () => {
    const span = dividerSpan({ scale: 1, x: -500, y: -200 }, { width: 4000, height: 3000 }, pane);
    expect(span).toEqual({ min: 0, max: 1000 });
    expect(dividerX(-0.2, pane, span)).toBe(0);
    expect(dividerX(1.3, pane, span)).toBe(1000);
  });

  it('keeps its place across a zoom that briefly pushed it to an edge', () => {
    const frame = { width: 4000, height: 3000 };
    const split = dividerFraction(150, pane, dividerSpan({ scale: 1, x: -500, y: 0 }, frame, pane));
    expect(split).toBe(0.15);
    const zoomedOut = dividerSpan({ scale: 0.1, x: 300, y: 0 }, frame, pane);
    expect(dividerX(split, pane, zoomedOut)).toBe(300);
    const zoomedIn = dividerSpan({ scale: 1, x: -500, y: 0 }, frame, pane);
    expect(dividerX(split, pane, zoomedIn)).toBe(150);
  });

  it('stores a dragged place within the span', () => {
    const span = { min: 200, max: 800 };
    expect(dividerFraction(900, pane, span)).toBe(0.8);
    expect(dividerFraction(-40, pane, span)).toBe(0.2);
    expect(dividerFraction(430, pane, span)).toBe(0.43);
  });
});

describe('otherIndex', () => {
  it('starts beside the next image', () => {
    expect(otherIndex(0, 25)).toBe(1);
    expect(otherIndex(12, 25)).toBe(13);
  });

  it('takes the previous image for the last one', () => {
    expect(otherIndex(24, 25)).toBe(23);
    expect(otherIndex(1, 2)).toBe(0);
  });

  it('has nothing to offer alone, or outside the folder', () => {
    expect(otherIndex(0, 1)).toBe(-1);
    expect(otherIndex(-1, 25)).toBe(-1);
    expect(otherIndex(25, 25)).toBe(-1);
  });
});
