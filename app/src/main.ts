import '@fontsource-variable/inter';
import './lib/design/tokens.css';
import './lib/design/base.css';

import { getCurrentWindow } from '@tauri-apps/api/window';
import { mount } from 'svelte';

import App from './App.svelte';
import CaptureOverlay from './features/capture/CaptureOverlay.svelte';
import PinWindow from './features/pin/PinWindow.svelte';
import { setLanguage } from './lib/i18n/index.svelte';
import { api } from './lib/ipc/api';
import { followReducedMotion } from './lib/motion';

// Right-click does nothing in picos for now (DESIGN.md §7.2): the webview's
// page menu (Back, Reload, Print, ...) never shows, in any window, and a pin
// draws its own. Editable text fields keep the system's Cut, Copy, and Paste.
const TEXT_INPUTS = new Set(['text', 'search', 'number', 'url', 'email', 'password', 'tel']);
window.addEventListener('contextmenu', (event) => {
  const target = event.target;
  const field =
    target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && TEXT_INPUTS.has(target.type));
  const editable =
    (field && !target.readOnly && !target.disabled) || (target instanceof HTMLElement && target.isContentEditable);
  if (!editable) event.preventDefault();
});

// Reduced motion follows the OS's setting in every window, also when it
// changes while picos runs (DESIGN.md §7.6).
followReducedMotion();

/**
 * The language chosen in Settings, which a pin or a capture overlay reads
 * once as it opens; the main window follows every change (`App.svelte`).
 */
async function useChosenLanguage(): Promise<void> {
  try {
    setLanguage((await api.getSettings()).language);
  } catch {
    // Fall back to system locale so CaptureOverlay and PinWindow always mount (#48).
  }
}

// One bundle for every window: the capture overlays (`capture.rs`) are
// named `capture-S-N`, the pins (`pin.rs`) `pin-N`.
const target = document.getElementById('app')!;
const label = getCurrentWindow().label;
if (label.startsWith('capture-')) {
  await useChosenLanguage();
  mount(CaptureOverlay, { target });
} else if (label.startsWith('pin-')) {
  // A pin's page is see-through around and behind its image.
  document.documentElement.classList.add('pin-window');
  await useChosenLanguage();
  mount(PinWindow, { target });
} else {
  mount(App, { target });
}
