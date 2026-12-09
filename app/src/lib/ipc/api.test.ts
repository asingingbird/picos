import { describe, expect, it } from 'vitest';

import { codecHint, errorKind } from './api';

describe('codecHint', () => {
  it('reads what a missing codec error says to install', () => {
    const error = { kind: 'codecMissing', message: 'needs HEVC', hint: 'hevcVideoExtensions' };
    expect(errorKind(error)).toBe('codecMissing');
    expect(codecHint(error)).toBe('hevcVideoExtensions');
  });

  it('falls back to no known decoder', () => {
    expect(codecHint({ kind: 'codecMissing', message: '', hint: 'somethingNewer' })).toBe('noDecoder');
    expect(codecHint({ kind: 'codecMissing', message: '' })).toBe('noDecoder');
    expect(codecHint('not an error object')).toBe('noDecoder');
  });
});
