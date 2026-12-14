/**
 * Pure geometry helpers for the draggable viewer HUD (`Hud.svelte`): clamping
 * its top-left position inside the viewer frame and testing whether a pointer
 * sits inside its bounds after a recenter.
 */

export interface HudPlace {
  x: number;
  y: number;
}

export interface HudBounds {
  width: number;
  height: number;
}

/** Distance in CSS pixels the pointer must move before a press becomes a drag. */
export const HUD_DRAG_THRESHOLD = 3;

/** Moves `place` as little as keeps a `bar`-sized HUD wholly inside `frame`. */
export function clampHudPlace(place: HudPlace, bar: HudBounds, frame: HudBounds): HudPlace {
  return {
    x: Math.min(Math.max(place.x, 0), Math.max(0, frame.width - bar.width)),
    y: Math.min(Math.max(place.y, 0), Math.max(0, frame.height - bar.height)),
  };
}

/** Whether `(x, y)` lies inside `rect`. */
export function pointInRect(
  x: number,
  y: number,
  rect: { left: number; top: number; right: number; bottom: number },
): boolean {
  return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
}

/**
 * Vector from `after`'s center back to `before`'s center, used to FLIP-animate
 * the HUD in a straight line from its dragged spot to its recentered position.
 */
export function recenterOffset(
  before: { left: number; top: number; width: number; height: number },
  after: { left: number; top: number; width: number; height: number },
): HudPlace {
  return {
    x: before.left + before.width / 2 - (after.left + after.width / 2),
    y: before.top + before.height / 2 - (after.top + after.height / 2),
  };
}
