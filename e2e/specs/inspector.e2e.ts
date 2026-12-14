import { basename } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { expectShowing, message } from '../app.ts';
import { CAMERA } from '../fixtures.ts';
import { currentFixtures } from '../launches.ts';

// Launched with a JPEG whose EXIF holds CAMERA.
const name = basename(currentFixtures().camera);

/** The info panel's rows and exposure telemetry chips: each label with its value. */
async function rows(): Promise<Record<string, string>> {
  return browser.execute(() =>
    Object.fromEntries([
      ...[...document.querySelectorAll('aside.inspector .row')].map((row) => [
        row.querySelector('dt')?.textContent?.trim() ?? '',
        row.querySelector('dd')?.textContent?.trim() ?? '',
      ]),
      ...[...document.querySelectorAll('aside.inspector .chip')].map((chip) => [
        chip.querySelector('.chip-label')?.textContent?.trim() ?? '',
        chip.querySelector('.chip-value')?.textContent?.trim() ?? '',
      ]),
    ]),
  );
}

describe('the info panel', () => {
  it('opens on I and shows the camera and the exposure', async () => {
    await expectShowing(name);
    await expect($('aside.inspector')).not.toBeExisting();
    await browser.keys('i');
    await expect($('aside.inspector')).toBeDisplayed();

    const [exposureTime, fNumber] = [CAMERA.exposureTime, CAMERA.fNumber];
    const expected = {
      [await message('inspector.model')]: CAMERA.model,
      [await message('inspector.shutter')]: await message('inspector.seconds', {
        value: `${exposureTime[0]}/${exposureTime[1]}`,
      }),
      [await message('inspector.aperture')]: `ƒ/${fNumber[0] / fNumber[1]}`,
      [await message('inspector.iso')]: String(CAMERA.iso),
    };
    // The metadata arrives after the image.
    let shown: Record<string, string> = {};
    try {
      await browser.waitUntil(async () => {
        shown = await rows();
        return Object.entries(expected).every(([label, value]) => shown[label] === value);
      });
    } catch {
      throw new Error(`expected rows ${JSON.stringify(expected)}; the panel shows ${JSON.stringify(shown)}`);
    }
  });

  it('closes on I', async () => {
    await browser.keys('i');
    await expect($('aside.inspector')).not.toBeExisting();
  });
});
