import { basename } from 'node:path';

import { browser } from '@wdio/globals';
import { Key } from 'webdriverio';

import { expectShowing } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with the first image of the fixture folder as its argument.
const names = currentFixtures().folder.map((path) => basename(path));
const first = names[0]!;
const last = names.at(-1)!;

describe('picos opened with an image path', () => {
  it('shows the file name in the title bar and loads the image', async () => {
    await expectShowing(first);
  });

  it('shows the next image of the folder on ArrowRight', async () => {
    await browser.keys(Key.ArrowRight);
    await expectShowing(names[1]!);
  });

  it('jumps to the last image on End and back to the first on Home', async () => {
    await browser.keys(Key.End);
    await expectShowing(last);
    await browser.keys(Key.Home);
    await expectShowing(first);
  });
});
