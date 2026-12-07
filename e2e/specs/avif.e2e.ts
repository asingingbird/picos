import { basename } from 'node:path';

import { expectShowing } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// Launched with a copy of picos-core's quadrants.avif.
describe('an AVIF image', () => {
  it('opens and shows', async () => {
    await expectShowing(basename(currentFixtures().avif));
  });
});
