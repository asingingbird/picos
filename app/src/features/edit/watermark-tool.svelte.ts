/**
 * One use of the watermark tool, from opening it to Apply or Cancel: the settings the edit
 * panel changes, and the preview of them the viewer shows meanwhile (DESIGN.md §6.10,
 * "Watermark"). Previews come from Rust as the adjust tool's do (`api.editPreview`).
 */
import type { EditOp, OpenedImage } from '../../lib/ipc/api';
import { LatestLoader, SKIPPED } from '../viewer/latest';
import type { Previewer } from './adjust-tool.svelte';
import { defaultSettings, problem, RANGES, settingValue, watermarkOp, type Setting, type WatermarkSettings } from './watermark';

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
  /** One preview request at a time; one made meanwhile replaces any still waiting. */
  readonly #requests: LatestLoader<EditOp, OpenedImage>;
  /** Increments per change of the settings. */
  #token = 0;
  /** The change whose preview (or lack of one) is showing, so an older one never replaces it. */
  #shown = 0;

  constructor(image: OpenedImage, previewer: Previewer, earlier: ReopenedWatermark | null = null) {
    this.image = image;
    this.reopened = earlier ? 1 : 0;
    this.settings = earlier ? { ...earlier.settings } : defaultSettings();
    this.preview = earlier?.shown ?? null;
    this.#requests = new LatestLoader(previewer);
    // A new mark shows at once; a reopened one shows as it was until it changes.
    if (!earlier) void this.#refresh();
  }

  /** What Apply adds, or null while there is nothing to draw. */
  get op(): EditOp | null {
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

  /**
   * Shows the settings as they are now. While a preview is being made, the newest change waits
   * and older waiting ones are dropped; each preview that arrives is shown unless a later change
   * already showed something.
   */
  async #refresh(): Promise<void> {
    const token = ++this.#token;
    const op = this.op;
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
}
