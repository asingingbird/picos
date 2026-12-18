import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'vitest';

import { stageAssets } from './stage-assets';
import { manifest } from './updater-manifest';

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'picos-stage-assets-'));
  tempDirs.push(dir);
  return dir;
}

function writeFixture(root: string, relativePath: string, content = `content:${relativePath}`): void {
  const full = join(root, relativePath);
  mkdirSync(join(full, '..'), { recursive: true });
  writeFileSync(full, content);
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

describe('stageAssets', () => {
  it('stages and renames every target bundle and signature, keeping updater-manifest in sync', () => {
    const root = makeTempDir();
    const out = join(root, 'out');

    const darwinArmBundle = join(root, 'arm-bundle');
    writeFixture(darwinArmBundle, 'dmg/picos_0.2.0_aarch64.dmg');
    writeFixture(darwinArmBundle, 'dmg/icon.icns');
    writeFixture(darwinArmBundle, 'dmg/bundle_dmg.sh');
    mkdirSync(join(darwinArmBundle, 'macos/picos.app'), { recursive: true });
    writeFixture(darwinArmBundle, 'macos/picos.app.tar.gz');
    writeFixture(darwinArmBundle, 'macos/picos.app.tar.gz.sig', 'sig-arm-app');

    const darwinX64Bundle = join(root, 'x64-bundle');
    writeFixture(darwinX64Bundle, 'dmg/picos_0.2.0_x64.dmg');
    mkdirSync(join(darwinX64Bundle, 'macos/picos.app'), { recursive: true });
    writeFixture(darwinX64Bundle, 'macos/picos.app.tar.gz');
    writeFixture(darwinX64Bundle, 'macos/picos.app.tar.gz.sig', 'sig-x64-app');

    const linuxBundle = join(root, 'linux-bundle');
    mkdirSync(join(linuxBundle, 'appimage/picos.AppDir'), { recursive: true });
    writeFixture(linuxBundle, 'appimage/picos_0.2.0_amd64.AppImage');
    writeFixture(linuxBundle, 'appimage/picos_0.2.0_amd64.AppImage.sig', 'sig-appimage');
    writeFixture(linuxBundle, 'deb/picos_0.2.0_amd64.deb');
    writeFixture(linuxBundle, 'deb/picos_0.2.0_amd64.deb.sig', 'sig-deb');
    writeFixture(linuxBundle, 'rpm/picos-0.2.0-1.x86_64.rpm');
    writeFixture(linuxBundle, 'rpm/picos-0.2.0-1.x86_64.rpm.sig', 'sig-rpm');

    const winBundle = join(root, 'win-bundle');
    writeFixture(winBundle, 'nsis/picos_0.2.0_x64-setup.exe');
    writeFixture(winBundle, 'nsis/picos_0.2.0_x64-setup.exe.sig', 'sig-nsis');
    writeFixture(winBundle, 'msi/picos_0.2.0_x64_en-US.msi');
    writeFixture(winBundle, 'msi/picos_0.2.0_x64_en-US.msi.sig', 'sig-msi');

    const allStaged = [
      ...stageAssets('v0.2.0', 'aarch64-apple-darwin', darwinArmBundle, out),
      ...stageAssets('v0.2.0', 'x86_64-apple-darwin', darwinX64Bundle, out),
      ...stageAssets('v0.2.0', 'x86_64-unknown-linux-gnu', linuxBundle, out),
      ...stageAssets('v0.2.0', 'x86_64-pc-windows-msvc', winBundle, out),
    ].sort();

    expect(allStaged).toEqual([
      'picos-0.2.0-linux-x64.AppImage',
      'picos-0.2.0-linux-x64.AppImage.sig',
      'picos-0.2.0-linux-x64.deb',
      'picos-0.2.0-linux-x64.deb.sig',
      'picos-0.2.0-linux-x64.rpm',
      'picos-0.2.0-linux-x64.rpm.sig',
      'picos-0.2.0-macos-arm64.app.tar.gz',
      'picos-0.2.0-macos-arm64.app.tar.gz.sig',
      'picos-0.2.0-macos-arm64.dmg',
      'picos-0.2.0-macos-x64.app.tar.gz',
      'picos-0.2.0-macos-x64.app.tar.gz.sig',
      'picos-0.2.0-macos-x64.dmg',
      'picos-0.2.0-windows-x64-setup.exe',
      'picos-0.2.0-windows-x64-setup.exe.sig',
      'picos-0.2.0-windows-x64.msi',
      'picos-0.2.0-windows-x64.msi.sig',
    ]);

    expect(readFileSync(join(out, 'picos-0.2.0-macos-arm64.app.tar.gz.sig'), 'utf8')).toBe('sig-arm-app');

    const sigReader = (name: string) => {
      try {
        return readFileSync(join(out, name), 'utf8');
      } catch {
        return undefined;
      }
    };
    const generated = manifest('asingingbird/picos', 'v0.2.0', allStaged, sigReader, new Date('2026-12-10T08:00:00Z'));
    expect(generated.version).toBe('0.2.0');
    expect(generated.platforms['darwin-aarch64-app']?.url).toMatch(/\/picos-0\.2\.0-macos-arm64\.app\.tar\.gz$/);
    expect(generated.platforms['windows-x86_64-msi']?.url).toMatch(/\/picos-0\.2\.0-windows-x64\.msi$/);
  });

  it('rejects an unknown target', () => {
    const root = makeTempDir();
    expect(() => stageAssets('v0.2.0', 'aarch64-unknown-linux-gnu', root, join(root, 'out'))).toThrow(
      /Unknown release target/,
    );
  });

  it('rejects a missing bundle', () => {
    const root = makeTempDir();
    mkdirSync(join(root, 'dmg'), { recursive: true });
    mkdirSync(join(root, 'macos'), { recursive: true });
    expect(() => stageAssets('v0.2.0', 'aarch64-apple-darwin', root, join(root, 'out'))).toThrow(
      /Expected 1 \.dmg bundle.*none found/,
    );
  });

  it('rejects duplicate bundles in a subdirectory', () => {
    const root = makeTempDir();
    writeFixture(root, 'dmg/picos_0.1.0_aarch64.dmg');
    writeFixture(root, 'dmg/picos_0.2.0_aarch64.dmg');
    expect(() => stageAssets('v0.2.0', 'aarch64-apple-darwin', root, join(root, 'out'))).toThrow(
      /Expected 1 \.dmg bundle.*found multiple/,
    );
  });

  it('rejects a signed bundle without its .sig file', () => {
    const root = makeTempDir();
    writeFixture(root, 'dmg/picos_0.2.0_aarch64.dmg');
    writeFixture(root, 'macos/picos.app.tar.gz');
    expect(() => stageAssets('v0.2.0', 'aarch64-apple-darwin', root, join(root, 'out'))).toThrow(
      /Missing signature file/,
    );
  });
});
