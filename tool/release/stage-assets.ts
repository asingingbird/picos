// Copies and renames a Tauri build's release bundles into a staging directory
// under picos's consistent release naming scheme (`picos-<version>-<os>-<arch>`),
// failing if any expected bundle or its updater `.sig` file is missing or duplicated.
//
//   bun tool/release/stage-assets.ts <tag> <target> <bundle-dir> <out-dir>

import { copyFileSync, mkdirSync, readdirSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export interface AssetRule {
  readonly subdir: string;
  readonly ext: string;
  readonly outName: (version: string) => string;
  readonly signed: boolean;
}

export const TARGETS: Record<string, readonly AssetRule[]> = {
  'aarch64-apple-darwin': [
    {
      subdir: 'dmg',
      ext: '.dmg',
      outName: (version) => `picos-${version}-macos-arm64.dmg`,
      signed: false,
    },
    {
      subdir: 'macos',
      ext: '.app.tar.gz',
      outName: (version) => `picos-${version}-macos-arm64.app.tar.gz`,
      signed: true,
    },
  ],
  'x86_64-apple-darwin': [
    {
      subdir: 'dmg',
      ext: '.dmg',
      outName: (version) => `picos-${version}-macos-x64.dmg`,
      signed: false,
    },
    {
      subdir: 'macos',
      ext: '.app.tar.gz',
      outName: (version) => `picos-${version}-macos-x64.app.tar.gz`,
      signed: true,
    },
  ],
  'x86_64-unknown-linux-gnu': [
    {
      subdir: 'appimage',
      ext: '.AppImage',
      outName: (version) => `picos-${version}-linux-x64.AppImage`,
      signed: true,
    },
    {
      subdir: 'deb',
      ext: '.deb',
      outName: (version) => `picos-${version}-linux-x64.deb`,
      signed: true,
    },
    {
      subdir: 'rpm',
      ext: '.rpm',
      outName: (version) => `picos-${version}-linux-x64.rpm`,
      signed: true,
    },
  ],
  'x86_64-pc-windows-msvc': [
    {
      subdir: 'nsis',
      ext: '-setup.exe',
      outName: (version) => `picos-${version}-windows-x64-setup.exe`,
      signed: true,
    },
    {
      subdir: 'msi',
      ext: '.msi',
      outName: (version) => `picos-${version}-windows-x64.msi`,
      signed: true,
    },
  ],
};

function isFile(path: string): boolean {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/**
 * Stages and renames all release bundles (and required `.sig` files) for `target`
 * from `bundleDir` into `outDir`, returning the sorted list of staged filenames.
 */
export function stageAssets(tag: string, target: string, bundleDir: string, outDir: string): string[] {
  const rules = TARGETS[target];
  if (!rules) {
    throw new Error(`Unknown release target "${target}" (expected one of: ${Object.keys(TARGETS).join(', ')})`);
  }
  const version = tag.replace(/^v/, '');
  if (!version) {
    throw new Error(`Invalid release tag "${tag}"`);
  }

  const copies: Array<{ src: string; destName: string }> = [];
  for (const rule of rules) {
    const dir = join(bundleDir, rule.subdir);
    let entries: string[];
    try {
      entries = readdirSync(dir);
    } catch (error) {
      throw new Error(`Missing bundle directory for ${target} (${rule.subdir}): ${dir}`, { cause: error });
    }
    const matches = entries.filter(
      (name) => name.startsWith('picos') && name.endsWith(rule.ext) && isFile(join(dir, name)),
    );
    if (matches.length !== 1) {
      const detail = matches.length === 0 ? 'none found' : `found multiple (${matches.join(', ')})`;
      throw new Error(`Expected 1 ${rule.ext} bundle in ${dir} for ${target}, ${detail}`);
    }
    const srcName = matches[0]!;
    const srcPath = join(dir, srcName);
    const destName = rule.outName(version);
    copies.push({ src: srcPath, destName });

    if (rule.signed) {
      const sigPath = `${srcPath}.sig`;
      if (!isFile(sigPath)) {
        throw new Error(`Missing signature file for ${target}: ${sigPath}`);
      }
      copies.push({ src: sigPath, destName: `${destName}.sig` });
    }
  }

  mkdirSync(outDir, { recursive: true });
  for (const { src, destName } of copies) {
    copyFileSync(src, join(outDir, destName));
  }
  return copies.map((item) => item.destName).sort();
}

// Run as a script, not imported.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [tag, target, bundleDir, outDir] = process.argv.slice(2);
  if (!tag || !target || !bundleDir || !outDir) {
    console.error('Usage: bun tool/release/stage-assets.ts <tag> <target> <bundle-dir> <out-dir>');
    process.exit(2);
  }
  try {
    const staged = stageAssets(tag, target, bundleDir, outDir);
    console.log(`Staged ${staged.length} files for ${target}: ${staged.join(', ')}`);
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
