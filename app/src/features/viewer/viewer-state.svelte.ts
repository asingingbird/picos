import { api, codecHint, errorKind, type CodecHint, type FolderEntry, type OpenedImage } from '../../lib/ipc/api';

/** Why nothing is shown: opening failed, or a folder has no images. */
export type ViewerError =
  | 'unsupportedFormat'
  | 'io'
  | 'denied'
  | 'decode'
  | 'capture'
  | 'noPreview'
  | 'codecMissing'
  | 'internal'
  | 'noImages';

/** Why opening failed; kinds only downloads, OCR, AI upscale, and updates fail with read as `internal`. */
function openError(error: unknown): ViewerError {
  const kind = errorKind(error);
  switch (kind) {
    case 'offline':
    case 'damaged':
    case 'diskFull':
    case 'cancelled':
    case 'ocr':
    case 'upscale':
    case 'update':
      return 'internal';
    default:
      return kind;
  }
}

/** The folder being browsed and the image currently selected in it. */
export class ViewerState {
  entries = $state<FolderEntry[]>([]);
  index = $state(-1);
  current = $state<OpenedImage | null>(null);
  error = $state<ViewerError | null>(null);
  /** What the user can install, when `error` is `codecMissing`. */
  codecHint = $state<CodecHint>('noDecoder');

  /** Increments on every navigation so late results of older ones are dropped. */
  #request = 0;
  /** Metadata requests by path, shared by navigation and prefetching. */
  #opened = new Map<string, Promise<OpenedImage>>();

  get hasPrevious(): boolean {
    return this.index > 0;
  }

  get hasNext(): boolean {
    return this.index >= 0 && this.index < this.entries.length - 1;
  }

  /**
   * Opens what the user handed picos from outside the viewer (a drop, "Open
   * with", the command line): a file, or the first image of a folder.
   */
  async openPath(path: string): Promise<void> {
    const request = ++this.#request;
    let target: string | null;
    try {
      target = await api.resolveOpen(path);
    } catch (error) {
      if (request === this.#request) this.#clear(openError(error));
      return;
    }
    if (request !== this.#request) return;
    if (target === null) this.#clear('noImages');
    else await this.openFile(target);
  }

  /** Opens a file and lists its folder for next and previous. */
  async openFile(path: string): Promise<void> {
    const request = ++this.#request;
    this.#opened.clear();
    // Clear stale entries from a previous folder immediately while `listFolder` is in flight;
    // keep them when reloading a file already listed in the current folder.
    if (!this.entries.some((entry) => entry.path === path)) {
      this.entries = [];
      this.index = -1;
    }
    await this.#show(path, request);
    try {
      const listing = await api.listFolder(path);
      if (request !== this.#request) return;
      this.entries = listing.entries;
      this.index = listing.index ?? -1;
    } catch {
      // The image is shown either way; only folder browsing is unavailable.
      if (request !== this.#request) return;
      this.entries = [];
      this.index = -1;
    }
  }

  /** Lists the folder again, keeping the image on screen; for after picos writes a file into it. */
  async refreshFolder(): Promise<void> {
    const current = this.current;
    if (!current) return;
    const request = this.#request;
    try {
      const listing = await api.listFolder(current.path);
      if (request !== this.#request) return;
      this.entries = listing.entries;
      this.index = listing.index ?? -1;
    } catch {
      // The old listing stays; only the new file is missing from it.
    }
  }

  /** Moves `offset` images through the folder. */
  go(offset: number): Promise<void> {
    return this.goTo(this.index + offset);
  }

  /** Shows the image at `index` in the folder; outside it, or on the current image, nothing happens. */
  async goTo(index: number): Promise<void> {
    const entry = this.entries[index];
    if (!entry || index === this.index) return;
    const request = ++this.#request;
    this.index = index;
    await this.#show(entry.path, request);
  }

  /**
   * Forgets `path` after it was moved to the trash. When it is the image on
   * screen, its successor shows, or its predecessor at the end of the folder.
   */
  async remove(path: string): Promise<void> {
    this.#opened.delete(path);
    const removed = this.entries.findIndex((entry) => entry.path === path);
    const showing = this.current?.path === path;
    if (removed >= 0) {
      this.entries = this.entries.filter((_, index) => index !== removed);
      if (!showing && removed < this.index) this.index -= 1;
    }
    if (!showing) return;
    const next = Math.min(Math.max(removed, 0), this.entries.length - 1);
    this.index = -1;
    if (removed < 0 || next < 0) {
      ++this.#request;
      this.current = null;
      this.error = null;
      return;
    }
    await this.goTo(next);
  }

  /** Metadata for the image `offset` positions away, requested ahead of time. */
  neighbor(offset: number): Promise<OpenedImage> | null {
    const entry = this.entries[this.index + offset];
    return entry ? this.#open(entry.path) : null;
  }

  #open(path: string): Promise<OpenedImage> {
    let opened = this.#opened.get(path);
    if (!opened) {
      opened = api.openImage(path);
      this.#opened.set(path, opened);
      opened.catch(() => this.#opened.delete(path));
    }
    return opened;
  }

  #clear(error: ViewerError): void {
    this.entries = [];
    this.index = -1;
    this.current = null;
    this.error = error;
  }

  async #show(path: string, request: number): Promise<void> {
    try {
      const image = await this.#open(path);
      if (request !== this.#request) return;
      this.current = image;
      this.error = null;
    } catch (error) {
      if (request !== this.#request) return;
      this.current = null;
      this.error = openError(error);
      this.codecHint = codecHint(error);
    }
  }
}
