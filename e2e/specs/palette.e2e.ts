import { basename } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { expectShowing, expectTransform, message, turnedClockwise } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with the first image of the fixture folder.
const name = basename(currentFixtures().folder[0]!);

describe('the command palette', () => {
  it(`opens on ${process.platform === 'darwin' ? '⌘' : 'Ctrl'}+K`, async () => {
    await expectShowing(name);
    await browser.keys([Key.Ctrl, 'k']);
    await expect($('.palette')).toBeDisplayed();
  });

  it('filters the actions by what is typed', async () => {
    const all = await $$('.palette [role="option"]').length;
    await $('.palette input').setValue(await message('action.rotateRight'));
    await browser.waitUntil(async () => (await $$('.palette [role="option"]').length) < all, {
      timeoutMsg: `typing did not narrow the ${all} items`,
    });
    // The best match is highlighted.
    await expect($('.palette [role="option"][data-value="rotateRight"]')).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('runs the highlighted action on Enter and closes', async () => {
    await browser.keys(Key.Enter);
    await expect($('.palette')).not.toBeExisting();
    await expectTransform(turnedClockwise, 'turned a quarter clockwise');
  });
});
