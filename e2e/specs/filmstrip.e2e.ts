import { basename } from 'node:path';

import { $, browser, expect } from '@wdio/globals';

import { expectShowing } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with the first image of the fixture folder.
const names = currentFixtures().folder.map((path) => basename(path));

describe('the filmstrip', () => {
  it('shows every image of the folder with its thumbnail', async () => {
    await expectShowing(names[0]!);
    await expect($('.filmstrip')).toBeDisplayed();
    let widths: number[] = [];
    await browser.waitUntil(
      async () => {
        widths = await browser.execute(() =>
          [...document.querySelectorAll<HTMLImageElement>('.filmstrip [role="option"] img')].map(
            (image) => (image.complete ? image.naturalWidth : 0),
          ),
        );
        return widths.length === names.length && widths.every((width) => width > 0);
      },
      { timeoutMsg: `the thumbnails did not all load; natural widths ${JSON.stringify(widths)}` },
    );
  });

  it('shows the image of a clicked cell', async () => {
    const target = names[2]!;
    await $(`.filmstrip [role="option"][title="${target}"]`).click();
    await expectShowing(target);
    await expect($(`.filmstrip [role="option"][title="${target}"]`)).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });
});
