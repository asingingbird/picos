// What the specs read from picos's window.

import { $, browser, expect } from '@wdio/globals';

import { en, type MessageKey } from '../app/src/lib/i18n/en.ts';
import { format, type Params } from '../app/src/lib/i18n/format.ts';
import { zhCN } from '../app/src/lib/i18n/zh-CN.ts';
import type { Rgb } from './fixtures.ts';
import { readPng } from './png.ts';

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
  try {
    await browser.waitUntil(async () => {
      last = await loadedImage();
      return last?.alt === name && last.naturalWidth > 0;
    });
  } catch (error) {
    // A timeout message is built before the wait, so the last state is added here.
    throw new Error(`img.image did not load ${name}; last seen ${JSON.stringify(last)}`, { cause: error });
  }
}

/** The linear part of `img.image`'s computed transform: x' = a·x + c·y, y' = b·x + d·y. */
export interface Linear {
  a: number;
  b: number;
  c: number;
  d: number;
}

/** The whole 2D transform: the linear part, then a move by (e, f) CSS pixels. */
export interface Transform extends Linear {
  e: number;
  f: number;
}

/**
 * Waits until `img.image`'s computed transform satisfies `accept` (the
 * view may still be animating), and returns it.
 */
export async function expectTransform(accept: (transform: Transform) => boolean, what: string): Promise<Transform> {
  let raw = '';
  try {
    return await browser.waitUntil(async () => {
      raw = await browser.execute(() => {
        const image = document.querySelector('img.image');
        return image ? getComputedStyle(image).transform : '';
      });
      // A 2D transform computes to `matrix(a, b, c, d, e, f)`.
      const values = /^matrix\(([^)]*)\)$/.exec(raw)?.[1]?.split(',').map(Number);
      const [a, b, c, d, e, f] = values ?? [];
      const transform =
        values?.length === 6 ? { a: a!, b: b!, c: c!, d: d!, e: e!, f: f! } : undefined;
      return transform && accept(transform) ? transform : false;
    });
  } catch (error) {
    throw new Error(`img.image is not ${what}; its transform is "${raw}"`, { cause: error });
  }
}

/** Whether `value` is zero but for rounding. */
export const isZero = (value: number) => Math.abs(value) < 1e-6;

/** A quarter turn clockwise on screen, where y points down: x' = -s·y, y' = s·x. */
export const turnedClockwise = ({ a, b, c, d }: Linear) => isZero(a) && isZero(d) && b > 0 && c < 0;

/** Where the viewer's image shows, in CSS pixels of the viewport, or what hides it there. */
type CenterPoint = { x: number; y: number; viewportWidth: number } | { hidden: string };

/**
 * Waits until the color on screen at the center of `img.image`'s visible
 * part satisfies `accept`, and returns that color. The point must show the
 * image itself, with nothing on top of it.
 */
export async function expectCenterColor(accept: (color: Rgb) => boolean, what: string): Promise<Rgb> {
  let last = 'nothing';
  try {
    return await browser.waitUntil(async () => {
      const point = await browser.execute((): CenterPoint => {
        const image = document.querySelector('img.image');
        if (!image) return { hidden: 'no img.image' };
        const rect = image.getBoundingClientRect();
        const x = (Math.max(rect.left, 0) + Math.min(rect.right, innerWidth)) / 2;
        const y = (Math.max(rect.top, 0) + Math.min(rect.bottom, innerHeight)) / 2;
        // The image takes no pointer events, so its own container is what a clear point hits.
        const hit = document.elementFromPoint(x, y);
        if (hit !== image.parentElement) return { hidden: `covered by ${hit?.outerHTML.slice(0, 80)}` };
        return { x, y, viewportWidth: innerWidth };
      });
      if ('hidden' in point) {
        last = point.hidden;
        return false;
      }
      // Drivers differ in what an element screenshot holds; the viewport's is the same everywhere.
      const shot = readPng(Buffer.from(await browser.takeScreenshot(), 'base64'));
      const scale = shot.width / point.viewportWidth;
      const at = (Math.floor(point.y * scale) * shot.width + Math.floor(point.x * scale)) * shot.channels;
      const color: Rgb = [shot.data[at]!, shot.data[at + 1]!, shot.data[at + 2]!];
      last = JSON.stringify(color);
      return accept(color) ? color : false;
    });
  } catch (error) {
    throw new Error(`img.image is not ${what} on screen; last seen: ${last}`, { cause: error });
  }
}

/** Answers the first-run update question with "Don't Check", so the prompt hides nothing and no request goes out. */
export async function declineUpdateChecks(): Promise<void> {
  const decline = $(`button=${await message('update.prompt.no')}`);
  await decline.waitForClickable();
  await decline.click();
  await decline.waitForExist({ reverse: true });
}

/** Pure red and blue, give or take what JPEG and color conversion round off. */
export const isRed = ([r, g, b]: Rgb) => r > 200 && g < 60 && b < 60;
export const isBlue = ([r, g, b]: Rgb) => b > 200 && r < 60 && g < 60;
