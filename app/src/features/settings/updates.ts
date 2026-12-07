/**
 * Update checks (DESIGN.md §8.3). On first run picos asks whether it may
 * check; with consent it asks GitHub once per launch for the latest release
 * and offers a newer one in a toast that opens the release page. Failures
 * stay silent: the next launch tries again.
 */
import { getVersion } from '@tauri-apps/api/app';
import { openUrl } from '@tauri-apps/plugin-opener';
import { mount, unmount } from 'svelte';

import { t } from '../../lib/i18n/index.svelte';
import { settings } from '../../lib/settings.svelte';
import { showToast } from '../../lib/toast.svelte';
import { LATEST_RELEASE_API, newerRelease } from './release';
import UpdatePrompt from './UpdatePrompt.svelte';

/** Startup comes first: the question and the check wait this long. */
const PROMPT_DELAY_MS = 1500;
const CHECK_DELAY_MS = 4000;
const REQUEST_TIMEOUT_MS = 10_000;

let started = false;
let checked = false;
let checkTimer: ReturnType<typeof setTimeout> | undefined;
let promptTimer: ReturnType<typeof setTimeout> | undefined;
let prompt: Record<string, unknown> | undefined;

async function check(): Promise<void> {
  checked = true;
  checkTimer = undefined;
  try {
    const response = await fetch(LATEST_RELEASE_API, {
      headers: { Accept: 'application/vnd.github+json' },
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
    if (!response.ok) return;
    const release = newerRelease(await response.json(), await getVersion());
    if (!release) return;
    showToast(t('update.available', { version: release.version }), {
      action: { label: t('update.view'), run: () => void openUrl(release.url) },
    });
  } catch {
    // Offline, rate-limited, or blocked: say nothing; the next launch tries again.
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
