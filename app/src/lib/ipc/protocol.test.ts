import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string, protocol = 'asset') => `${protocol}://localhost/${path}`,
}));

import { displayUrl, fullUrl, renditionSide, THUMB_SIDE, thumbUrl, tileUrl } from './protocol';

describe('protocol URLs', () => {
  it('rounds rendition sides up to 256 px steps and clamps to [256, 16384]', () => {
    expect(renditionSide(0)).toBe(256);
    expect(renditionSide(-50)).toBe(256);
    expect(renditionSide(1)).toBe(256);
    expect(renditionSide(256)).toBe(256);
    expect(renditionSide(257)).toBe(512);
    expect(renditionSide(1920)).toBe(2048);
    expect(renditionSide(100_000)).toBe(16_384);
  });

  it('builds display, full, tile, and thumb URLs with optional encoding', () => {
    expect(displayUrl(7, 800, 600)).toBe('picos://localhost/img/7/display?w=1024&h=768');
    expect(displayUrl(7, 800, 600, 'png')).toBe('picos://localhost/img/7/display?w=1024&h=768&enc=png');
    expect(fullUrl(7)).toBe('picos://localhost/img/7/full');
    expect(fullUrl(7, 'raw')).toBe('picos://localhost/img/7/full?enc=raw');
    expect(tileUrl(7, 2, 3, 4)).toBe('picos://localhost/img/7/tile?l=2&x=3&y=4');
    expect(tileUrl(7, 2, 3, 4, 'jpeg')).toBe('picos://localhost/img/7/tile?l=2&x=3&y=4&enc=jpeg');
    expect(THUMB_SIDE).toBe(256);
    expect(thumbUrl(42)).toBe('picos://localhost/thumb/42');
  });
});
