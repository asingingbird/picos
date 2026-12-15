/**
 * One use of the watermark tool, from opening it to Apply or Cancel: the settings the edit
 * panel and drags on the image change, the preview of them the viewer shows meanwhile, and where
 * the mark lands, to find it under the pointer (DESIGN.md §6.10, "Watermark"). Previews come from
 * Rust as the adjust tool's do (`api.editPreview`), and so does where the mark lands
 * (`api.watermarkArea`), as only Rust lays out its text.
 */
import type { Area, OpenedImage, Watermark, WatermarkStamp } from '../../lib/ipc/api';
import { LatestLoader, SKIPPED } from '../viewer/latest';
import type { Previewer } from './adjust-tool.svelte';
import {
  defaultSettings,
  problem,
  RANGES,
  settingValue,
  watermarkOp,
  type PickerPosition,
  type Setting,
  type WatermarkOp,
  type WatermarkSettings,
} from './watermark';

/** Where Rust draws the mark of `watermark` on the image, as fractions of it; null when tiled. */
export type Locator = (watermark: Watermark) => Promise<Area | null>;

/** Renders just the watermark mark into a compact transparent PNG stamp for 60 fps dragging. */
export type Stamper = (watermark: Watermark) => Promise<WatermarkStamp>;

export interface ReopenedWatermark {
  /** The settings of the step taken back to open the tool; Cancel puts it back. */
  settings: WatermarkSettings;
  /** What the viewer showed with that step in effect, shown until a preview replaces it. */
  shown: OpenedImage;
}

const SETTINGS = Object.keys(RANGES) as Setting[];

export class WatermarkTool {
  /** The image watermarked: the edit's state before the step the tool reopened, if any. */
  readonly image: OpenedImage;
  /** 1 when the document's last step was taken back to edit it here; Cancel puts it back. */
  readonly reopened: 0 | 1;
  settings = $state<WatermarkSettings>(defaultSettings());
  /** Shown in the viewer instead of `image`; null shows `image` itself. */
  preview = $state<OpenedImage | null>(null);
  /**
   * The single mark's box as Rust lays it out, in fractions of the image; null when tiled, with
   * nothing to draw, or until Rust first answers.
   */
  area = $state<Area | null>(null);
  /** Pre-rendered transparent stamp of the current mark for silky 60 fps dragging. */
  stamp = $state<WatermarkStamp | null>(null);
  /** True while the user is dragging the mark (or waiting for the final post-drag preview to land). */
  dragging = $state(false);
  /** One preview request at a time; one made meanwhile replaces any still waiting. */
  readonly #requests: LatestLoader<WatermarkOp, OpenedImage>;
  /** The same for where the mark lands. */
  readonly #areas: LatestLoader<WatermarkOp, Area | null>;
  /** The same for the transparent drag stamp; only re-fetched when mark/size/opacity changes. */
  readonly #stamps: LatestLoader<WatermarkOp, WatermarkStamp> | null;
  #stampKey = '';
  #stamped = 0;
  /** Increments per change of the settings. */
  #token = 0;
  /** The change whose preview (or lack of one) is showing, so an older one never replaces it. */
  #shown = 0;
  /** The change whose area is known, likewise. */
  #located = 0;
  /** Increments per drag so an earlier `endDrag()` never clears a newer active drag. */
  #dragToken = 0;

  constructor(
    image: OpenedImage,
    previewer: Previewer,
    locator: Locator,
    earlier: ReopenedWatermark | null = null,
    stamper: Stamper | null = null,
  ) {
    this.image = image;
    this.reopened = earlier ? 1 : 0;
    this.settings = earlier ? { ...earlier.settings } : defaultSettings();
    this.preview = earlier?.shown ?? null;
    this.#requests = new LatestLoader<WatermarkOp, OpenedImage>(previewer);
    this.#areas = new LatestLoader<WatermarkOp, Area | null>(locator);
    this.#stamps = stamper ? new LatestLoader<WatermarkOp, WatermarkStamp>(stamper) : null;
    // A new mark shows at once; a reopened one shows as it was until it changes, and can be dragged at once.
    if (earlier) {
      void this.#locate(this.op, this.#token);
      void this.#loadStamp(this.op, this.#token);
    } else {
      void this.#refresh();
    }
  }

