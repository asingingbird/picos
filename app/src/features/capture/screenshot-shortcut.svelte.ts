/**
 * The system-wide screenshot shortcut (DESIGN.md §6.5): Take Screenshot's chord, registered by Rust (`hotkey.rs`)
 * while the Settings switch is on, and what became of it, which Settings → General tells.
 */
import { api, type ScreenshotShortcutStatus } from '../../lib/ipc/api';

class ScreenshotShortcut {
  /** What became of the chord set last; null until Rust first answers. */
  status = $state<ScreenshotShortcutStatus | null>(null);
  /** Requests go one at a time, so an older one never lands last. */
  #sent: Promise<void> = Promise.resolve();

  /** Registers `chord` system-wide in place of the one before; null for none. */
  set(chord: string | null): void {
    this.#sent = this.#sent
      .then(() => api.setScreenshotShortcut(chord))
      .then((status) => void (this.status = status))
      .catch((error: unknown) => console.error('picos: could not set the screenshot shortcut', error));
  }
}

export const screenshotShortcut = new ScreenshotShortcut();
