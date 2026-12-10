// Generates app/src/features/about/third-party-notices.json, the notices the
// About sheet lists (DESIGN.md §10.5):
//
// - every Rust crate built into picos for the release targets, with the
//   license texts cargo-about finds in it (tool/notices/about.toml);
// - every npm package with code or files in the UI bundle, as Vite's own
//   build of the UI includes them;
// - what both leave out: the Inter TTFs picos-core embeds and the annotate
//   stage loads, and the WebView2 loader Windows builds link.
//
//   bun tool/notices/generate.ts           writes the file (`bun run notices`)
//   bun tool/notices/generate.ts --check   fails if the file is out of date
//                                          (`bun run check:notices`)
//
// It needs cargo-about (`cargo install --locked cargo-about@0.9.3 --features
// cli`) and every crate downloaded (`cargo fetch --locked`). It runs offline,
// so the file depends on Cargo.lock, bun.lock, and the repository alone.

import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { build, type Plugin } from 'vite';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const OUTPUT = join(ROOT, 'app', 'src', 'features', 'about', 'third-party-notices.json');
/** Another version may word or find license texts differently. */
const CARGO_ABOUT = '0.9.3';

/** The kinds, in the order the file and the About sheet list them. */
const KINDS = ['font', 'library', 'npm', 'crate'] as const;
type Kind = (typeof KINDS)[number];

/** One component as the file lists it; `texts` index the file's `texts`. */
interface Component {
  name: string;
  version: string;
  kind: Kind;
  /** The SPDX expression the component declares. */
  license: string;
  texts: number[];
}

type Draft = Omit<Component, 'texts'> & { texts: string[] };

/**
 * The bundled fonts: Inter Regular and SemiBold, which picos-core embeds for
 * annotations and watermarks (DESIGN.md §6.4) and the annotate stage loads.
 */
const INTER_DIR = 'crates/picos-core/assets/fonts';
const INTER_FILES = ['Inter-Regular.ttf', 'Inter-SemiBold.ttf'];

/**
 * Windows builds statically link Microsoft's WebView2LoaderStatic.lib, which
 * webview2-com-sys ships from the WebView2 SDK (its update-bindings tool pins
 * the SDK version); the file is byte-identical to the SDK package's. The
 * SDK's LICENSE.txt is tool/notices/WebView2-LICENSE.txt.
 */
const WEBVIEW2 = { crate: 'webview2-com-sys', crateVersion: '0.39.1', sdk: '1.0.3800.47' };

/** npm packages whose own files need help, each for the reason given. */
const NPM_FIXES: Record<string, { license?: string; end?: string; crate?: string }> = {
  // The modulepreload polyfill Vite adds to the bundle is Vite's own code.
  // LICENSE.md goes on with the licenses of what Vite's CLI bundles, none of
  // which reaches the app.
  vite: { end: '# Licenses of bundled dependencies' },
  // package.json names no license; LICENSE is the MIT license.
  'svelte-toolbelt': { license: 'MIT' },
  // These hold LICENSE.spdx alone, no license text. Each is built from the
  // same plugin folder as its Rust crate, under the same license.
  '@tauri-apps/plugin-dialog': { crate: 'tauri-plugin-dialog' },
  '@tauri-apps/plugin-opener': { crate: 'tauri-plugin-opener' },
};

/** License files in a package folder (not `LICENSE.spdx`, which is metadata). */
const LICENSE_FILE = /^(licen[cs]e|copying|notice)([-_.][\w.-]*)?$/i;

/** One text as the file stores it: LF line ends, no BOM, no trailing blank lines. */
function normalize(text: string): string {
  return text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').trimEnd();
}

function slash(path: string): string {
  return path.replaceAll('\\', '/');
}

