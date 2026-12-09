/**
 * What AI upscale downloads (DESIGN.md §6.8): each model, with ONNX Runtime
 * when it is not there yet, from the model mirror once the user agrees. The
 * upscale sheet and Settings share this state, so a download started in one
 * shows in both.
 */
import { Channel } from '@tauri-apps/api/core';

import type { MessageKey } from '../../lib/i18n/index.svelte';
import {
  api,
  errorKind,
  type CommandErrorKind,
  type DownloadProgress,
  type UpscaleModel,
  type UpscaleModelStatus,
} from '../../lib/ipc/api';

/** What to tell the user when a download or deletion fails with `kind`. */
export function failureMessage(kind: CommandErrorKind): MessageKey {
  switch (kind) {
    case 'offline':
    case 'damaged':
    case 'diskFull':
    case 'denied':
      return `upscale.error.${kind}`;
    default:
      return 'upscale.error.other';
  }
}

class UpscaleModels {
  /** Each model's state on disk; empty until first read. */
  statuses = $state<UpscaleModelStatus[]>([]);
  /** The model downloading and how far it is; null while none downloads. */
  downloading = $state<{ model: UpscaleModel; progress: DownloadProgress } | null>(null);
  /** Why the last download or deletion of a model failed, until the next one starts. Not set by a cancel. */
  failure = $state<{ model: UpscaleModel; kind: CommandErrorKind } | null>(null);
  /** The model being deleted. */
  deleting = $state<UpscaleModel | null>(null);
  #running: Promise<boolean> | null = null;

  status(model: UpscaleModel): UpscaleModelStatus | undefined {
    return this.statuses.find((status) => status.model === model);
  }

  installed(model: UpscaleModel): boolean {
    return this.status(model)?.installed ?? false;
  }

  /** Bytes a download of `model` still has to fetch, ONNX Runtime included. */
  remaining(model: UpscaleModel): number {
    return this.status(model)?.remaining ?? 0;
  }

  async refresh(): Promise<void> {
    this.statuses = await api.upscaleStatus();
  }

  /**
   * Downloads `model` and what it needs, or joins the download running if it is the same model;
   * resolves to whether the model is installed. One model downloads at a time.
   */
  download(model: UpscaleModel): Promise<boolean> {
    if (this.#running && this.downloading?.model !== model) return Promise.resolve(false);
    this.#running ??= this.#download(model).finally(() => (this.#running = null));
    return this.#running;
  }

  async #download(model: UpscaleModel): Promise<boolean> {
    this.failure = null;
    const status = this.status(model);
    const total = status ? status.remaining : 0;
    this.downloading = { model, progress: { done: 0, total } };
    const channel = new Channel<DownloadProgress>();
    channel.onmessage = (progress) => {
      if (this.downloading) this.downloading = { model, progress };
    };
    let done = true;
    try {
      await api.upscaleDownload(model, channel);
    } catch (error) {
      done = false;
      const kind = errorKind(error);
      if (kind !== 'cancelled') this.failure = { model, kind };
    }
    this.downloading = null;
    await this.refresh().catch(() => {});
    return done;
  }

  /** Stops the running download; what it fetched stays for the next one. */
  cancel(): void {
    if (this.downloading) void api.upscaleCancelDownload();
  }

  async remove(model: UpscaleModel): Promise<void> {
    this.deleting = model;
    this.failure = null;
    try {
      await api.upscaleDelete(model);
    } catch (error) {
      this.failure = { model, kind: errorKind(error) };
    } finally {
      this.deleting = null;
      await this.refresh().catch(() => {});
    }
  }
}

export const upscaleModels = new UpscaleModels();
