import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { expectShowing, expectTransform, isZero, message, turnedClockwise, type Linear } from '../app.ts';
import { currentFixtures, ENV, requireEnv } from '../launches.ts';

// Launched with the first image of the fixture folder, with a fresh profile.
const first = basename(currentFixtures().folder[0]!);
const settingsFile = join(requireEnv(ENV.profile), 'config', 'settings.json');
const upright = ({ a, b, c, d }: Linear) => a > 0 && d > 0 && isZero(b) && isZero(c);

/** The saved override for `action`, or undefined before picos saves one. */
function savedShortcut(action: string): unknown {
  if (!existsSync(settingsFile)) return undefined;
  const saved: unknown = JSON.parse(readFileSync(settingsFile, 'utf8'));
  if (!saved || typeof saved !== 'object' || !('shortcuts' in saved)) return undefined;
  const shortcuts = saved.shortcuts;
  return shortcuts && typeof shortcuts === 'object' && action in shortcuts
    ? (shortcuts as Record<string, unknown>)[action]
    : undefined;
}

describe('changing a shortcut', () => {
  it('records a new chord for Rotate Right in Settings', async () => {
    await expectShowing(first);
    await browser.keys([Key.Ctrl, ',']);
    await $('[role="dialog"] [role="tab"][data-value="shortcuts"]').click();
    // The keys button follows its row's label, which names it with the keys it shows.
    const action = await message('action.rotateRight');
    const keys = $(`//*[@role="dialog"]//span[normalize-space()="${action}"]/following-sibling::button[1]`);
    await expect(keys).toHaveText('R');
    await keys.click();
    await expect(keys).toHaveText(await message('settings.shortcuts.recording'));
    await browser.keys('k');
    await expect(keys).toHaveText('K');
    await browser.waitUntil(() => savedShortcut('rotateRight') === 'K', {
      timeoutMsg: `${settingsFile} does not record K for Rotate Right`,
    });
    await browser.keys(Key.Escape);
    await expect($('[role="dialog"]')).not.toBeDisplayed();
  });

  it('turns the image on the new chord and no longer on the old one', async () => {
    await browser.keys('r');
    // Give a stray turn time to show before checking there was none.
    await browser.pause(300);
    await expectTransform(upright, 'still upright after R');
    await browser.keys('k');
    await expectTransform(turnedClockwise, 'turned a quarter clockwise after K');
  });
});
