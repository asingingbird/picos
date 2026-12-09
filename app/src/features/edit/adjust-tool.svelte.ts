/**
 * One use of the adjust tool, from opening it to Apply or Cancel: the
 * settings the edit panel changes, and the preview of them the viewer
 * shows meanwhile (DESIGN.md §6.10).
 */
import type { Adjustments, EditOp, OpenedImage } from '../../lib/ipc/api';
import { LatestLoader, SKIPPED } from '../viewer/latest';
import { adjustOp, NO_ADJUSTMENTS, SETTINGS, settingValue, type Setting } from './adjust';

/** Makes the preview of `op` on the image being adjusted (`api.editPreview`). */
export type Previewer = (op: EditOp) => Promise<OpenedImage>;

export interface ReopenedAdjustment {
  /** The settings of the step taken back to open the tool; Cancel puts it back. */
  settings: Adjustments;
  /** What the viewer showed with that step in effect, shown until a preview replaces it. */
  shown: OpenedImage;
}

export class AdjustTool {
  /** The image adjusted: the edit's state before the step the tool reopened, if any. */
  readonly image: OpenedImage;
  /** 1 when the document's last step was taken back to edit it here; Cancel puts it back. */
  readonly reopened: 0 | 1;
  settings = $state<Adjustments>({ ...NO_ADJUSTMENTS });
  /** Shown in the viewer instead of `image`; null shows `image` itself. */
  preview = $state<OpenedImage | null>(null);
  readonly #initial: Adjustments;
  /** One preview request at a time; one made meanwhile replaces any still waiting. */
  readonly #requests: LatestLoader<EditOp, OpenedImage>;
  /** Increments per change of the settings. */
  #token = 0;
  /** The change whose preview (or lack of one) is showing, so an older one never replaces it. */
  #shown = 0;

  constructor(image: OpenedImage, previewer: Previewer, earlier: ReopenedAdjustment | null = null) {
    this.image = image;
    this.reopened = earlier ? 1 : 0;
    this.settings = { ...(earlier?.settings ?? NO_ADJUSTMENTS) };
    this.#initial = { ...this.settings };
    this.preview = earlier?.shown ?? null;
    this.#requests = new LatestLoader(previewer);
  }

  /** What Apply adds, or null when every setting is 0. */
  get op(): EditOp | null {
    return adjustOp(this.settings);
  }

  /** Whether Apply changes the document; a reopened step was taken back, so it always does. */
  get changed(): boolean {
    return this.reopened === 1 || SETTINGS.some((setting) => this.settings[setting] !== this.#initial[setting]);
  }

  /** Changes `setting`; resolves once the preview of the change shows, or is dropped for a later one. */
  set(setting: Setting, value: number): Promise<void> {
    const next = settingValue(setting, value);
    if (next === this.settings[setting]) return Promise.resolve();
    this.settings[setting] = next;
    return this.#refresh();
  }

  /** Puts `setting` back at 0. */
  reset(setting: Setting): Promise<void> {
    return this.set(setting, 0);
  }

  resetAll(): Promise<void> {
    if (this.op === null) return Promise.resolve();
    this.settings = { ...NO_ADJUSTMENTS };
    return this.#refresh();
  }

  /**
   * Shows the settings as they are now. While a preview is being made, the
   * newest change waits and older waiting ones are dropped; each preview
   * that arrives is shown unless a later change already showed something.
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
