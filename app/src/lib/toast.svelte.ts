/**
 * Short confirmations ("Copied", "Moved to Trash") and notices with one
 * action. One toast shows at a time; a newer one replaces it. The App
 * renders `toasts.current` with `lib/design/Toast.svelte`.
 */

import { api } from './ipc/api';
import { platform } from './platform';

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  message: string;
  action?: ToastAction;
}

const DEFAULT_DURATION_MS = 2400;
/** Toasts with an action stay long enough to reach the button. */
const ACTION_DURATION_MS = 8000;

let current = $state<Toast | null>(null);
let lastId = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

export const toasts = {
  get current(): Toast | null {
    return current;
  },
  dismiss(id: number): void {
    if (current?.id !== id) return;
    clearTimeout(timer);
    current = null;
  },
};

export function showToast(
  message: string,
  options: { action?: ToastAction; durationMs?: number } = {},
): void {
  clearTimeout(timer);
  const id = ++lastId;
  current = { id, message, action: options.action };
  const duration = options.durationMs ?? (options.action ? ACTION_DURATION_MS : DEFAULT_DURATION_MS);
  timer = setTimeout(() => toasts.dismiss(id), duration);
  // WebKitGTK sends nothing when the toast's live region changes, so on Linux the Rust side announces it.
  if (platform === 'linux') void api.announce(message).catch(() => {});
}
