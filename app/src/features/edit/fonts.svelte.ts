/**
 * Cached list of Inter + readable installed system font families for text
 * annotations and text watermarks (`api.listFonts`).
 */
import { api } from '../../lib/ipc/api';

class FontCatalog {
  families = $state<string[]>(['Inter']);
  #loaded = false;
  #pending: Promise<void> | null = null;

  ensure(): void {
    if (this.#loaded || this.#pending) return;
    this.#pending = api
      .listFonts()
      .then((list) => {
        if (list.length > 0) this.families = list;
        this.#loaded = true;
      })
      .catch(() => {
        // Keep bundled Inter if the backend is unavailable.
      })
      .finally(() => {
        this.#pending = null;
      });
  }
}

export const fontCatalog = new FontCatalog();
