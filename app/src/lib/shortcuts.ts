import { isMac } from './platform';

/** Whether the platform's primary modifier (⌘ on macOS, Ctrl elsewhere) is held. */
export function hasMod(event: KeyboardEvent | MouseEvent | WheelEvent): boolean {
  return isMac ? event.metaKey : event.ctrlKey;
}

/** A shortcut label in the platform's convention, e.g. `⌘O` or `Ctrl+O`. */
export function modLabel(key: string): string {
  return isMac ? `⌘${key}` : `Ctrl+${key}`;
}
