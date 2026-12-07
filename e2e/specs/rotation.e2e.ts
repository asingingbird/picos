import { basename } from 'node:path';

import { browser } from '@wdio/globals';
import { Key } from 'webdriverio';

import { expectShowing, expectTransform, isZero, turnedClockwise, type Linear } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with the first image of the fixture folder.
const names = currentFixtures().folder.map((path) => basename(path));

const upright = ({ a, b, c, d }: Linear) => a > 0 && d > 0 && isZero(b) && isZero(c);

describe('turning and mirroring the view', () => {
  it('turns the image a quarter clockwise on R', async () => {
    await expectShowing(names[0]!);
    await expectTransform(upright, 'upright');
    await browser.keys('r');
    await expectTransform(turnedClockwise, 'turned a quarter clockwise');
  });

  it('mirrors it on H', async () => {
    await browser.keys('h');
    await expectTransform(({ a, b, c, d }) => a * d - b * c < 0, 'mirrored');
  });

  it('shows the next image upright', async () => {
    await browser.keys(Key.ArrowRight);
    await expectShowing(names[1]!);
    await expectTransform(upright, 'upright');
  });
});
