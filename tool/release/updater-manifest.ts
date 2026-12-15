// Writes latest.json, the manifest installed copies of picos read to find
// an update (DESIGN.md §10.4), from a release's bundles and the updater
// signatures the release builds uploaded next to them. release.yml runs it
// once every build has finished: tauri-action's own latest.json is written
// by each build in turn and can lose a platform when two finish together
// (tauri-apps/tauri-action#1270).
//
//   bun tool/release/updater-manifest.ts <tag> <asset-names> <signature-dir> <output>
//
// <asset-names> lists the release's assets, one name per line;
// <signature-dir> holds their `.sig` files. GITHUB_REPOSITORY names the
// repository. Every platform below must have exactly one bundle of the
// tag's version and its signature, or nothing is written.

import { createPublicKey, verify } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** ASN.1 SPKI DER prefix for a raw 32-byte Ed25519 public key. */
const ED25519_SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex');

/** Decodes a raw or base64-wrapped minisign text block into non-empty lines. */
function decodeMinisignLines(text: string): string[] | null {
  const trimmed = text.trim();
  const decoded = trimmed.startsWith('untrusted comment:')
    ? trimmed
    : Buffer.from(trimmed, 'base64').toString('utf8').trim();
  if (!decoded.startsWith('untrusted comment:')) return null;
  return decoded.split(/\r?\n/).filter((line) => line.length > 0);
}

/**
 * Verifies that `signatureText` is a well-formed minisign signature whose
 * key ID and Ed25519 global signature match `pubkeyText` (from `tauri.conf.json`).
 */
export function verifyMinisignSignature(signatureText: string, pubkeyText: string): boolean {
  try {
    const pubLines = decodeMinisignLines(pubkeyText);
    const sigLines = decodeMinisignLines(signatureText);
    if (!pubLines || pubLines.length < 2 || !sigLines || sigLines.length < 4) return false;

    const pubRaw = Buffer.from(pubLines[1]!, 'base64');
    if (pubRaw.length !== 42 || pubRaw.subarray(0, 2).toString('ascii') !== 'Ed') return false;
    const pubKeyId = pubRaw.subarray(2, 10);
    const ed25519Pub = pubRaw.subarray(10, 42);

    const sigRaw = Buffer.from(sigLines[1]!, 'base64');
    if (sigRaw.length !== 74) return false;
    const sigAlg = sigRaw.subarray(0, 2).toString('ascii');
    if (sigAlg !== 'ED' && sigAlg !== 'Ed') return false;
    const sigKeyId = sigRaw.subarray(2, 10);
    if (!sigKeyId.equals(pubKeyId)) return false;
    const rawSig = sigRaw.subarray(10, 74);

    const trustedLine = sigLines[2]!;
    if (!trustedLine.startsWith('trusted comment:')) return false;
    const trustedComment = Buffer.from(trustedLine.replace(/^trusted comment:\s?/, ''), 'utf8');
    const globalSig = Buffer.from(sigLines[3]!, 'base64');
    if (globalSig.length !== 64) return false;

    const key = createPublicKey({
      key: Buffer.concat([ED25519_SPKI_PREFIX, ed25519Pub]),
      format: 'der',
      type: 'spki',
    });
    return verify(null, Buffer.concat([rawSig, trustedComment]), key, globalSig);
  } catch {
    return false;
  }
}

/**
 * Each bundle the updater installs, by the names tauri-plugin-updater
 * looks for: `{os}-{arch}-{installer}` first, then `{os}-{arch}`, which a
 * copy not installed from a bundle uses to learn of the update.
 */
const PLATFORMS: ReadonlyArray<{ keys: readonly string[]; bundle: RegExp }> = [
  { keys: ['darwin-aarch64-app', 'darwin-aarch64'], bundle: /_aarch64\.app\.tar\.gz$/ },
  { keys: ['darwin-x86_64-app', 'darwin-x86_64'], bundle: /_x64\.app\.tar\.gz$/ },
  { keys: ['linux-x86_64-appimage', 'linux-x86_64'], bundle: /_amd64\.AppImage$/ },
  { keys: ['linux-x86_64-deb'], bundle: /_amd64\.deb$/ },
  { keys: ['linux-x86_64-rpm'], bundle: /\.x86_64\.rpm$/ },
  // The release notes point Windows users to the setup .exe first.
  { keys: ['windows-x86_64-nsis', 'windows-x86_64'], bundle: /_x64-setup\.exe$/ },
  { keys: ['windows-x86_64-msi'], bundle: /_x64_[A-Za-z-]+\.msi$/ },
];

interface Platform {
  signature: string;
  url: string;
}

export function manifest(
  repository: string,
  tag: string,
  assets: readonly string[],
  signature: (asset: string) => string | undefined,
  date: Date,
  pubkey?: string,
): { version: string; notes: string; pub_date: string; platforms: Record<string, Platform> } {
  const version = tag.replace(/^v/, '');
  // `picos_0.2.0_…` and the RPM's `picos-0.2.0-1…`: never a bundle of another version.
  const ofVersion = assets.filter((name) => name.includes(`_${version}_`) || name.includes(`-${version}-`));
  const platforms: Record<string, Platform> = {};
  const problems: string[] = [];
  for (const { keys, bundle } of PLATFORMS) {
    const found = ofVersion.filter((name) => bundle.test(name));
    if (found.length !== 1) {
      problems.push(`${keys[0]}: ${found.length === 0 ? 'no bundle' : `several bundles (${found.join(', ')})`}`);
      continue;
    }
    const name = found[0]!;
    const text = signature(`${name}.sig`);
    if (!text) {
      problems.push(`${keys[0]}: no signature for ${name}`);
      continue;
    }
    if (pubkey && !verifyMinisignSignature(text, pubkey)) {
      problems.push(`${keys[0]}: signature for ${name} does not match updater pubkey`);
      continue;
    }
    const url = `https://github.com/${repository}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(name)}`;
    for (const key of keys) platforms[key] = { signature: text, url };
  }
  if (problems.length > 0) throw new Error(`The release ${tag} is incomplete:\n  ${problems.join('\n  ')}`);
  return {
    version,
    notes: `https://github.com/${repository}/releases/tag/${tag}`,
    pub_date: date.toISOString(),
    platforms,
  };
}

// Run as a script, not imported.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [tag, assetList, signatureDir, output] = process.argv.slice(2);
  const repository = process.env.GITHUB_REPOSITORY;
  if (!tag || !assetList || !signatureDir || !output || !repository) {
    console.error(
      'Usage: GITHUB_REPOSITORY=owner/repo bun tool/release/updater-manifest.ts <tag> <asset-names> <signature-dir> <output>',
    );
    process.exit(2);
  }
  const assets = readFileSync(assetList, 'utf8').split(/\r?\n/).filter(Boolean);
  const signature = (name: string): string | undefined => {
    try {
      return readFileSync(join(signatureDir, name), 'utf8');
    } catch {
      return undefined;
    }
  };
  const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
  const tauriConf = JSON.parse(readFileSync(join(repoRoot, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8')) as {
    plugins?: { updater?: { pubkey?: string } };
  };
  const pubkey = tauriConf.plugins?.updater?.pubkey;
  if (!pubkey) {
    console.error('Missing plugins.updater.pubkey in app/src-tauri/tauri.conf.json');
    process.exit(1);
  }
  try {
    const written = manifest(repository, tag, assets, signature, new Date(), pubkey);
    writeFileSync(output, `${JSON.stringify(written, null, 2)}\n`);
    console.log(`Wrote ${output}: picos ${written.version} for ${Object.keys(written.platforms).join(', ')}.`);
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
