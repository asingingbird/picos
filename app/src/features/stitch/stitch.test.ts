import { describe, expect, it } from 'vitest';

import { folderOf, layoutOf, move } from './stitch';

describe('move', () => {
  it('moves one item and keeps it in the list', () => {
    expect(move(['a', 'b', 'c'], 0, 1)).toEqual(['b', 'a', 'c']);
    expect(move(['a', 'b', 'c'], 2, -1)).toEqual(['a', 'c', 'b']);
    expect(move(['a', 'b', 'c'], 0, -1)).toEqual(['a', 'b', 'c']);
    expect(move(['a', 'b', 'c'], 2, 5)).toEqual(['a', 'b', 'c']);
  });
});

describe('layoutOf', () => {
  it('gives a grid at least one whole column', () => {
    expect(layoutOf('grid', 2.6)).toEqual({ kind: 'grid', columns: 3 });
    expect(layoutOf('grid', 0)).toEqual({ kind: 'grid', columns: 1 });
    expect(layoutOf('grid', Number.NaN)).toEqual({ kind: 'grid', columns: 1 });
    expect(layoutOf('vertical', 4)).toEqual({ kind: 'vertical' });
  });
});

describe('folderOf', () => {
  it('keeps the separator, whichever the OS uses', () => {
    expect(folderOf('C:\\Photos\\a.jpg')).toBe('C:\\Photos\\');
    expect(folderOf('/home/me/a.jpg')).toBe('/home/me/');
    expect(folderOf('a.jpg')).toBe('');
  });
});
