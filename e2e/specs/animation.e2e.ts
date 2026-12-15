import { basename } from 'node:path';

import { $, browser } from '@wdio/globals';
import { Key } from 'webdriverio';

import { declineUpdateChecks, expectShowing, expectTransform } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with a small still image; next in its folder is a looping
// two-frame GIF (red, then blue, 200 ms each) larger than any window.
const [still, animated] = currentFixtures().animation.map((path) => basename(path)) as [string, string];

describe('an animated GIF larger than the window', () => {
  it('plays', async () => {
    await expectShowing(still);
    await declineUpdateChecks();
    // The smallest window picos allows.
    await browser.setWindowSize(640, 480);
    await browser.keys(Key.ArrowRight);
    await expectShowing(animated);

    // It does not fit: it is drawn with fewer screen pixels than it has.
    const dpr = await browser.execute(() => devicePixelRatio);
    await expectTransform(({ a }) => a > 0 && a * dpr < 1, 'scaled down to fit the window');

    const image = await $('img.image');
    const looks = new Set<string>();
    await browser.waitUntil(
      async () => {
        looks.add(await browser.takeElementScreenshot(image.elementId));
        return looks.size > 1;
      },
      { timeout: 5_000, interval: 100, timeoutMsg: 'img.image looked the same in every screenshot for 5 s' },
    );
  });
});
