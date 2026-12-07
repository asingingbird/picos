import { describe, expect, it } from 'vitest';

import { compareVersions, isNewerVersion, parseVersion, type Version } from './semver';

function version(text: string): Version {
  const parsed = parseVersion(text);
  if (!parsed) throw new Error(`not a version: ${text}`);
  return parsed;
}

describe('parseVersion', () => {
  it('reads release tags and versions', () => {
    expect(parseVersion('v0.2.0')).toEqual({ major: 0, minor: 2, patch: 0, prerelease: [] });
    expect(parseVersion('1.10.3-beta.2+build.7')).toEqual({
      major: 1,
      minor: 10,
      patch: 3,
      prerelease: ['beta', 2],
    });
  });

  it('rejects anything that is not a version', () => {
    for (const text of ['', 'latest', '1.2', '1.2.3.4', 'v01.2.3', '1.2.3-', 'app-v1.2.3']) {
      expect(parseVersion(text)).toBeNull();
    }
  });
});

describe('compareVersions', () => {
  it('follows the precedence example in the SemVer spec', () => {
    const ordered = [
      '1.0.0-alpha',
      '1.0.0-alpha.1',
      '1.0.0-alpha.beta',
      '1.0.0-beta',
      '1.0.0-beta.2',
      '1.0.0-beta.11',
      '1.0.0-rc.1',
      '1.0.0',
      '1.0.1',
      '1.1.0',
      '2.0.0',
    ];
    for (let i = 0; i < ordered.length - 1; i++) {
      const lower = version(ordered[i]!);
      const higher = version(ordered[i + 1]!);
      expect(compareVersions(lower, higher), `${ordered[i]} < ${ordered[i + 1]}`).toBe(-1);
      expect(compareVersions(higher, lower), `${ordered[i + 1]} > ${ordered[i]}`).toBe(1);
    }
  });

  it('compares numbers numerically and ignores build metadata', () => {
    expect(compareVersions(version('0.10.0'), version('0.9.9'))).toBe(1);
    expect(compareVersions(version('1.0.0+a'), version('1.0.0+b'))).toBe(0);
  });
});

describe('isNewerVersion', () => {
  it('compares a release tag with the running version', () => {
    expect(isNewerVersion('v0.2.0', '0.1.0')).toBe(true);
    expect(isNewerVersion('v0.1.0', '0.1.0')).toBe(false);
    expect(isNewerVersion('v0.1.0', '0.2.0')).toBe(false);
    expect(isNewerVersion('v0.1.0', '0.1.0-beta.1')).toBe(true);
  });

  it('is false when either side is not a version', () => {
    expect(isNewerVersion('nightly', '0.1.0')).toBe(false);
    expect(isNewerVersion('v9.0.0', 'unknown')).toBe(false);
  });
});
