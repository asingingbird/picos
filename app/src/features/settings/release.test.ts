import { describe, expect, it } from 'vitest';

import { newerRelease, RELEASES_PAGE } from './release';

describe('newerRelease', () => {
  const page = `${RELEASES_PAGE}/tag/v0.2.0`;

  it('offers a newer release with its page', () => {
    expect(newerRelease({ tag_name: 'v0.2.0', html_url: page }, '0.1.0')).toEqual({
      version: '0.2.0',
      url: page,
    });
  });

  it('offers nothing when the release is not newer', () => {
    expect(newerRelease({ tag_name: 'v0.1.0', html_url: page }, '0.1.0')).toBeNull();
    expect(newerRelease({ tag_name: 'v0.0.9', html_url: page }, '0.1.0')).toBeNull();
  });

  it('offers nothing for an unexpected response', () => {
    expect(newerRelease(null, '0.1.0')).toBeNull();
    expect(newerRelease({ message: 'Not Found' }, '0.1.0')).toBeNull();
    expect(newerRelease({ tag_name: 2 }, '0.1.0')).toBeNull();
  });

  it('links only to picos release pages', () => {
    const release = newerRelease({ tag_name: 'v1.0.0', html_url: 'https://example.com/picos' }, '0.1.0');
    expect(release?.url).toBe(`${RELEASES_PAGE}/latest`);
  });
});
