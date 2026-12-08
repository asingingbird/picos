import { basename } from 'node:path';

import { browser } from '@wdio/globals';

import { expectShowing, expectTransform } from '../app.ts';
import { LARGE_SIDE } from '../fixtures.ts';
import { currentFixtures } from '../launches.ts';

// Launched with a still PNG larger than any window.
const name = basename(currentFixtures().large);

/** Equal but for what the computed transform's serialization rounds off. */
const near = (value: number, expected: number) => Math.abs(value - expected) < 0.5;

/**
 * The scale that fits the PNG in the viewer once the window is at most
 * `width` × `height` (`fitScale`). `setWindowSize` can return before the
 * webview lays out again, as on macOS in CI, while the image still fits the
 * larger window it had.
 */
async function fitOnceResized(width: number, height: number): Promise<number> {
  let canvas = { width: 0, height: 0 };
  await browser.waitUntil(
    async () => {
      canvas = await browser.execute(() => {
        const rect = document.querySelector('.viewer .canvas')?.getBoundingClientRect();
        return { width: rect?.width ?? 0, height: rect?.height ?? 0 };
      });
      return canvas.width > 0 && canvas.width <= width && canvas.height > 0 && canvas.height <= height;
    },
    { timeoutMsg: `the viewer did not shrink to ${width} × ${height}` },
  );
  const dpr = await browser.execute(() => devicePixelRatio);
  return Math.min(canvas.width / LARGE_SIDE, canvas.height / LARGE_SIDE, 1 / dpr);
}

/**
 * Dispatches a wheel event at the middle of the viewer. Synthetic, so Ctrl
 * and ⌘ need no key input from the driver; the viewer's handler reads only
 * the event's fields.
 */
async function wheel(init: WheelEventInit): Promise<void> {
  await browser.execute((fields: WheelEventInit) => {
    const canvas = document.querySelector('.viewer .canvas');
    if (!canvas) throw new Error('no .viewer .canvas');
    const rect = canvas.getBoundingClientRect();
    const center = { clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 };
    canvas.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, ...center, ...fields }));
  }, init);
}

describe('the wheel', () => {
  it('zooms only with Ctrl or ⌘, and otherwise pans', async () => {
    await expectShowing(name);
    // The smallest window picos allows.
    await browser.setWindowSize(500, 360);
    const expected = await fitOnceResized(500, 360);
    const fit = await expectTransform(
      ({ a }) => Math.abs(a / expected - 1) < 0.01,
      `scaled to fit the resized window (${expected.toFixed(4)})`,
    );

    for (let notch = 0; notch < 8; notch++) await wheel({ deltaY: -100, ctrlKey: true });
    const zoomed = await expectTransform(({ a }) => a > fit.a * 4, 'zoomed in by Ctrl + wheel');

    // A plain wheel moves the image the way a scroll moves a page: up, then left.
    await wheel({ deltaY: 100 });
    const up = await expectTransform(
      ({ a, e, f }) => a === zoomed.a && near(e, zoomed.e) && near(f, zoomed.f - 100),
      'panned up 100 px at the same zoom',
    );
    await wheel({ deltaX: 100 });
    await expectTransform(
      ({ a, e, f }) => a === zoomed.a && near(e, up.e - 100) && near(f, up.f),
      'panned left 100 px at the same zoom',
    );

    await wheel({ deltaY: 100, metaKey: true });
    await expectTransform(({ a }) => a < zoomed.a, 'zoomed out by ⌘ + wheel');
  });
});
