// Builds the end-to-end test binary, writes the fixtures, and runs one
// WebdriverIO run per launch in launches.ts, each with a fresh profile.
// `bun run test:e2e` runs this with Node, which also runs WebdriverIO.

import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { writeFixtures } from './fixtures.ts';
import { ENV, LAUNCHES, ROOT, TARGET_DIR } from './launches.ts';

const WDIO = join(ROOT, 'node_modules', '@wdio', 'cli', 'bin', 'wdio.js');

/** Runs a command in the repository root and returns its exit code. */
function run(command: string, args: string[], env: NodeJS.ProcessEnv): number {
  const result = spawnSync(command, args, { cwd: ROOT, env, stdio: 'inherit' });
  if (result.error) throw result.error;
  return result.status ?? 1;
}

function seconds(since: number): string {
  return `${((performance.now() - since) / 1000).toFixed(1)} s`;
}

/**
 * Removes `path`. On Windows, WebView2's browser processes outlive the app
 * the service kills for a moment and keep files in the profile open until
 * they exit, so a failed attempt is retried for up to 15 s.
 */
async function remove(path: string): Promise<void> {
  for (let attempt = 1; ; attempt++) {
    try {
      rmSync(path, { recursive: true, force: true });
      return;
    } catch (error) {
      if (attempt === 30) throw error;
      await sleep(500);
    }
  }
}

// `bun run test:e2e palette trash` runs only the launches named.
const only = process.argv.slice(2);
const unknown = only.filter((name) => !LAUNCHES.some((launch) => launch.name === name));
if (unknown.length > 0) {
  console.error(`No launch named ${unknown.join(', ')} in e2e/launches.ts.`);
  process.exit(2);
}
const launches = only.length > 0 ? LAUNCHES.filter((launch) => only.includes(launch.name)) : LAUNCHES;

// The test build gets an identifier of its own, which keys the single-instance
// lock: otherwise, with a picos already open (the user's, or another build's),
// each launch would hand its file to that window and exit.
const tauriConfig: unknown = JSON.parse(
  readFileSync(join(ROOT, 'app', 'src-tauri', 'tauri.conf.json'), 'utf8'),
);
if (!(tauriConfig && typeof tauriConfig === 'object' && 'identifier' in tauriConfig)) {
  throw new Error('app/src-tauri/tauri.conf.json has no identifier.');
}
const testConfig = JSON.stringify({ identifier: `${String(tauriConfig.identifier)}.e2e` });

const started = performance.now();
const built = run(
  'bun',
  ['tauri', 'build', '--debug', '--no-bundle', '--features', 'e2e', '--config', testConfig],
  { ...process.env, CARGO_TARGET_DIR: TARGET_DIR },
);
if (built !== 0) {
  console.error('The end-to-end test build failed.');
  process.exit(built);
}
console.log(`Built the test binary in ${seconds(started)}.`);

// The embedded WebDriver server listens on the loopback interface, which a
// proxy from HTTP_PROXY (honored by WebdriverIO) cannot reach.
const noProxy = [process.env.NO_PROXY ?? process.env.no_proxy, '127.0.0.1', 'localhost']
  .filter(Boolean)
  .join(',');

const scratch = mkdtempSync(join(tmpdir(), 'picos-e2e-'));
const results: Array<{ name: string; passed: boolean; time: string }> = [];
try {
  const fixtures = JSON.stringify(writeFixtures(join(scratch, 'fixtures')));
  for (const launch of launches) {
    const launchStarted = performance.now();
    const status = run(process.execPath, [WDIO, 'run', join('e2e', 'wdio.conf.ts')], {
      ...process.env,
      NO_PROXY: noProxy,
      [ENV.launch]: launch.name,
      [ENV.fixtures]: fixtures,
      [ENV.profile]: mkdtempSync(join(scratch, `profile-${launch.name}-`)),
    });
    results.push({ name: launch.name, passed: status === 0, time: seconds(launchStarted) });
  }
} finally {
  try {
    await remove(scratch);
  } catch (error) {
    console.warn(`Could not remove ${scratch}: ${String(error)}`);
  }
}

console.log('\nEnd-to-end launches:');
for (const { name, passed, time } of results) {
  console.log(`  ${passed ? 'passed' : 'FAILED'}  ${name} (${time})`);
}
console.log(`Total ${seconds(started)}.`);
process.exitCode = results.every(({ passed }) => passed) ? 0 : 1;
