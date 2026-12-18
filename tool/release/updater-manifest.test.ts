import { generateKeyPairSync, sign } from 'node:crypto';

import { describe, expect, it } from 'vitest';

import { manifest, verifyMinisignSignature } from './updater-manifest';

/** The assets release.yml uploads for v0.2.0 after staging. */
const ASSETS = [
  'picos-0.2.0-macos-arm64.app.tar.gz',
  'picos-0.2.0-macos-arm64.app.tar.gz.sig',
  'picos-0.2.0-macos-arm64.dmg',
  'picos-0.2.0-macos-x64.app.tar.gz',
  'picos-0.2.0-macos-x64.app.tar.gz.sig',
  'picos-0.2.0-macos-x64.dmg',
  'picos-0.2.0-linux-x64.AppImage',
  'picos-0.2.0-linux-x64.AppImage.sig',
  'picos-0.2.0-linux-x64.deb',
  'picos-0.2.0-linux-x64.deb.sig',
  'picos-0.2.0-linux-x64.rpm',
  'picos-0.2.0-linux-x64.rpm.sig',
  'picos-0.2.0-windows-x64-setup.exe',
  'picos-0.2.0-windows-x64-setup.exe.sig',
  'picos-0.2.0-windows-x64.msi',
  'picos-0.2.0-windows-x64.msi.sig',
];
const DATE = new Date('2026-12-10T08:00:00Z');
const signed = (name: string) => (ASSETS.includes(name) ? `sig of ${name}` : undefined);