function compare(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Orders versions by their numbers (0.9 before 0.10), then as text. */
function compareVersions(a: string, b: string): number {
  const left = a.split(/(\d+)/);
  const right = b.split(/(\d+)/);
  for (let i = 0; i < Math.min(left.length, right.length); i++) {
    const x = left[i] ?? '';
    const y = right[i] ?? '';
    const order = i % 2 === 1 ? Number(x) - Number(y) || compare(x, y) : compare(x, y);
    if (order !== 0) return order;
  }
  return left.length - right.length;
}

interface AboutOutput {
  crates: { package: { id: string; name: string; version: string }; license: string }[];
  licenses: { text: string; used_by: { crate: { id: string } }[] }[];
}

/** The crates cargo-about finds for the release targets, with their texts. */
function crates(): Draft[] {
  const version = spawnSync('cargo', ['about', '--version'], { cwd: ROOT, encoding: 'utf8' });
  if (version.error || version.status !== 0 || !version.stdout.includes(` ${CARGO_ABOUT}`)) {
    throw new Error(
      `cargo-about ${CARGO_ABOUT} is needed (found: ${version.stdout?.trim() || 'none'}); install it with ` +
        `\`cargo install --locked cargo-about@${CARGO_ABOUT} --features cli\`.`,
    );
  }
  // cargo-about refuses to write JSON to a pipe on Windows, so it goes
  // through a file.
  const temp = mkdtempSync(join(tmpdir(), 'picos-notices-'));
  let about: AboutOutput;
  try {
    const output = join(temp, 'crates.json');
    const config = join('tool', 'notices', 'about.toml');
    const args = ['about', 'generate', '--format', 'json', '--workspace', '--frozen', '--fail', '-c', config];
    const result = spawnSync('cargo', [...args, '-o', output], { cwd: ROOT, stdio: 'inherit' });
    if (result.error) throw result.error;
    if (result.status !== 0) {
      throw new Error('cargo about failed; if crates are missing, run `cargo fetch --locked` first.');
    }
    about = JSON.parse(readFileSync(output, 'utf8')) as AboutOutput;
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
  const texts = new Map<string, string[]>();
  for (const license of about.licenses) {
    for (const user of license.used_by) {
      const list = texts.get(user.crate.id) ?? [];
      list.push(normalize(license.text));
      texts.set(user.crate.id, list);
    }
  }
  return about.crates.map(({ package: pkg, license }) => {
    const found = texts.get(pkg.id);
    if (!found) throw new Error(`cargo-about found no license text for ${pkg.name} ${pkg.version}.`);
    return { name: pkg.name, version: pkg.version, kind: 'crate', license, texts: found };
  });
}

/**
 * The files the UI bundle is made of: each module with code in it (CSS
 * counts, though its JavaScript is empty), and the source of each asset.
 * Virtual modules keep their `\0` prefix.
 */
async function bundledFiles(): Promise<Set<string>> {
  const files = new Set<string>();
  let root = ROOT;
  const collect: Plugin = {
    name: 'picos:notices',
    configResolved(config) {
      root = config.root;
    },
    generateBundle(_options, bundle) {
      for (const output of Object.values(bundle)) {
        if (output.type === 'asset') {
          for (const name of output.originalFileNames) files.add(resolve(root, name));
          continue;
        }
        for (const [id, module] of Object.entries(output.modules)) {
          const path = id.split('?')[0] ?? id;
          if (module.renderedLength > 0 || path.endsWith('.css')) files.add(path);
        }
      }
    },
  };
  await build({
    configFile: join(ROOT, 'vite.config.ts'),
    logLevel: 'error',
    build: { write: false, emptyOutDir: false },
    plugins: [collect],
  });
  return files;
}

/** The license files of the package in `dir`, by name. */
function licenseTexts(dir: string): string[] {
  return readdirSync(dir)
    .filter((name) => LICENSE_FILE.test(name) && !name.toLowerCase().endsWith('.spdx'))
    .sort(compare)
    .map((name) => normalize(readFileSync(join(dir, name), 'utf8')));
}

/** The npm packages in the UI bundle, with their texts. */
async function packages(rustCrates: readonly Draft[]): Promise<Draft[]> {
  const files = await bundledFiles();
  const dirs = new Set<string>();
  const known = new Set(INTER_FILES.map((name) => `${INTER_DIR}/${name}`));
  for (const file of files) {
    if (file.startsWith('\0')) {
      // `\0vite/modulepreload-polyfill.js`: code the package `vite` adds.
      dirs.add(join(ROOT, 'node_modules', file.slice(1).split('/')[0] ?? ''));
      continue;
    }
    const path = slash(file);
    const at = path.lastIndexOf('/node_modules/');
    if (at >= 0) {
      const rest = path.slice(at + '/node_modules/'.length).split('/');
      const name = rest[0]?.startsWith('@') ? rest.slice(0, 2).join('/') : (rest[0] ?? '');
      dirs.add(path.slice(0, at + '/node_modules/'.length) + name);
      continue;
    }
    // Files under app/ are picos's own (the UI, its icon); third-party
    // files elsewhere in the repository need a notice here.
    const inRepo = slash(relative(ROOT, file));
    if (known.has(inRepo) || inRepo.startsWith('app/')) continue;
    throw new Error(`The UI bundle includes ${inRepo}: add its notice to tool/notices/generate.ts.`);
  }

  const unused = new Set(Object.keys(NPM_FIXES));
  const drafts: Draft[] = [];
  for (const dir of dirs) {
    if (!existsSync(join(dir, 'package.json'))) throw new Error(`No package.json in ${dir}.`);
    const manifest = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')) as {
      name: string;
      version: string;
      license?: string | { type: string };
    };
    const fix = NPM_FIXES[manifest.name];
    unused.delete(manifest.name);
    const declared = typeof manifest.license === 'object' ? manifest.license.type : manifest.license;
    const license = fix?.license ?? declared;
    if (!license) throw new Error(`${manifest.name} declares no license: add it to NPM_FIXES.`);
    let texts = licenseTexts(dir);
    if (fix?.crate) {
      const crate = rustCrates.find((candidate) => candidate.name === fix.crate);
      if (!crate) throw new Error(`${manifest.name} takes its text from ${fix.crate}, which is not built in.`);
      texts = crate.texts;
    }
    if (fix?.end) {
      const end = fix.end;
      texts = texts.map((text) => {
        const at = text.indexOf(end);
        if (at < 0) throw new Error(`${manifest.name}'s license no longer contains “${end}”.`);
        return normalize(text.slice(0, at));
      });
    }
    if (texts.length === 0) throw new Error(`${manifest.name} has no license file: add it to NPM_FIXES.`);
    drafts.push({ name: manifest.name, version: manifest.version, kind: 'npm', license, texts });
  }
  if (unused.size > 0) throw new Error(`NPM_FIXES names packages no longer bundled: ${[...unused].join(', ')}.`);
  return drafts;
}

/** A TrueType font's version, from its `name` table (`Version 4.001;git-…` → `4.001`). */
function fontVersion(path: string): string {
  const data = readFileSync(path);
  const tables = data.readUInt16BE(4);
  for (let table = 0; table < tables; table++) {
    const record = 12 + 16 * table;
    if (data.toString('latin1', record, record + 4) !== 'name') continue;
    const start = data.readUInt32BE(record + 8);
    const count = data.readUInt16BE(start + 2);
    const strings = start + data.readUInt16BE(start + 4);
    for (let index = 0; index < count; index++) {
      const entry = start + 6 + 12 * index;
      // Windows platform (3), Unicode BMP (1), the version string (name ID 5): UTF-16BE.
      if (data.readUInt16BE(entry) !== 3 || data.readUInt16BE(entry + 2) !== 1) continue;
      if (data.readUInt16BE(entry + 6) !== 5) continue;
      const offset = strings + data.readUInt16BE(entry + 10);
      const bytes = Buffer.from(data.subarray(offset, offset + data.readUInt16BE(entry + 8))).swap16();
      const version = /^Version ([\d.]+)/.exec(bytes.toString('utf16le'))?.[1];
      if (version) return version;
    }
  }
  throw new Error(`${path} has no version in its name table.`);
}

/** The fonts and native code outside crates and packages. */
function assets(rustCrates: readonly Draft[]): Draft[] {
  const versions = new Set(INTER_FILES.map((name) => fontVersion(join(ROOT, INTER_DIR, name))));
  if (versions.size !== 1) throw new Error(`The Inter TTFs differ in version: ${[...versions].join(', ')}.`);
  const sys = rustCrates.find((crate) => crate.name === WEBVIEW2.crate);
  if (sys?.version !== WEBVIEW2.crateVersion) {
    throw new Error(
      `${WEBVIEW2.crate} is ${sys?.version ?? 'gone'} now: update WEBVIEW2 in tool/notices/generate.ts and ` +
        `WebView2-LICENSE.txt to the WebView2 SDK it bundles.`,
    );
  }
  return [
    {
      name: 'Inter',
      version: [...versions][0] ?? '',
      kind: 'font',
      license: 'OFL-1.1',
      texts: [normalize(readFileSync(join(ROOT, INTER_DIR, 'Inter-LICENSE.txt'), 'utf8'))],
    },
    {
      name: 'Microsoft.Web.WebView2',
      version: WEBVIEW2.sdk,
      kind: 'library',
      license: 'BSD-3-Clause',
      texts: [normalize(readFileSync(join(ROOT, 'tool', 'notices', 'WebView2-LICENSE.txt'), 'utf8'))],
    },
  ];
}

/** The file's text: one component and one license text per line, for readable diffs. */
function serialize(drafts: Draft[]): string {
  drafts.sort(
    (a, b) =>
      KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) ||
      compare(a.name.toLowerCase(), b.name.toLowerCase()) ||
      compare(a.name, b.name) ||
      compareVersions(a.version, b.version),
  );
  const texts: string[] = [];
  const index = new Map<string, number>();
  const components: Component[] = drafts.map((draft) => ({
    ...draft,
    texts: [...new Set(draft.texts)].map((text) => {
      let at = index.get(text);
      if (at === undefined) {
        at = texts.push(text) - 1;
        index.set(text, at);
      }
      return at;
    }),
  }));
  const lines = (items: readonly unknown[]): string => items.map((item) => `    ${JSON.stringify(item)}`).join(',\n');
  return `{\n  "components": [\n${lines(components)}\n  ],\n  "texts": [\n${lines(texts)}\n  ]\n}\n`;
}

