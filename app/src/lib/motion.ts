import { listen } from '@tauri-apps/api/event';

import { REDUCE_MOTION_CHANGED } from './ipc/api';

/**
 * Reduced motion (DESIGN.md §7.6) is on while the root element has this
 * attribute: tokens.css and the components' styles select on it, and
 * `reducedMotion` reads it.
 */
const ATTRIBUTE = 'data-reduce-motion';

/** Whether motion is reduced now. Glides and smooth scrolls check it as they start. */
export function reducedMotion(): boolean {
  return document.documentElement.hasAttribute(ATTRIBUTE);
}

/**
 * A CSS time, such as a motion token's value, in milliseconds. The build's
 * minifier writes `200ms` as `.2s`, so both units occur.
 */
export function milliseconds(time: string): number {
  const value = parseFloat(time);
  return /ms\s*$/.test(time) ? value : value * 1000;
}

/** Where the OS's setting comes from; tests pass their own. */
export interface MotionSource {
  /** macOS: the setting as picos read it when the window opened (`motion.rs`); `undefined` elsewhere. */
  native: boolean | undefined;
  /** macOS: calls `apply` with each new value picos sends. */
  onNativeChange(apply: (reduce: boolean) => void): void;
  /** Windows and Linux: the webview's `prefers-reduced-motion`, which follows the setting live. */
  media(): Pick<MediaQueryList, 'matches' | 'addEventListener'>;
}

const SYSTEM: MotionSource = {
  get native() {
    return window.__PICOS__?.reduceMotion;
  },
  onNativeChange: (apply) => void listen<boolean>(REDUCE_MOTION_CHANGED, (event) => apply(event.payload)),
  media: () => matchMedia('(prefers-reduced-motion: reduce)'),
};

/**
 * Keeps the root attribute in step with the OS's setting, in every window.
 * On macOS the webview's media query keeps the value it had when the webview
 * started, so picos's own reading is used there instead of it.
 */
export function followReducedMotion(
  root: Pick<Element, 'toggleAttribute'> = document.documentElement,
  source: MotionSource = SYSTEM,
): void {
  const apply = (reduce: boolean) => void root.toggleAttribute(ATTRIBUTE, reduce);
  if (source.native !== undefined) {
    apply(source.native);
    source.onNativeChange(apply);
    return;
  }
  const media = source.media();
  apply(media.matches);
  media.addEventListener('change', (event) => apply(event.matches));
}
