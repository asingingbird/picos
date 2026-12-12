import { describe, expect, it } from 'vitest';

import { baseName, joinDir, parentDir } from './last-dirs';

describe('last-dirs path helpers', () => {
  it('extracts parent directories on POSIX and Windows paths', () => {
    expect(parentDir('/Users/ada/Photos/pic.jpg')).toBe('/Users/ada/Photos');
    expect(parentDir('/pic.jpg')).toBe('/');
    expect(parentDir('C:\\Users\\Ada\\Photos\\pic.jpg')).toBe('C:\\Users\\Ada\\Photos');
    expect(parentDir('C:\\pic.jpg')).toBe('C:\\');
    expect(parentDir('pic.jpg')).toBeNull();
  });

  it('joins directories with matching separators and preserves file names', () => {
    expect(joinDir('/Users/ada/Exports', 'out.png')).toBe('/Users/ada/Exports/out.png');
    expect(joinDir('/Users/ada/Exports/', 'out.png')).toBe('/Users/ada/Exports/out.png');
    expect(joinDir('C:\\Users\\Ada\\Exports', 'out.png')).toBe('C:\\Users\\Ada\\Exports\\out.png');
    expect(baseName('/Users/ada/Photos/pic.jpg')).toBe('pic.jpg');
    expect(baseName('C:\\Users\\Ada\\pic.jpg')).toBe('pic.jpg');
  });
});
