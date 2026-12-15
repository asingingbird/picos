import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Settings } from './ipc/api';
import {
  ACCENT_COLORS,
  accentFillColor,
  accentTextColor,
  appearanceVars,
  canvasBackground,
  contrastRatio,
  DEFAULT_SETTINGS,
  onAccentColor,
  SAVE_DELAY_MS,
  SettingsStore,
} from './settings.svelte';

function fakeBackend(stored: Settings = DEFAULT_SETTINGS) {
  return {
    read: vi.fn(async () => stored),
    write: vi.fn(async (_settings: Settings) => {}),
    apply: vi.fn((_settings: Settings) => {}),
    beforeClose: vi.fn((_save: () => Promise<void>) => {}),
  };
}

describe('SettingsStore', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('holds the defaults until loaded, then the stored settings', async () => {
    const stored = { ...DEFAULT_SETTINGS, theme: 'dark' as const };
    const backend = fakeBackend(stored);
    const store = new SettingsStore(backend);
    expect(store.value).toEqual(DEFAULT_SETTINGS);
    expect(store.loaded).toBe(false);

    await store.load();
    expect(store.loaded).toBe(true);
    expect(store.value).toEqual(stored);
    expect(backend.apply).toHaveBeenCalledWith(stored);
    expect(backend.beforeClose).toHaveBeenCalledOnce();
  });

  it('preserves updates made before load() finishes', async () => {
    let resolveRead!: (settings: Settings) => void;
    const backend = fakeBackend();
    backend.read = vi.fn(
      () =>
        new Promise<Settings>((resolve) => {
          resolveRead = resolve;
        }),
    );
    const store = new SettingsStore(backend);
    const loading = store.load();
    store.update({ filmstrip: false });
    expect(store.value.filmstrip).toBe(false);

    resolveRead({ ...DEFAULT_SETTINGS, theme: 'dark', filmstrip: true });
    await loading;
    expect(store.value.theme).toBe('dark');
    expect(store.value.filmstrip).toBe(false);
  });

  it('keeps the defaults when the settings cannot be read', async () => {
    const backend = fakeBackend();
    backend.read.mockRejectedValueOnce(new Error('no IPC'));
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const store = new SettingsStore(backend);
    await store.load();
    expect(store.loaded).toBe(true);
    expect(store.value).toEqual(DEFAULT_SETTINGS);
    expect(backend.apply).toHaveBeenCalledWith(DEFAULT_SETTINGS);
  });

  it('applies a change at once and saves a burst of changes once, after the delay', async () => {
    const backend = fakeBackend();
    const store = new SettingsStore(backend);
    store.update({ accent: 'green' });
    expect(store.value.accent).toBe('green');
    expect(backend.apply).toHaveBeenLastCalledWith(expect.objectContaining({ accent: 'green' }));

    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS - 50);
    store.update({ slideshowSeconds: 10 });
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS - 1);
    expect(backend.write).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(backend.write).toHaveBeenCalledOnce();
    expect(backend.write).toHaveBeenCalledWith({ ...DEFAULT_SETTINGS, accent: 'green', slideshowSeconds: 10 });
  });

  it('applies the appearance only when an appearance setting changes', () => {
    const backend = fakeBackend();
    const store = new SettingsStore(backend);
    store.update({ filmstrip: false });
    expect(backend.apply).not.toHaveBeenCalled();
    store.update({ uiScale: 1.2 });
    expect(backend.apply).toHaveBeenCalledOnce();
  });

  it('ignores a change that changes nothing', async () => {
    const backend = fakeBackend();
    const store = new SettingsStore(backend);
    const before = store.value;
    store.update({ theme: DEFAULT_SETTINGS.theme });
    expect(store.value).toBe(before);
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 2);
    expect(backend.write).not.toHaveBeenCalled();
  });

  it('flush writes a waiting change now, and nothing when none is waiting', async () => {
    const backend = fakeBackend();
    const store = new SettingsStore(backend);
    await store.flush();
    expect(backend.write).not.toHaveBeenCalled();

    store.update({ inspector: true });
    await store.flush();
    expect(backend.write).toHaveBeenCalledWith(expect.objectContaining({ inspector: true }));
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 2);
    expect(backend.write).toHaveBeenCalledOnce();
  });

  it('flushes before the window closes', async () => {
    const backend = fakeBackend();
    const store = new SettingsStore(backend);
    await store.load();
    const [save] = backend.beforeClose.mock.calls[0]!;
    store.update({ theme: 'light' });
    await save();
    expect(backend.write).toHaveBeenCalledWith(expect.objectContaining({ theme: 'light' }));
  });

  it('starts a write only after the previous one finished, with the latest settings', async () => {
    const backend = fakeBackend();
    let finishFirst = () => {};
    backend.write.mockImplementationOnce(() => new Promise<void>((resolve) => (finishFirst = resolve)));
    const store = new SettingsStore(backend);

    store.update({ accent: 'red' });
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(backend.write).toHaveBeenCalledOnce();

    store.update({ accent: 'pink' });
    store.update({ accent: 'purple' });
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(backend.write).toHaveBeenCalledOnce();

    finishFirst();
    await vi.advanceTimersByTimeAsync(0);
    expect(backend.write).toHaveBeenCalledTimes(2);
    expect(backend.write).toHaveBeenLastCalledWith(expect.objectContaining({ accent: 'purple' }));
  });

  it('saves a change whose write failed with the next write', async () => {
    const backend = fakeBackend();
    backend.write.mockRejectedValueOnce(new Error('disk full'));
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    const store = new SettingsStore(backend);

    store.update({ canvas: 'black' });
    await store.flush();
    expect(error).toHaveBeenCalledOnce();

    store.update({ filmstrip: false });
    await store.flush();
    expect(backend.write).toHaveBeenLastCalledWith(
      expect.objectContaining({ canvas: 'black', filmstrip: false }),
    );
  });
});

