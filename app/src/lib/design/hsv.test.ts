import { describe, expect, it } from 'vitest';

import { hexToHsv, hsvToHex, parseHex } from './hsv';

describe('parseHex', () => {
  it('takes six digits or three, with or without #, in any case', () => {
    expect(parseHex('#3A7BD5')).toBe('#3a7bd5');
    expect(parseHex('3a7bd5')).toBe('#3a7bd5');
    expect(parseHex(' #abc ')).toBe('#aabbcc');
    expect(parseHex('F0a')).toBe('#ff00aa');
  });

  it('refuses anything else', () => {
    for (const text of ['', '#', '#12345', '#1234567', '#ggg000', 'red', '#12 456']) {
      expect(parseHex(text), text).toBeNull();
    }
  });
});

describe('hsv', () => {
  it('turns hues into their colors', () => {
    expect(hsvToHex({ h: 0, s: 1, v: 1 })).toBe('#ff0000');
    expect(hsvToHex({ h: 120, s: 1, v: 1 })).toBe('#00ff00');
    expect(hsvToHex({ h: 240, s: 1, v: 1 })).toBe('#0000ff');
    expect(hsvToHex({ h: 360, s: 1, v: 1 })).toBe('#ff0000');
    expect(hsvToHex({ h: 200, s: 0, v: 0.5 })).toBe('#808080');
  });

  it('gives every color back exactly', () => {
    const steps = Array.from({ length: 18 }, (_, index) => Math.min(index * 15, 255));
    for (const r of steps) {
      for (const g of steps) {
        for (const b of steps) {
          const hex = `#${[r, g, b].map((value) => value.toString(16).padStart(2, '0')).join('')}`;
          expect(hsvToHex(hexToHsv(hex))).toBe(hex);
        }
      }
    }
    expect(hsvToHex(hexToHsv('#3a7bd5'))).toBe('#3a7bd5');
  });

  it('keeps the hue through grays, and the saturation through black', () => {
    const previous = { h: 200, s: 0.5, v: 0.3 };
    expect(hexToHsv('#808080', previous)).toEqual({ h: 200, s: 0, v: 128 / 255 });
    expect(hexToHsv('#000000', previous)).toEqual({ h: 200, s: 0.5, v: 0 });
    expect(hexToHsv('#ff0000', previous)).toEqual({ h: 0, s: 1, v: 1 });
  });
});
