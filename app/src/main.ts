import '@fontsource-variable/inter';
import './lib/design/tokens.css';
import './lib/design/base.css';

import { getCurrentWindow } from '@tauri-apps/api/window';
import { mount } from 'svelte';

import App from './App.svelte';
import CaptureOverlay from './features/capture/CaptureOverlay.svelte';

// One bundle for every window: the capture overlays (`capture.rs`) are named `capture-N`.
const target = document.getElementById('app')!;
if (getCurrentWindow().label.startsWith('capture-')) mount(CaptureOverlay, { target });
else mount(App, { target });
