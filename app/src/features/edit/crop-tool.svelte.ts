/**
 * One use of the crop tool, from opening it to Apply or Cancel. The stage
 * draws and drags `rect`; the edit panel sets the preset and straightening.
 */
import type { Area, OpenedImage } from '../../lib/ipc/api';
import {
  fitAspect,
  NO_CROP_STEPS,
  presetAspect,
  straightenedSize,
  type CropSteps,
  type PresetId,
  type Rect,
  type Size,
} from './crop';

export class CropTool {
  /** The image being cropped: the edit's state before the crop tool's last steps. */
  readonly image: OpenedImage;
  /**
   * How many crop tool steps were taken back to open it on what they
   * started from; Cancel puts them back.
   */
  readonly reopened: number;
  /** Straightening, in tenths of a degree clockwise. */
  tenths = $state(0);
  preset = $state<PresetId>('free');
  /** Stands the preset's ratio up. */
  portrait = $state(false);
  /** The part to keep, in pixels of the image. */
  rect = $state<Rect>({ x: 0, y: 0, width: 0, height: 0 });

  /** Opens on `image`, starting from `earlier`: the crop tool's steps taken back to show it. */
  constructor(image: OpenedImage, earlier: CropSteps = NO_CROP_STEPS) {
    this.image = image;
    this.reopened = earlier.count;
    this.reset();
    this.tenths = earlier.tenths;
    const crop = earlier.crop;
    if (crop) {
      // The crop was in pixels of the straightened image, which has these proportions.
      const limit = straightenedSize(this.size, earlier.tenths);
      const [across, down] = [this.size.width / limit.width, this.size.height / limit.height];
      this.rect = { x: crop.x * across, y: crop.y * down, width: crop.width * across, height: crop.height * down };
    }
  }

  get size(): Size {
    return { width: this.image.info.width, height: this.image.info.height };
  }

  /** The width and height the crop is held to, or null for a free crop. */
  get aspect(): [number, number] | null {
    return presetAspect(this.preset, this.size, this.portrait);
  }

  /** `aspect` as width ÷ height. */
  get ratio(): number | null {
    const aspect = this.aspect;
    return aspect ? aspect[0] / aspect[1] : null;
  }

  /** The size the crop comes out at: `picos_core::edit::Area::crop` on the straightened size. */
  get outputSize(): Size {
    const limit = straightenedSize(this.size, this.tenths);
    const area = this.area;
    const span = (start: number, length: number, limit: number) => {
      const first = clamp(Math.round(start * limit), 0, limit - 1);
      return clamp(Math.round((start + length) * limit), first + 1, limit) - first;
    };
    let width = span(area.x, area.width, limit.width);
    let height = span(area.y, area.height, limit.height);
    const aspect = this.aspect;
    if (aspect) {
      const tall = Math.max(1, Math.round((width * aspect[1]) / aspect[0]));
      if (tall <= limit.height) height = tall;
      else {
        height = limit.height;
        width = clamp(Math.round((limit.height * aspect[0]) / aspect[1]), 1, limit.width);
      }
    }
    return { width, height };
  }

  /** Whether Apply would change the image. */
  get changed(): boolean {
    const { width, height } = this.size;
    const { x, y, width: w, height: h } = this.rect;
    const whole = Math.round(x) === 0 && Math.round(y) === 0 && Math.round(w) === width && Math.round(h) === height;
    return this.tenths !== 0 || !whole;
  }

  /** `rect` as fractions of the image, for `api.editCrop`. */
  get area(): Area {
    const { width, height } = this.size;
    return {
      x: this.rect.x / width,
      y: this.rect.y / height,
      width: this.rect.width / width,
      height: this.rect.height / height,
    };
  }

  /** Holds the crop to `preset`, as large as fits and centered. */
  choose(preset: PresetId): void {
    this.preset = preset;
    this.#fit();
  }

  setPortrait(portrait: boolean): void {
    this.portrait = portrait;
    this.#fit();
  }

  /** Back to the whole image, upright and free. */
  reset(): void {
    const { width, height } = this.size;
    this.tenths = 0;
    this.preset = 'free';
    this.portrait = height > width;
    this.rect = { x: 0, y: 0, width, height };
  }

  #fit(): void {
    const ratio = this.ratio;
    if (ratio !== null) this.rect = fitAspect(this.size, ratio);
  }
}

const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high);