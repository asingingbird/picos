import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { $, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { ENV, requireEnv } from '../launches.ts';

// Launched without arguments, with a fresh profile.
const settingsFile = join(requireEnv(ENV.profile), 'config', 'settings.json');

/** The saved theme, or null before picos first saves its settings (it writes them atomically). */
function savedTheme(): unknown {
  if (!existsSync(settingsFile)) return null;
  const saved: unknown = JSON.parse(readFileSync(settingsFile, 'utf8'));
  return saved && typeof saved === 'object' && 'theme' in saved ? saved.theme : null;
}

describe('settings', () => {
  it(`open on ${process.platform === 'darwin' ? '⌘' : 'Ctrl'}+,`, async () => {
    await expect($('.empty')).toBeDisplayed();
    await browser.keys([Key.Ctrl, ',']);
    await expect($('[role="dialog"] [role="tablist"]')).toBeDisplayed();
  });

  it('switch to the dark theme and save it', async () => {
    await expect($('html')).not.toHaveAttribute('data-theme', 'dark');
    await $('[role="dialog"] [role="tab"][data-value="appearance"]').click();
    await $('[aria-labelledby="settings-theme"] [role="radio"][data-value="dark"]').click();
    await expect($('html')).toHaveAttribute('data-theme', 'dark');
    // Saving waits for changes to settle (SAVE_DELAY_MS, 300 ms).
    await browser.waitUntil(() => savedTheme() === 'dark', {
      timeoutMsg: `${settingsFile} does not record the dark theme`,
    });
  });
});