  /** What Apply adds, or null while there is nothing to draw. */
  get op(): WatermarkOp | null {
    return watermarkOp(this.settings);
  }

  /** Why Apply is off: no text, or no image chosen. */
  get problem(): 'emptyText' | 'noImage' | null {
    return problem(this.settings);
  }

  /** Changes settings; resolves once the preview of the change shows, or is dropped for a later one. */
  set(change: Partial<WatermarkSettings>): Promise<void> {
    const next: WatermarkSettings = { ...this.settings, ...change };
    for (const setting of SETTINGS) next[setting] = settingValue(setting, next[setting]);
    const keys = Object.keys(next) as (keyof WatermarkSettings)[];
    const same = keys.every((key) =>
      key === 'image' ? next.image?.key === this.settings.image?.key : next[key] === this.settings[key],
    );
    if (same) return Promise.resolve();
    this.settings = next;
    return this.#refresh();
  }

  /** Puts the mark at a spot of the position picker, or tiles it from the image's center, undoing any drag. */
  place(position: PickerPosition): Promise<void> {
    return this.set(position === 'tiled' ? { position, offsetX: 0, offsetY: 0 } : { position });
  }

  /** Updates placement locally during an active pointer drag without hitting Rust on every move. */
  dragTo(change: Partial<WatermarkSettings>): void {
    const next: WatermarkSettings = { ...this.settings, ...change };
    for (const setting of SETTINGS) next[setting] = settingValue(setting, next[setting]);
    this.#dragToken += 1;
    this.dragging = true;
    this.settings = next;
  }

  /** Commits the final dragged position to Rust once and swaps back seamlessly when the preview arrives. */
  async endDrag(): Promise<void> {
    if (!this.dragging) return;
    const token = this.#dragToken;
    await this.#refresh();
    if (token === this.#dragToken) this.dragging = false;
  }

  /**
   * Shows the settings as they are now. While a preview is being made, the newest change waits
   * and older waiting ones are dropped; each preview that arrives is shown unless a later change
   * already showed something.
   */
  async #refresh(): Promise<void> {
    const token = ++this.#token;
    const op = this.op;
    void this.#locate(op, token);
    void this.#loadStamp(op, token);
    if (!op) {
      this.#shown = token;
      this.preview = null;
      return;
    }
    try {
      const preview = await this.#requests.request(op);
      if (preview === SKIPPED || token < this.#shown) return;
      this.#shown = token;
      this.preview = preview;
    } catch {
      // The last preview stays; Apply reports a failure to apply.
    }
  }

  /** Loads the drag stamp when the mark's appearance (mark, size, or opacity) changes. */
  async #loadStamp(op: WatermarkOp | null, token: number): Promise<void> {
    if (!this.#stamps) return;
    if (!op) {
      this.#stampKey = '';
      this.#stamped = token;
      this.stamp = null;
      return;
    }
    const key = JSON.stringify([op.mark, op.size, op.opacity]);
    if (key === this.#stampKey && this.stamp) return;
    this.#stampKey = key;
    try {
      const stamp = await this.#stamps.request(op);
      if (stamp === SKIPPED || token < this.#stamped) return;
      this.#stamped = token;
      this.stamp = stamp;
    } catch {
      // Fall back gracefully if stamp rendering fails.
    }
  }

  /** Learns where the mark of `op`, the change `token`, lands, as previews are learned. */
  async #locate(op: WatermarkOp | null, token: number): Promise<void> {
    try {
      const area = op ? await this.#areas.request(op) : null;
      if (area === SKIPPED || token < this.#located) return;
      this.#located = token;
      this.area = area;
    } catch {
      // The last box stays, as the last preview does.
    }
  }
}
