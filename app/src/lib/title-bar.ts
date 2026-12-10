/**
 * The title bar's optional buttons (DESIGN.md §7.2): the user shows or
 * hides each in Settings → Appearance, and each has its place on the bar.
 */
import type { ActionId } from './shortcuts';

export interface TitleBarButton {
  id: ActionId;
  /** `leading` follows Open and Take Screenshot; `trailing` comes before the palette button. */
  side: 'leading' | 'trailing';
}

/** Every optional button, in the order the bar and Settings show them. */
export const TITLE_BAR_BUTTONS: readonly TitleBarButton[] = [
  { id: 'scanQr', side: 'leading' },
  { id: 'recognizeText', side: 'leading' },
  { id: 'pickColor', side: 'leading' },
  { id: 'pin', side: 'leading' },
  { id: 'copyImage', side: 'trailing' },
  { id: 'trash', side: 'trailing' },
  { id: 'compare', side: 'trailing' },
  { id: 'slideshow', side: 'trailing' },
  { id: 'fullscreen', side: 'trailing' },
];

/** Shown until the user changes the choice (owner, 2026-12-10). */
export const DEFAULT_TITLE_BAR: readonly ActionId[] = ['scanQr', 'recognizeText', 'copyImage', 'trash'];

/**
 * The buttons `stored` shows, or the default ones while it is null, among
 * those `offered` here (Recognize Text is missing on Intel Macs and before
 * macOS 14), in the bar's order.
 */
export function shownButtons(
  stored: readonly string[] | null,
  offered: (id: ActionId) => boolean,
): TitleBarButton[] {
  const shown: readonly string[] = stored ?? DEFAULT_TITLE_BAR;
  return TITLE_BAR_BUTTONS.filter((button) => shown.includes(button.id) && offered(button.id));
}

/** What to store after showing or hiding `id`. */
export function withButton(stored: readonly string[] | null, id: ActionId, shown: boolean): string[] {
  const others = (stored ?? DEFAULT_TITLE_BAR).filter((other) => other !== id);
  return shown ? [...others, id] : others;
}
