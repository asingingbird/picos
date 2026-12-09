/**
 * What the color card and the palette sheet show and copy (DESIGN.md
 * §6.10, "Eyedropper and palette"). Rust converts and names the colors
 * (`picos_core::color`); these put them on screen and on the clipboard.
 */
import type { PaletteSwatch } from '../../lib/ipc/api';

/** A CSS color for a swatch of 8-bit `rgba`, alpha included. */
export function swatchColor([red, green, blue, alpha = 255]: readonly number[]): string {
  return `rgb(${red} ${green} ${blue} / ${alpha / 255})`;
}

/** Copy All's text: one `#RRGGBB` per line, most-covering first, as the sheet lists them. */
export function paletteText(swatches: readonly Pick<PaletteSwatch, 'hex'>[]): string {
  return swatches.map((swatch) => swatch.hex).join('\n');
}

/** A swatch's share of the image in whole percent; `<1` for a sliver, never 0. */
export function sharePercent(share: number): string {
  const percent = Math.round(share * 100);
  return percent < 1 ? '<1' : String(percent);
}
