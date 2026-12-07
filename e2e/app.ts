// What the specs read from picos's window.

import { $, browser, expect } from '@wdio/globals';

import { en, type MessageKey } from '../app/src/lib/i18n/en.ts';
import { format, type Params } from '../app/src/lib/i18n/format.ts';
import { zhCN } from '../app/src/lib/i18n/zh-CN.ts';

/** The message for `key` in the language picos chose for the system. */
export async function message(key: MessageKey, params?: Params): Promise<string> {
  const lang = await browser.execute(() => document.documentElement.lang);
  const template = (lang === 'zh-CN' ? zhCN : en)[key];
  return params ? format(template, params) : template;
}

/** What `img.image` holds once the webview has decoded it. */
interface LoadedImage {
  alt: string;
  naturalWidth: number;
}

/** The main image, once the webview has decoded it. */
async function loadedImage(): Promise<LoadedImage | null> {
  return browser.execute(() => {
    const image = document.querySelector<HTMLImageElement>('img.image');
    if (!image?.complete) return null;
    return { alt: image.alt, naturalWidth: image.naturalWidth };
  });
}

/** Waits until picos shows `name` in the title bar and its image has loaded. */
export async function expectShowing(name: string): Promise<void> {
  await expect($('.titlebar .name')).toHaveText(name);
  let last: LoadedImage | null = null;
  await browser.waitUntil(
    async () => {
      last = await loadedImage();
      return last?.alt === name && last.naturalWidth > 0;
    },
    { timeoutMsg: `img.image did not load ${name}; last seen ${JSON.stringify(last)}` },
  );
}

/** The linear part of `img.image`'s computed transform: x' = a·x + c·y, y' = b·x + d·y. */
export interface Linear {
  a: number;
  b: number;
  c: number;
  d: number;
}

/**
 * Waits until the linear part of `img.image`'s computed transform satisfies
 * `accept` (the view may still be animating), and returns it.
 */
export async function expectTransform(accept: (linear: Linear) => boolean, what: string): Promise<Linear> {
  let raw = '';
  return browser.waitUntil(
    async () => {
      raw = await browser.execute(() => {
        const image = document.querySelector('img.image');
        return image ? getComputedStyle(image).transform : '';
      });
      // A 2D transform computes to `matrix(a, b, c, d, e, f)`.
      const values = /^matrix\(([^)]*)\)$/.exec(raw)?.[1]?.split(',').map(Number);
      const linear = values && { a: values[0]!, b: values[1]!, c: values[2]!, d: values[3]! };
      return linear && accept(linear) ? linear : false;
    },
    { timeoutMsg: `img.image is not ${what}; its transform is "${raw}"` },
  );
}

/** Whether `value` is zero but for rounding. */
export const isZero = (value: number) => Math.abs(value) < 1e-6;

/** A quarter turn clockwise on screen, where y points down: x' = -s·y, y' = s·x. */
export const turnedClockwise = ({ a, b, c, d }: Linear) => isZero(a) && isZero(d) && b > 0 && c < 0;