describe('manifest', () => {
  it('lists every bundle the updater installs, under the names the plugin looks for', () => {
    const written = manifest('asingingbird/picos', 'v0.2.0', ASSETS, signed, DATE);
    expect(written.version).toBe('0.2.0');
    expect(written.pub_date).toBe('2026-12-10T08:00:00.000Z');
    expect(Object.keys(written.platforms).sort()).toEqual([
      'darwin-aarch64',
      'darwin-aarch64-app',
      'darwin-x86_64',
      'darwin-x86_64-app',
      'linux-x86_64',
      'linux-x86_64-appimage',
      'linux-x86_64-deb',
      'linux-x86_64-rpm',
      'windows-x86_64',
      'windows-x86_64-msi',
      'windows-x86_64-nsis',
    ]);
    expect(written.platforms['linux-x86_64-rpm']).toEqual({
      signature: 'sig of picos-0.2.0-linux-x64.rpm.sig',
      url: 'https://github.com/asingingbird/picos/releases/download/v0.2.0/picos-0.2.0-linux-x64.rpm',
    });
  });

  it('sends a copy not installed from a bundle to the setup .exe, not the MSI', () => {
    const { platforms } = manifest('asingingbird/picos', 'v0.2.0', ASSETS, signed, DATE);
    expect(platforms['windows-x86_64']?.url).toMatch(/-windows-x64-setup\.exe$/);
    expect(platforms['darwin-aarch64']).toEqual(platforms['darwin-aarch64-app']);
  });

  it('ignores bundles of another version or pre-release left in the release', () => {
    const assets = [
      ...ASSETS,
      'picos-0.1.0-windows-x64-setup.exe',
      'picos-0.1.0-windows-x64-setup.exe.sig',
      'picos-0.2.0-beta.1-windows-x64-setup.exe',
      'picos-0.2.0-beta.1-windows-x64-setup.exe.sig',
    ];
    const { platforms } = manifest('asingingbird/picos', 'v0.2.0', assets, signed, DATE);
    expect(platforms['windows-x86_64-nsis']?.url).toMatch(/\/picos-0\.2\.0-windows-x64-setup\.exe$/);
  });

  it('refuses a release with a platform missing, naming it', () => {
    const assets = ASSETS.filter((name) => !name.startsWith('picos-0.2.0-macos-x64.app'));
    expect(() => manifest('asingingbird/picos', 'v0.2.0', assets, signed, DATE)).toThrow(/darwin-x86_64-app: no bundle/);
  });

  it('refuses a bundle without its signature', () => {
    const unsigned = (name: string) => (name.endsWith('.deb.sig') ? undefined : signed(name));
    expect(() => manifest('asingingbird/picos', 'v0.2.0', ASSETS, unsigned, DATE)).toThrow(
      /linux-x86_64-deb: no signature for picos-0\.2\.0-linux-x64\.deb/,
    );
  });

  it('cryptographically verifies minisign signatures against the updater pubkey', () => {
    const { publicKey, privateKey } = generateKeyPairSync('ed25519');
    const spki = publicKey.export({ format: 'der', type: 'spki' });
    const rawPub = spki.subarray(spki.length - 32);
    const keyId = Buffer.from('0102030405060708', 'hex');

    const pubLine2 = Buffer.concat([Buffer.from('Ed', 'ascii'), keyId, rawPub]).toString('base64');
    const pubkeyB64 = Buffer.from(`untrusted comment: minisign public key\n${pubLine2}\n`, 'utf8').toString('base64');

    const makeSig = (name: string, key = privateKey, id = keyId) => {
      const rawSig = sign(null, Buffer.from(`payload:${name}`), key);
      const sigLine2 = Buffer.concat([Buffer.from('ED', 'ascii'), id, rawSig]).toString('base64');
      const trustedComment = `timestamp:1700000000\tfile:${name}`;
      const globalSig = sign(null, Buffer.concat([rawSig, Buffer.from(trustedComment, 'utf8')]), key).toString('base64');
      const rawText = [
        'untrusted comment: signature from picos test key',
        sigLine2,
        `trusted comment: ${trustedComment}`,
        globalSig,
      ].join('\n');
      return Buffer.from(rawText, 'utf8').toString('base64');
    };

    const realSigned = (name: string) => (ASSETS.includes(name) ? makeSig(name) : undefined);
    const written = manifest('asingingbird/picos', 'v0.2.0', ASSETS, realSigned, DATE, pubkeyB64);
    expect(written.version).toBe('0.2.0');

    // A signature from a different Ed25519 key is rejected.
    const other = generateKeyPairSync('ed25519');
    expect(verifyMinisignSignature(makeSig('a.deb', other.privateKey), pubkeyB64)).toBe(false);
    // A signature with a mismatched key ID is rejected.
    expect(verifyMinisignSignature(makeSig('a.deb', privateKey, Buffer.alloc(8, 0xff)), pubkeyB64)).toBe(false);
    // Non-minisign text is rejected when pubkey verification is active.
    expect(() => manifest('asingingbird/picos', 'v0.2.0', ASSETS, signed, DATE, pubkeyB64)).toThrow(
      /does not match updater pubkey/,
    );
  });

  it('accepts a real Tauri minisign signature against the configured pubkey', () => {
    const pubkey =
      'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IERGQjYyNDQ2QTZCNDIzMkEKUldRcUk3U21SaVMyMytIQlVDaDhhMENqTmNJb0E1RXdlQmw3cHFXV1NGZEtnSDJFMG9WNDFNTmsK';
    const sig =
      'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRcUk3U21SaVMyMzhHbFVaditxWGwyN2g4a0lEZlJGSlA5SHFtbW1WOWxGU0JvcXRibjdONyt1YTNuc0VMOFVTUXo0aEtMREwyUG8rM0FXc2IrZkJzRWZpRHhzYmp5WHdFPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2ODk3NzczCWZpbGU6cGljb3NfMC4xLjJfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuMS4yCmFZN1FkbXBtdFhQbExTUmFhMGxGay9PeGtCcTI1dWxTQmxFSE5VUzdYcklxRUVvdnA0cGxYTityNXhXV0ZLRXRWS1E5cnFPODgwOUJXWEg4NFIrbEJnPT0K';
    expect(verifyMinisignSignature(sig, pubkey)).toBe(true);
  });
});
