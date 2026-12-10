import { describe, expect, it } from 'vitest';

import { manifest } from './updater-manifest';

/** The assets release.yml uploads for v0.2.0, as tauri-action names them. */
const ASSETS = [
  'picos_0.2.0_aarch64.app.tar.gz',
  'picos_0.2.0_aarch64.app.tar.gz.sig',
  'picos_0.2.0_aarch64.dmg',
  'picos_0.2.0_x64.app.tar.gz',
  'picos_0.2.0_x64.app.tar.gz.sig',
  'picos_0.2.0_x64.dmg',
  'picos_0.2.0_amd64.AppImage',
  'picos_0.2.0_amd64.AppImage.sig',
  'picos_0.2.0_amd64.deb',
  'picos_0.2.0_amd64.deb.sig',
  'picos-0.2.0-1.x86_64.rpm',
  'picos-0.2.0-1.x86_64.rpm.sig',
  'picos_0.2.0_x64-setup.exe',
  'picos_0.2.0_x64-setup.exe.sig',
  'picos_0.2.0_x64_en-US.msi',
  'picos_0.2.0_x64_en-US.msi.sig',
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
      signature: 'sig of picos-0.2.0-1.x86_64.rpm.sig',
      url: 'https://github.com/asingingbird/picos/releases/download/v0.2.0/picos-0.2.0-1.x86_64.rpm',
    });
  });

  it('sends a copy not installed from a bundle to the setup .exe, not the MSI', () => {
    const { platforms } = manifest('asingingbird/picos', 'v0.2.0', ASSETS, signed, DATE);
    expect(platforms['windows-x86_64']?.url).toMatch(/_x64-setup\.exe$/);
    expect(platforms['darwin-aarch64']).toEqual(platforms['darwin-aarch64-app']);
  });

  it('ignores bundles of another version left in the release', () => {
    const assets = [...ASSETS, 'picos_0.1.0_x64-setup.exe', 'picos_0.1.0_x64-setup.exe.sig'];
    const { platforms } = manifest('asingingbird/picos', 'v0.2.0', assets, signed, DATE);
    expect(platforms['windows-x86_64-nsis']?.url).toMatch(/picos_0\.2\.0_x64-setup\.exe$/);
  });

  it('refuses a release with a platform missing, naming it', () => {
    const assets = ASSETS.filter((name) => !name.startsWith('picos_0.2.0_x64.app'));
    expect(() => manifest('asingingbird/picos', 'v0.2.0', assets, signed, DATE)).toThrow(/darwin-x86_64-app: no bundle/);
  });

  it('refuses a bundle without its signature', () => {
    const unsigned = (name: string) => (name.endsWith('.deb.sig') ? undefined : signed(name));
    expect(() => manifest('asingingbird/picos', 'v0.2.0', ASSETS, unsigned, DATE)).toThrow(
      /linux-x86_64-deb: no signature for picos_0\.2\.0_amd64\.deb/,
    );
  });
});