describe('appearance', () => {
  it('computes WCAG contrast ratios', () => {
    expect(contrastRatio('#ffffff', '#000000')).toBeCloseTo(21, 5);
    expect(contrastRatio('#000000', '#ffffff')).toBeCloseTo(21, 5);
    expect(contrastRatio('#777777', '#777777')).toBe(1);
    // Apple's blue against white, as published by contrast checkers.
    expect(contrastRatio('#007aff', '#ffffff')).toBeCloseTo(4.02, 2);
  });

  it('draws white text on accents unless white is unreadable', () => {
    expect(onAccentColor(ACCENT_COLORS.blue.light)).toBe('#ffffff');
    expect(onAccentColor(ACCENT_COLORS.red.dark)).toBe('#ffffff');
    expect(onAccentColor(ACCENT_COLORS.yellow.light)).toBe('#000000');
    expect(onAccentColor(ACCENT_COLORS.orange.light)).toBe('#000000');
    expect(onAccentColor(ACCENT_COLORS.green.dark)).toBe('#000000');
  });

  it('gives every accent text with at least 3:1 contrast in both schemes', () => {
    for (const colors of Object.values(ACCENT_COLORS)) {
      for (const color of [colors.light, colors.dark]) {
        expect(contrastRatio(color, onAccentColor(color))).toBeGreaterThanOrEqual(3);
      }
    }
  });

  it('gives every accent text and focus rings that read at 4.5:1 on every surface', () => {
    // --bg, --surface, --surface-raised, and a hover fill over the last (tokens.css).
    const surfaces = { light: ['#ffffff', '#f5f5f7', '#f2f2f2'], dark: ['#1c1c1e', '#232325', '#2c2c2e', '#3a3a3c'] };
    for (const colors of Object.values(ACCENT_COLORS)) {
      for (const scheme of ['light', 'dark'] as const) {
        const text = accentTextColor(colors[scheme], scheme);
        for (const surface of surfaces[scheme]) expect(contrastRatio(text, surface)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it('keeps an accent that already reads as it is', () => {
    expect(accentTextColor(ACCENT_COLORS.yellow.dark, 'dark')).toBe(ACCENT_COLORS.yellow.dark);
    expect(accentFillColor(ACCENT_COLORS.yellow.light)).toBe(ACCENT_COLORS.yellow.light);
  });

  it('adjusts every accent fill until its text reads at 4.5:1', () => {
    for (const colors of Object.values(ACCENT_COLORS)) {
      for (const color of [colors.light, colors.dark]) {
        const fill = accentFillColor(color);
        expect(contrastRatio(fill, onAccentColor(color))).toBeGreaterThanOrEqual(4.5);
        // A fill changes only for an accent whose text fell short.
        if (fill !== color) expect(contrastRatio(color, onAccentColor(color))).toBeLessThan(4.5);
      }
    }
  });

  it('maps the canvas setting per scheme', () => {
    expect(canvasBackground('auto', 'light')).toBe('#f5f5f7');
    expect(canvasBackground('auto', 'dark')).toBe('#000000');
    expect(canvasBackground('black', 'light')).toBe('#000000');
    expect(canvasBackground('dark', 'light')).toBe('#1c1c1e');
    expect(canvasBackground('light', 'dark')).toBe('#f5f5f7');
    expect(canvasBackground('checkerboard', 'light')).toMatch(/^repeating-conic-gradient\(.+\/ 16px 16px$/);
    expect(canvasBackground('checkerboard', 'light')).not.toBe(canvasBackground('checkerboard', 'dark'));
  });

  it('maps the settings to the variables tokens.css reads', () => {
    expect(appearanceVars({ accent: 'purple', canvas: 'auto', uiScale: 1.3 })).toEqual({
      '--accent-light': '#af52de',
      '--accent-dark': '#bf5af2',
      '--accent-text-light': '#9a48c3',
      '--accent-text-dark': '#d085f5',
      '--accent-fill-light': '#a64ed3',
      '--accent-fill-dark': '#a64ed3',
      '--on-accent-light': '#ffffff',
      '--on-accent-dark': '#ffffff',
      '--canvas-light': '#f5f5f7',
      '--canvas-dark': '#000000',
      '--ui-scale': '1.3',
    });
  });
});
