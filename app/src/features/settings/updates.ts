/**
 * Update checks (DESIGN.md §8.3, §10.4). On first run picos asks whether it
 * may check; with consent it asks the latest GitHub release once per launch
 * whether it is newer, through the updater in Rust, and offers it in a
 * toast. An installed copy installs it from the update sheet; a build run
 * from source opens the release page instead. Automatic checks stay silent
 * when they fail: the next launch tries again.
 */
import { openUrl } from '@tauri-apps/plugin-opener';
import { mount, unmount } from 'svelte';

import { t } from '../../lib/i18n/index.svelte';
import { api, errorKind, type AvailableUpdate } from '../../lib/ipc/api';
import { settings } from '../../lib/settings.svelte';
import { showToast } from '../../lib/toast.svelte';
import { RELEASES_PAGE } from './release';
import UpdatePrompt from './UpdatePrompt.svelte';

/** Startup comes first: the question and the check wait this long. */
const PROMPT_DELAY_MS = 1500;
const CHECK_DELAY_MS = 4000;

let started = false;
let checked = false;
let checkTimer: ReturnType<typeof setTimeout> | undefined;
let promptTimer: ReturnType<typeof setTimeout> | undefined;
let prompt: Record<string, unknown> | undefined;
/** Opens the update sheet for a release; the App sets it once it is mounted. */
let openSheet: ((update: AvailableUpdate) => void) | undefined;

/** Lets the toast and the palette open the App's update sheet. */
export function onInstallRequested(open: (update: AvailableUpdate) => void): void {
  openSheet = open;
}

/** Offers `update`: installs it from the sheet if picos can, else opens the release page. */
export function offerUpdate(update: AvailableUpdate): void {
  if (update.installable && openSheet) {
    openSheet(update);
  } else {
    void openUrl(`${RELEASES_PAGE}/latest`);
  }
}

function announce(update: AvailableUpdate): void {
  showToast(t('update.available', { version: update.version }), {
    action: {
      label: t(update.installable ? 'update.install' : 'update.view'),
      run: () => offerUpdate(update),
    },
  });
}

async function check(): Promise<void> {
  checked = true;
  checkTimer = undefined;
  try {
    const update = await api.updateCheck();
    if (update) announce(update);
  } catch {
    // Offline, rate-limited, or blocked: say nothing; the next launch tries again.
  }
}

/**
 * Checks now because the user asked (the palette's "Check for Updates"),
 * and says what it found: that picos is up to date, that GitHub could not
 * be reached, or that the check could not run here (on macOS, a copy
 * started through a symbolic link, which the updater refuses), with the
 * release page.
 */
export async function checkNow(): Promise<void> {
  try {
    const update = await api.updateCheck();
    if (update) announce(update);
    else showToast(t('update.upToDate'));
  } catch (error) {
    if (errorKind(error) === 'offline') {
      showToast(t('update.checkFailed'));
    } else {
      showToast(t('update.checkError'), {
        action: { label: t('update.view'), run: () => void openUrl(`${RELEASES_PAGE}/latest`) },
      });
    }
  }
}

function scheduleCheck(delayMs: number): void {
  if (checked || checkTimer !== undefined) return;
  checkTimer = setTimeout(() => void check(), delayMs);
}

function closePrompt(): void {
  clearTimeout(promptTimer);
  promptTimer = undefined;
  if (prompt) void unmount(prompt);
  prompt = undefined;
}

/**
 * Saves whether picos may check for updates (the first-run question and
 * Settings ▸ General). Turning checks on checks now unless this launch has.
 */
export function setUpdateChecks(enabled: boolean): void {
  settings.update({ updateChecks: enabled });
  closePrompt();
  if (enabled) {
    scheduleCheck(0);
  } else {
    clearTimeout(checkTimer);
    checkTimer = undefined;
  }
}

/** Asks the first-run question, or checks a few seconds from now. The App calls it once, after startup. */
export function startUpdateChecks(): void {
  if (started) return;
  started = true;
  const enabled = settings.value.updateChecks;
  if (enabled === null) {
    promptTimer = setTimeout(() => {
      promptTimer = undefined;
      prompt = mount(UpdatePrompt, { target: document.body, props: { onanswer: setUpdateChecks } });
    }, PROMPT_DELAY_MS);
  } else if (enabled) {
    scheduleCheck(CHECK_DELAY_MS);
  }
}
