/// <reference types="vitest/config" />
import { fileURLToPath } from 'node:url';

import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

// Set by `tauri dev` when developing against a device on the network.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  root: 'app/src',
  plugins: [svelte()],
  // Keep caches in the repository's node_modules, not under the source root.
  cacheDir: '../../node_modules/.vite',
  clearScreen: false,
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: 'ws', host, port: 1421 } : undefined,
    watch: { ignored: ['**/src-tauri/**'] },
  },
  build: {
    outDir: '../../dist',
    emptyOutDir: true,
    // WebView2 on Windows is evergreen Chromium. macOS 11 can run WebKit up
    // to Safari 16.6; WebKitGTK releases track the same engine.
    target: process.env.TAURI_ENV_PLATFORM === 'windows' ? 'chrome110' : 'safari16',
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
    // Vite's 500 kB warning is for pages fetched over a network. picos loads
    // its bundle from disk: the main chunk (about 710 kB, a third of it
    // bits-ui) starts in under 500 ms (DESIGN.md §8.1), and the
    // third-party notices (about 600 kB) already load only when the About
    // sheet asks. 1 MB still flags a chunk that doubles.
    chunkSizeWarningLimit: 1024,
  },
  test: {
    // The repository, not the UI's root: tool/ has tests of its own.
    dir: fileURLToPath(new URL('.', import.meta.url)),
    include: ['app/src/**/*.test.ts', 'tool/**/*.test.ts'],
  },
});
