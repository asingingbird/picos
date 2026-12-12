/**
 * The tray icon (DESIGN.md §5.3): Rust shows it (`tray.rs`) while the Settings switch is on, with a menu in the
 * language picos shows.
 */
import { t } from '../../lib/i18n/index.svelte';
import { api, type TrayLabels } from '../../lib/ipc/api';

/** The tray menu's labels in the language picos shows now. */
export function trayLabels(): TrayLabels {
  return {
    screenshot: t('action.screenshot'),
    scanScreenQr: t('action.scanScreenQr'),
    pickScreenColor: t('action.pickScreenColor'),
    show: t('tray.show'),
    open: t('action.open'),
    settings: t('action.settings'),
    quit: t('tray.quit'),
  };
}

/** Requests go one at a time, so an older one never lands last. */
let sent: Promise<void> = Promise.resolve();

/** Shows the tray icon with a menu of `labels`, or removes it for null. */
export function setTray(labels: TrayLabels | null): void {
  sent = sent
    .then(() => api.setTray(labels))
    .catch((error: unknown) => console.error('picos: could not set the tray icon', error));
}
