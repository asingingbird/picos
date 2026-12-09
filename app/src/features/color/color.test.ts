import { describe, expect, it } from 'vitest';

import { paletteText, sharePercent, swatchColor } from './color';

describe('color formatting', () => {
  it('copies a palette as one hex color per line, in its order', () => {
    const swatches = [
      { rgb: [250, 250, 250], hex: '#FAFAFA', share: 0.4 },
      { rgb: [30, 30, 200], hex: '#1E1EC8', share: 0.3 },
    ];
    expect(paletteText(swatches)).toBe('#FAFAFA\n#1E1EC8');
    expect(paletteText([])).toBe('');
  });

  it('names a swatch’s share in whole percent, never 0', () => {
    expect(sharePercent(1)).toBe('100');
    expect(sharePercent(0.125)).toBe('13');
    expect(sharePercent(0.004)).toBe('<1');
  });

  it('draws a swatch with its alpha', () => {
    expect(swatchColor([30, 144, 255, 255])).toBe('rgb(30 144 255 / 1)');
    expect(swatchColor([30, 144, 255])).toBe('rgb(30 144 255 / 1)');
    expect(swatchColor([255, 0, 0, 0])).toBe('rgb(255 0 0 / 0)');
  });
});
