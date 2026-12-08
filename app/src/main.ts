import '@fontsource-variable/inter';
import './lib/design/tokens.css';
import './lib/design/base.css';

import { getCurrentWindow } from '@tauri-apps/api/window';
import { mount } from 'svelte';

import App from './App.svelte';
import CaptureOverlay from './features/capture/CaptureOverlay.svelte';
import PinWindow from './features/pin/PinWindow.svelte';

// One bundle for every window: the capture overlays (`capture.rs`) are
// named `capture-N`, the pins (`pin.rs`) `pin-N`.
const target = document.getElementById('app')!;
const label = getCurrentWindow().label;
if (label.startsWith('capture-')) {
  mount(CaptureOverlay, { target });
} else if (label.startsWith('pin-')) {
  // A pin's page is see-through around and behind its image.
  document.documentElement.classList.add('pin-window');
  mount(PinWindow, { target });
} else {
  mount(App, { target });
}
