import { basename } from 'node:path';

import { browser } from '@wdio/globals';
import { Key } from 'webdriverio';

import { declineUpdateChecks, expectCenterColor, expectShowing, expectTransform, isBlue, isRed } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with an untagged red PNG. Next in its folder come a red PNG
// larger than any window and a small red WebP, both tagged with a profile
// that swaps red and blue, so they look blue only where it is applied.
const [plain, large, webp] = currentFixtures().colorProfile.map((path) => basename(path)) as [
  string,
  string,
  string,
];

describe('embedded color profiles', () => {
  it('leave an untagged image as it is', async () => {
    await expectShowing(plain);
    // The first-run question would cover the image in a small window.
    await declineUpdateChecks();
    await expectCenterColor(isRed, 'red');
  });

  it('are kept in the display rendition Rust encodes', async () => {
    // The smallest window picos allows.
    await browser.setWindowSize(500, 360);
    await browser.keys(Key.ArrowRight);
    await expectShowing(large);
    // It does not fit, so it is shown through a rendition, not the file.
    const dpr = await browser.execute(() => devicePixelRatio);
    await expectTransform(({ a }) => a > 0 && a * dpr < 1, 'scaled down to fit the window');
    await expectCenterColor(isBlue, 'blue');
  });

  it('apply to a WebP, decoded in Rust where WebKitGTK would ignore it', async () => {
    await browser.keys(Key.ArrowRight);
    await expectShowing(webp);
    await expectCenterColor(isBlue, 'blue');
  });
});
