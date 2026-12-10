import { describe, expect, it } from 'vitest';

import manifest from '../../../../Cargo.toml?raw';
import tauriConfig from '../../../src-tauri/tauri.conf.json?raw';
import { COPYRIGHT, filterNotices, LICENSE, loadNotices, REPOSITORY, type Notice } from './about';

describe('the About sheet', () => {
  it('states the license and copyright the installers do', () => {
    const { bundle } = JSON.parse(tauriConfig) as { bundle: { license: string; copyright: string } };
    expect(LICENSE).toBe(bundle.license);
    expect(COPYRIGHT).toBe(bundle.copyright);
  });

  it('links to the repository Cargo.toml names', () => {
    const repository = /^repository = "(.+)"$/m.exec(manifest)?.[1];
    expect(REPOSITORY).toBe(`${repository}/`);
  });
});

describe('the third-party notices', () => {
  it('give every component a license text', async () => {
    const { components, texts } = await loadNotices();
    for (const component of components) {
      expect(component.texts.length, component.name).toBeGreaterThan(0);
      for (const index of component.texts) expect(texts[index]?.trim(), component.name).toBeTruthy();
    }
  });

  it('include Inter’s OFL notice, the crates, and the UI’s packages', async () => {
    const { components, texts } = await loadNotices();
    const named = (name: string): Notice | undefined => components.find((component) => component.name === name);
    const inter = named('Inter');
    expect(inter?.kind).toBe('font');
    expect(inter?.texts.map((index) => texts[index]).join('\n')).toContain('SIL OPEN FONT LICENSE Version 1.1');
    expect(named('tauri')?.kind).toBe('crate');
    expect(named('svelte')?.kind).toBe('npm');
    expect(named('@lucide/svelte')?.license).toBe('ISC');
    // Dev-only packages never reach the bundle.
    expect(named('vitest')).toBeUndefined();
  });
});

describe('filterNotices', () => {
  const notice = (name: string, license: string): Notice => ({ name, version: '1.0.0', kind: 'crate', license, texts: [0] });
  const components = [notice('serde', 'MIT OR Apache-2.0'), notice('ring', 'Apache-2.0 AND ISC'), notice('Inter', 'OFL-1.1')];

  it('finds names and licenses, ignoring case', () => {
    expect(filterNotices(components, 'INTER').map((component) => component.name)).toEqual(['Inter']);
    expect(filterNotices(components, 'isc').map((component) => component.name)).toEqual(['ring']);
  });

  it('needs every word to match somewhere', () => {
    expect(filterNotices(components, 'apache serde').map((component) => component.name)).toEqual(['serde']);
    expect(filterNotices(components, 'apache inter')).toEqual([]);
  });

  it('lists everything for a blank search', () => {
    expect(filterNotices(components, '  ')).toEqual(components);
  });
});
