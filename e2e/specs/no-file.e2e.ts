import { $, expect } from '@wdio/globals';

import { message } from '../app.ts';

// Launched without arguments.
describe('picos opened without a file', () => {
  it('shows the empty state with its Open button', async () => {
    const open = $('.empty').$(`button=${await message('viewer.open')}`);
    await expect(open).toBeDisplayed();
    await expect(open).toBeClickable();
    await expect($('img.image')).not.toBeExisting();
  });
});
