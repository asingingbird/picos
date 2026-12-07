// WebdriverIO config for one launch of picos (see launches.ts). Run the suite
// with `bun run test:e2e`, which sets the environment this file reads.

import { join } from 'node:path';

import type { TauriCapabilities } from '@wdio/tauri-service';

import {
  APP_BINARY,
  currentFixtures,
  currentLaunch,
  ENV,
  LOG_DIR,
  requireEnv,
} from './launches.ts';

const launch = currentLaunch();
const logDir = join(LOG_DIR, launch.name);

const app: TauriCapabilities = {
  browserName: 'tauri',
  'tauri:options': { application: APP_BINARY, args: launch.args(currentFixtures()) },
};

export const config: WebdriverIO.Config = {
  runner: 'local',
  specs: [launch.spec],
  // One app, one session: the embedded server lives inside the app.
  maxInstances: 1,
  capabilities: [app],
  services: [
    [
      '@wdio/tauri-service',
      {
        // The embedded server (tauri-plugin-wdio-webdriver, the app's `e2e`
        // feature) on every OS: the only free provider on macOS, and on
        // Windows and Linux it needs no tauri-driver, msedgedriver, or
        // WebKitWebDriver.
        driverProvider: 'embedded',
        // Never the user's settings, recent files, or thumbnail cache.
        env: { [ENV.profile]: requireEnv(ENV.profile) },
        captureBackendLogs: true,
        logDir,
      },
    ],
  ],
  outputDir: logDir,
  logLevel: 'warn',
  // Linux without a display: WebdriverIO starts Xvfb for the run. Ignored on
  // other OSes and when DISPLAY or WAYLAND_DISPLAY is set.
  displayServer: 'xvfb',
  framework: 'mocha',
  mochaOpts: { ui: 'bdd', timeout: 60_000 },
  reporters: ['spec'],
  waitforTimeout: 10_000,
  // Before element commands the service asks @wdio/tauri-plugin which window
  // has focus, and picos doesn't load that plugin, so each command would wait
  // out its 5 s timeout. Switching windows explicitly turns that check off;
  // picos has one window. (Runs after the service's `before`, which this
  // depends on; `before` hooks run concurrently.)
  beforeSuite: async () => {
    await browser.switchToWindow(await browser.getWindowHandle());
  },
};
