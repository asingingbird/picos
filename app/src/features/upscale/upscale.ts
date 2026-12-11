/**
 * Sizes and names for AI upscale (DESIGN.md §6.8): the size a scale makes,
 * refused past the limits Resize refuses, and the file it is saved as.
 */
import type { UpscaleModel, UpscaleScale } from '../../lib/ipc/api';
import type { Size } from '../edit/crop';
import { suggestedPath } from '../edit/export';
import { MAX_PIXELS, MAX_SIDE } from '../edit/resize';

export const UPSCALE_MODELS: readonly UpscaleModel[] = ['fast', 'quality'];
export const UPSCALE_SCALES: readonly UpscaleScale[] = [2, 4, 8];

/** `source` enlarged `scale` times, or null when Rust would refuse that size (as Resize refuses it). */
export function upscaledSize(source: Size, scale: UpscaleScale): Size | null {
  const size = { width: source.width * scale, height: source.height * scale };
  const fits = size.width <= MAX_SIDE && size.height <= MAX_SIDE && size.width * size.height <= MAX_PIXELS;
  return fits ? size : null;
}

/** Where the result is offered to go: `<name>-4x.png` beside the file at `path`. */
export function upscaledPath(path: string, scale: UpscaleScale): string {
  return suggestedPath(path, 'png', (stem) => `${stem}-${scale}x`);
}