const check = process.argv.includes('--check');
const rustCrates = crates();
const text = serialize([...assets(rustCrates), ...(await packages(rustCrates)), ...rustCrates]);
const name = slash(relative(ROOT, OUTPUT));
if (check) {
  const current = existsSync(OUTPUT) ? readFileSync(OUTPUT, 'utf8') : '';
  if (current !== text) {
    console.error(`${name} is out of date: run \`bun run notices\` and commit the result.`);
    // What changed, so a failed CI run says which dependency moved.
    const keys = (file: string): Set<string> => {
      if (!file) return new Set();
      const { components } = JSON.parse(file) as { components: Component[] };
      return new Set(components.map((component) => `${component.name} ${component.version} (${component.kind})`));
    };
    const before = keys(current);
    const after = keys(text);
    for (const key of before) if (!after.has(key)) console.error(`  - ${key}`);
    for (const key of after) if (!before.has(key)) console.error(`  + ${key}`);
    process.exit(1);
  }
  console.log(`${name} is up to date.`);
} else {
  writeFileSync(OUTPUT, text);
  const { components, texts } = JSON.parse(text) as { components: Component[]; texts: string[] };
  const size = Buffer.byteLength(text);
  console.log(`Wrote ${name}: ${components.length} components, ${texts.length} license texts, ${size} bytes.`);
}
