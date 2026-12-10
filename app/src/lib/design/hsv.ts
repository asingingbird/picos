/**
 * The color picker's math (DESIGN.md §7.4): the `#rrggbb` sRGB colors picos
 * stores, and the hue, saturation, and value (brightness) the picker edits
 * them in.
 */

/** Hue in degrees, from 0 up to 360; saturation and value from 0 to 1. */
export interface Hsv {
  h: number;
  s: number;
  v: number;
}

/** Whether `text` is a `#rrggbb` color, as every color picos stores is. */
export function isHex(text: string): boolean {
  return /^#[0-9a-f]{6}$/i.test(text);
}

/**
 * A color typed or pasted as hex, with or without `#`, in six digits or in
 * the three of CSS shorthand, as lowercase `#rrggbb`; null when it is neither.
 */
export function parseHex(text: string): string | null {
  const digits = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(text.trim())?.[1]?.toLowerCase();
  if (!digits) return null;
  return `#${digits.length === 3 ? [...digits].map((digit) => digit + digit).join('') : digits}`;
}

export function hsvToHex({ h, s, v }: Hsv): string {
  const channel = (n: number) => {
    const k = (n + h / 60) % 6;
    const value = v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    return Math.round(value * 255)
      .toString(16)
      .padStart(2, '0');
  };
  return `#${channel(5)}${channel(3)}${channel(1)}`;
}

/**
 * `hex` as hue, saturation, and value. A gray has no hue, and black no
 * saturation either; those keep `previous`'s, so the picker's controls do
 * not jump when the color passes through them.
 */
export function hexToHsv(hex: string, previous?: Hsv): Hsv {
  const channel = (offset: number) => parseInt(hex.slice(offset, offset + 2), 16) / 255;
  const [r, g, b] = [channel(1), channel(3), channel(5)] as const;
  const max = Math.max(r, g, b);
  const range = max - Math.min(r, g, b);
  if (max === 0) return { h: previous?.h ?? 0, s: previous?.s ?? 0, v: 0 };
  if (range === 0) return { h: previous?.h ?? 0, s: 0, v: max };
  const sector = max === r ? (g - b) / range : max === g ? (b - r) / range + 2 : (r - g) / range + 4;
  return { h: (sector * 60 + 360) % 360, s: range / max, v: max };
}
