/**
 * What OCR downloads (DESIGN.md §6.8): ONNX Runtime and the PP-OCRv6 models,
 * from the model mirror, once the user agrees. The download sheet and
 * Settings share this state, so a download started in one shows in both.
 */
import { Channel } from '@tauri-apps/api/core';

import type { MessageKey } from '../../lib/i18n/index.svelte';
import { api, errorKind, type CommandErrorKind, type DownloadProgress, type OcrStatus } from '../../lib/ipc/api';

/** What to tell the user when a download or deletion fails with `kind`. */
export function failureMessage(kind: CommandErrorKind): MessageKey {
  switch (kind) {
    case 'offline':
    case 'damaged':
    case 'diskFull':
    case 'denied':
      return `ocr.error.${kind}`;
    default:
      return 'ocr.error.other';
  }
}

class OcrModels {
  /** What is on disk; null until first read. */
  status = $state<OcrStatus | null>(null);
  /** How far the running download is; null while none runs. */
  progress = $state<DownloadProgress | null>(null);
  /** Why the last download or deletion failed, until the next one starts. Not set by a cancel. */
  failure = $state<CommandErrorKind | null>(null);
  deleting = $state(false);
  #running: Promise<boolean> | null = null;

  get installed(): boolean {
    return this.status?.installed ?? false;
  }

  /** Bytes the download still has to fetch. */
  get remaining(): number {
    return this.status ? this.status.total - this.status.bytes : 0;
  }

  async refresh(): Promise<void> {
    this.status = await api.ocrStatus();
  }

  /** Downloads what is missing, or joins the download running; resolves to whether OCR is installed. */
  download(): Promise<boolean> {
    this.#running ??= this.#download().finally(() => (this.#running = null));
    return this.#running;
  }

  async #download(): Promise<boolean> {
    this.failure = null;
    this.progress = { done: this.status?.bytes ?? 0, total: this.status?.total ?? 0 };
    const channel = new Channel<DownloadProgress>();
    channel.onmessage = (progress) => {
      if (this.progress) this.progress = progress;
    };
    let done = true;
    try {
      await api.ocrDownload(channel);
    } catch (error) {
      done = false;
      const kind = errorKind(error);
      if (kind !== 'cancelled') this.failure = kind;
    }
    this.progress = null;
    await this.refresh().catch(() => {});
    return done;
  }

  /** Stops the running download; what it fetched stays for the next one. */
  cancel(): void {
    if (this.progress) void api.ocrCancelDownload();
  }

  async remove(): Promise<void> {
    this.deleting = true;
    this.failure = null;
    try {
      await api.ocrDelete();
    } catch (error) {
      this.failure = errorKind(error);
    } finally {
      this.deleting = false;
      await this.refresh().catch(() => {});
    }
  }
}

export const ocrModels = new OcrModels();
