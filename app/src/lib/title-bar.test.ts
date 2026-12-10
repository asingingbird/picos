import { describe, expect, it } from 'vitest';

import type { ActionId } from './shortcuts';
import { shownButtons, withButton } from './title-bar';

const everywhere = () => true;
const ids = (stored: readonly string[] | null, offered: (id: ActionId) => boolean = everywhere) =>
  shownButtons(stored, offered).map((button) => button.id);

describe('title bar buttons', () => {
  it('shows the defaults until the user chooses, leaving out what this system lacks', () => {
    expect(ids(null)).toEqual(['scanQr', 'recognizeText', 'copyImage', 'trash']);
    expect(ids(null, (id) => id !== 'recognizeText')).toEqual(['scanQr', 'copyImage', 'trash']);
  });

  it('shows a stored choice in the bar order, ignoring IDs it does not know', () => {
    expect(ids(['fullscreen', 'future', 'pickColor', 'copyImage'])).toEqual(['pickColor', 'copyImage', 'fullscreen']);
    expect(ids([])).toEqual([]);
  });

  it('changes the defaults into a stored choice', () => {
    expect(withButton(null, 'trash', false)).toEqual(['scanQr', 'recognizeText', 'copyImage']);
    expect(withButton(null, 'pin', true)).toEqual(['scanQr', 'recognizeText', 'copyImage', 'trash', 'pin']);
    expect(withButton(['pin'], 'pin', true)).toEqual(['pin']);
    expect(withButton(['pin', 'future'], 'pin', false)).toEqual(['future']);
  });
});
