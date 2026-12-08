// The launches of picos the end-to-end tests make, and the environment that
// carries a launch from the runner (run.ts) to the WebdriverIO config and specs.

import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import type { Fixtures } from './fixtures.ts';

/** One launch of picos and the spec that drives it. */
export interface Launch {
  /** Names the launch in the output and selects it through `PICOS_E2E_LAUNCH`. */
  name: string;
  /** The spec file, relative to this folder. */
  spec: string;
  /** picos's command-line arguments. */
  args: (fixtures: Fixtures) => string[];
}

/**
 * The Tauri service starts the app once per WebdriverIO run, with fixed
 * arguments, and picos is a single-instance app, so each launch is a run of
 * its own (run.ts runs them one after another). Each spec gets a fresh app
 * and profile, so one feature's state never leaks into another's.
 */
export const LAUNCHES: readonly Launch[] = [
  {
    name: 'open-file',
    spec: 'specs/open-file.e2e.ts',
    args: (fixtures) => fixtures.folder.slice(0, 1),
  },
  { name: 'no-file', spec: 'specs/no-file.e2e.ts', args: () => [] },
  {
    name: 'damaged-file',
    spec: 'specs/damaged-file.e2e.ts',
    args: (fixtures) => [fixtures.damaged],
  },
  {
    name: 'filmstrip',
    spec: 'specs/filmstrip.e2e.ts',
    args: (fixtures) => fixtures.folder.slice(0, 1),
  },
  { name: 'inspector', spec: 'specs/inspector.e2e.ts', args: (fixtures) => [fixtures.camera] },
  {
    name: 'rotation',
    spec: 'specs/rotation.e2e.ts',
    args: (fixtures) => fixtures.folder.slice(0, 1),
  },
  {
    name: 'palette',
    spec: 'specs/palette.e2e.ts',
    args: (fixtures) => fixtures.folder.slice(0, 1),
  },
  { name: 'settings', spec: 'specs/settings.e2e.ts', args: () => [] },
  {
    name: 'shortcuts',
    spec: 'specs/shortcuts.e2e.ts',
    args: (fixtures) => fixtures.folder.slice(0, 1),
  },
  { name: 'trash', spec: 'specs/trash.e2e.ts', args: (fixtures) => fixtures.trash.slice(0, 1) },
  {
    name: 'animation',
    spec: 'specs/animation.e2e.ts',
    args: (fixtures) => fixtures.animation.slice(0, 1),
  },
  { name: 'avif', spec: 'specs/avif.e2e.ts', args: (fixtures) => [fixtures.avif] },
  {
    name: 'color-profile',
    spec: 'specs/color-profile.e2e.ts',
    args: (fixtures) => fixtures.colorProfile.slice(0, 1),
  },
  { name: 'wheel', spec: 'specs/wheel.e2e.ts', args: (fixtures) => [fixtures.large] },
  { name: 'edit', spec: 'specs/edit.e2e.ts', args: (fixtures) => [fixtures.edit] },
  { name: 'annotate', spec: 'specs/annotate.e2e.ts', args: (fixtures) => [fixtures.annotate] },
];

/** The repository root. */
export const ROOT = fileURLToPath(new URL('..', import.meta.url));

/**
 * Cargo's target directory for test builds. Kept apart from `target/` so a
 * normal debug build never replaces the test binary, nor the reverse.
 */
export const TARGET_DIR = join(ROOT, 'target', 'e2e');

/** The app binary `tauri build --debug --no-bundle --features e2e` writes. */
export const APP_BINARY = join(
  TARGET_DIR,
  'debug',
  process.platform === 'win32' ? 'picos.exe' : 'picos',
);

/** Where each launch's WebdriverIO and app logs go. */
export const LOG_DIR = join(TARGET_DIR, 'logs');

/** Environment variables run.ts sets for every WebdriverIO run. */
export const ENV = {
  launch: 'PICOS_E2E_LAUNCH',
  fixtures: 'PICOS_E2E_FIXTURES',
  /** Read by picos itself: its settings, recent files, and caches go here. */
  profile: 'PICOS_PROFILE_DIR',
} as const;

/** The value of a variable run.ts sets; fails when run some other way. */
export function requireEnv(name: string): string {
  const value = process.env[name];
  if (!value) {
    throw new Error(`${name} is not set. Run the end-to-end tests with \`bun run test:e2e\`.`);
  }
  return value;
}

/** The launch this WebdriverIO run is for. */
export function currentLaunch(): Launch {
  const name = requireEnv(ENV.launch);
  const launch = LAUNCHES.find((candidate) => candidate.name === name);
  if (!launch) throw new Error(`${ENV.launch}=${name} names no launch in e2e/launches.ts.`);
  return launch;
}

/** The fixtures run.ts wrote for this run. */
export function currentFixtures(): Fixtures {
  return JSON.parse(requireEnv(ENV.fixtures)) as Fixtures;
}
