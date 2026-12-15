import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';
import { Key } from 'webdriverio';

import { declineUpdateChecks, expectShowing, message } from '../app.ts';
import { currentFixtures } from '../launches.ts';

// The exit test of P2 (ROADMAP.md): the original file is never modified
// without confirmation. The photo is alone in a folder written for this
// spec, so saving over it touches nothing else.
const photo = currentFixtures().edit;
const name = basename(photo);
const mod = process.platform === 'darwin' ? Key.Command : Key.Control;

const digest = () => createHash('sha256').update(readFileSync(photo)).digest('hex');
const confirmation = () => $('[role="alertdialog"]');
/** The edit panel's history: the original, then one entry per operation. */
const history = () => $$('aside .history li');

describe('editing', () => {
  it('keeps the lossless quality note inside the export panel', async () => {
    await declineUpdateChecks();
    await browser.keys('e');
    await browser.keys('r');
    await $(`button=${await message('action.export')}`).click();

    const note = $('.lossless-note');
    await expect(note).toBeDisplayed();
    await expect(note).toHaveText(await message('export.lossless'));
    const bounds = await browser.execute(() => {
      const note = document.querySelector('.lossless-note')!;
      const card = note.closest('.picos-card')!;
      return {
        noteLeft: note.getBoundingClientRect().left,
        noteRight: note.getBoundingClientRect().right,
        cardLeft: card.getBoundingClientRect().left,
        cardRight: card.getBoundingClientRect().right,
      };
    });
    expect(bounds.noteLeft).toBeGreaterThanOrEqual(bounds.cardLeft);
    expect(bounds.noteRight).toBeLessThanOrEqual(bounds.cardRight);

    await browser.keys(Key.Escape);
    await $(`button=${await message('edit.reset')}`).click();
    await $(`button=${await message('edit.done')}`).click();
  });

  it('changes nothing on disk while editing or after leaving edit mode', async () => {
    await expectShowing(name);
    const before = digest();
    await browser.keys('e');
    await browser.keys('r');
    await expect(history()).toBeElementsArrayOfSize(2);
    expect(digest()).toBe(before);
    await browser.keys(Key.Escape);
    await expect($('aside .history')).not.toBeExisting();
    expect(digest()).toBe(before);
  });

  it('asks before Save replaces the file, and Cancel keeps it', async () => {
    const before = digest();
    // The turn is still there when edit mode opens again.
    await browser.keys('e');
    await expect(history()).toBeElementsArrayOfSize(2);
    await browser.keys([mod, 's']);
    await expect(confirmation()).toBeDisplayed();
    await expect(confirmation().$('[role="heading"]')).toHaveText(await message('save.confirmTitle', { name }));
    expect(digest()).toBe(before);
    await browser.keys(Key.Escape);
    await expect(confirmation()).not.toBeDisplayed();
    expect(digest()).toBe(before);
  });

  it('writes the file once confirmed', async () => {
    const before = digest();
    await browser.keys([mod, 's']);
    await expect(confirmation()).toBeDisplayed();
    // The confirm button starts focused, so Return confirms.
    await expect(confirmation().$('[data-confirm]')).toBeFocused();
    await browser.keys(Key.Enter);
    await expect($('[role="status"] .toast span')).toHaveText(await message('toast.saved', { name }));
    expect(digest()).not.toBe(before);
    // Saved, the file is shown as it now is, out of edit mode.
    await expect($('aside .history')).not.toBeExisting();
    await expectShowing(name);
  });
});
