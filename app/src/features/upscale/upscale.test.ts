import { describe, expect, it } from 'vitest';

import { upscaledPath, upscaledSize } from './upscale';

describe('upscaledSize', () => {
  it('enlarges both sides', () => {
    expect(upscaledSize({ width: 1224, height: 816 }, 4)).toEqual({ width: 4896, height: 3264 });
    expect(upscaledSize({ width: 1, height: 1 }, 2)).toEqual({ width: 2, height: 2 });
    expect(upscaledSize({ width: 1000, height: 750 }, 8)).toEqual({ width: 8000, height: 6000 });
  });

  it('refuses a side past 65,535 pixels', () => {
    expect(upscaledSize({ width: 16_384, height: 10 }, 4)).toBeNull();
    expect(upscaledSize({ width: 16_383, height: 10 }, 4)).toEqual({ width: 65_532, height: 40 });
    expect(upscaledSize({ width: 10, height: 32_768 }, 2)).toBeNull();
    expect(upscaledSize({ width: 8192, height: 10 }, 8)).toBeNull();
    expect(upscaledSize({ width: 8191, height: 10 }, 8)).toEqual({ width: 65_528, height: 80 });
  });

  it('refuses more than 2^28 pixels', () => {
    expect(upscaledSize({ width: 4097, height: 4096 }, 4)).toBeNull();
    expect(upscaledSize({ width: 4096, height: 4096 }, 4)).toEqual({ width: 16_384, height: 16_384 });
    // 2× of the same image fits.
    expect(upscaledSize({ width: 4097, height: 4096 }, 2)).toEqual({ width: 8194, height: 8192 });
    // 8× takes sources of a quarter the pixels 4× takes.
    expect(upscaledSize({ width: 2049, height: 2048 }, 8)).toBeNull();
    expect(upscaledSize({ width: 2048, height: 2048 }, 8)).toEqual({ width: 16_384, height: 16_384 });
  });
});

describe('upscaledPath', () => {
  it('puts the scale before a PNG extension, beside the original', () => {
    expect(upscaledPath('C:\\Photos\\cat.jpg', 4)).toBe('C:\\Photos\\cat-4x.png');
    expect(upscaledPath('C:\\Photos\\cat.jpg', 8)).toBe('C:\\Photos\\cat-8x.png');
    expect(upscaledPath('/home/me/cat.jpeg', 2)).toBe('/home/me/cat-2x.png');
    expect(upscaledPath('/home/me/archive.tar.png', 4)).toBe('/home/me/archive.tar-4x.png');
    expect(upscaledPath('/home/me/.hidden', 4)).toBe('/home/me/.hidden-4x.png');
  });
});
