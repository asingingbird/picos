import { existsSync } from 'node:fs';
import { basename } from 'node:path';

import { $, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { expectShowing, message } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with the first of two images the fixtures wrote for this spec
// alone; only that throwaway file is ever trashed.
const [throwaway, kept] = currentFixtures().trash as [string, string];

const windows = process.platform === 'win32';
const trashKey = process.platform === 'darwin' ? [Key.Command, Key.Backspace] : Key.Delete;
/** The confirmation dialog; queried inside the tests, once the browser exists. */
const confirmation = () => $('[role="alertdialog"]');

describe('moving to the trash', () => {
  it('asks first, and Escape keeps the file', async () => {
    const name = basename(throwaway);
    await expectShowing(name);
    await browser.keys(trashKey);
    await expect(confirmation()).toBeDisplayed();
    await expect(confirmation().$('[role="heading"]')).toHaveText(
      await message(windows ? 'trash.confirmTitleWindows' : 'trash.confirmTitle', { name }),
    );
    await browser.keys(Key.Escape);
    await expect(confirmation()).not.toBeDisplayed();
    expect(existsSync(throwaway)).toBe(true);
    await expectShowing(name);
  });

  it('removes the file once confirmed and shows the next image', async function (this: Mocha.Context) {
    const name = basename(throwaway);
    const trashed = await message(windows ? 'toast.trashedWindows' : 'toast.trashed', { name });
    const failed = await message('toast.trashFailed');

    await browser.keys(trashKey);
    await expect(confirmation()).toBeDisplayed();
    // The confirm button starts focused, so Return confirms.
    await expect(confirmation().$('[data-confirm]')).toBeFocused();
    await browser.keys(Key.Enter);
    const toast = $('[role="status"] .toast span');
    await expect(toast).toHaveText(expect.oneOf(trashed, failed));
    if (process.platform === 'linux' && (await toast.getText()) === failed) {
      // A Linux runner may have no trash the app can use; that is reported, not hidden.
      this.skip();
    }
    await expect(toast).toHaveText(trashed);
    expect(existsSync(throwaway)).toBe(false);
    await expectShowing(basename(kept));
  });
});
