import { $, expect } from '@wdio/globals';

import { message } from '../app.ts';

// Launched with a text file named `.jpg`.
describe('picos opened with a file that is not an image', () => {
  it('says the file is damaged or unsupported', async () => {
    const damaged = await message('error.decode');
    const unsupported = await message('error.unsupportedFormat');
    await expect($('.message p')).toHaveText(expect.oneOf(damaged, unsupported));
    await expect($('img.image')).not.toBeExisting();
  });
});
