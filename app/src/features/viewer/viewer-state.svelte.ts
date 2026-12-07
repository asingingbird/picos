import {
  api,
  errorKind,
  type CommandErrorKind,
  type FolderEntry,
  type OpenedImage,
} from '../../lib/ipc/api';

/** The folder being browsed and the image currently selected in it. */
export class ViewerState {
  entries = $state<FolderEntry[]>([]);
  index = $state(-1);
  current = $state<OpenedImage | null>(null);
  error = $state<CommandErrorKind | null>(null);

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

  /** Opens a file and lists its folder for next and previous. */
  async openFile(path: string): Promise<void> {
    const request = ++this.#request;
    this.#opened.clear();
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

  /** Moves `offset` images through the folder. */
  async go(offset: number): Promise<void> {
    const index = this.index + offset;
    const entry = this.entries[index];
    if (!entry) return;
    const request = ++this.#request;
    this.index = index;
    await this.#show(entry.path, request);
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

  async #show(path: string, request: number): Promise<void> {
    try {
      const image = await this.#open(path);
      if (request !== this.#request) return;
      this.current = image;
      this.error = null;
    } catch (error) {
      if (request !== this.#request) return;
      this.current = null;
      this.error = errorKind(error);
    }
  }
}
