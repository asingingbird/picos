import { afterEach, describe, expect, it, vi } from 'vitest';

import type * as ShortcutsModule from './shortcuts';

type Shortcuts = typeof ShortcutsModule;

/** The module as it behaves on `platform`, which it reads once at load. */
async function on(
  platform: 'macos' | 'windows',
  extra: { photosPicker?: boolean } = {},
): Promise<Shortcuts> {
  vi.resetModules();
  vi.stubGlobal('window', { __PICOS__: { platform, ...extra } });
  vi.stubGlobal('navigator', { languages: ['en-US'] });
  vi.stubGlobal('document', { documentElement: {} });
  return import('./shortcuts');
}

function key(init: Partial<KeyboardEvent>): KeyboardEvent {
  return {
    key: '',
    code: '',
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...init,
  } as KeyboardEvent;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('chordFromEvent', () => {
  it('names modifiers in a fixed order with Mod as Ctrl on Windows', async () => {
    const { chordFromEvent } = await on('windows');
    expect(chordFromEvent(key({ key: 'c', ctrlKey: true, shiftKey: true }))).toBe('Mod+Shift+C');
    expect(chordFromEvent(key({ key: 'ArrowRight' }))).toBe('ArrowRight');
    expect(chordFromEvent(key({ key: ' ' }))).toBe('Space');
    expect(chordFromEvent(key({ key: 'Shift', shiftKey: true }))).toBeNull();
  });

  it('keeps Shift for letters but not for the symbol it typed', async () => {
    const { chordFromEvent } = await on('windows');
    expect(chordFromEvent(key({ key: 'R', shiftKey: true }))).toBe('Shift+R');
    expect(chordFromEvent(key({ key: '?', shiftKey: true }))).toBe('?');
    expect(chordFromEvent(key({ key: '+', shiftKey: true }))).toBe('+');
  });

  it('uses ⌘ as Mod on macOS, Control on its own, and the physical key under Option', async () => {
    const { chordFromEvent } = await on('macos');
    expect(chordFromEvent(key({ key: 'o', metaKey: true }))).toBe('Mod+O');
    expect(chordFromEvent(key({ key: 'f', metaKey: true, ctrlKey: true }))).toBe('Mod+Ctrl+F');
    expect(chordFromEvent(key({ key: '®', code: 'KeyR', altKey: true }))).toBe('Alt+R');
  });
});

describe('chordKeyInit', () => {
  it('makes the key press chordFromEvent reads back as the chord', async () => {
    const chords = ['Mod+Shift+X', 'Mod+Alt+C', 'Alt+5', 'Shift+R', 'Mod+Space', 'F8', '?', 'Mod++', '+'];
    for (const platform of ['windows', 'macos'] as const) {
      const { chordFromEvent, chordKeyInit } = await on(platform);
      for (const chord of chords) expect(chordFromEvent(key(chordKeyInit(chord)))).toBe(chord);
    }
    const mac = await on('macos');
    expect(mac.chordFromEvent(key(mac.chordKeyInit('Mod+Ctrl+F')))).toBe('Mod+Ctrl+F');
  });
});

describe('chordLabel', () => {
  it('follows each platform’s convention', async () => {
    const windows = await on('windows');
    expect(windows.chordLabel('Mod+Shift+C')).toBe('Ctrl+Shift+C');
    expect(windows.chordLabel('ArrowLeft')).toBe('←');
    expect(windows.chordLabel('Mod++')).toBe('Ctrl++');
    const mac = await on('macos');
    expect(mac.chordLabel('Mod+Shift+C')).toBe('⇧⌘C');
    expect(mac.chordLabel('Mod+Alt+Ctrl+F')).toBe('⌃⌥⌘F');
    expect(mac.chordLabel('Mod+Backspace')).toBe('⌘⌫');
  });

  it('shows a chord whose key is + with that key', async () => {
    const windows = await on('windows');
    expect(windows.chordLabel('+')).toBe('+');
    expect(windows.chordLabel('Shift++')).toBe('Shift++');
    expect(windows.chordLabel('Mod+Alt++')).toBe('Ctrl+Alt++');
    expect(windows.shortcutLabel('zoomIn', {})).toBe('+');
    const mac = await on('macos');
    expect(mac.chordLabel('+')).toBe('+');
    expect(mac.chordLabel('Mod++')).toBe('⌘+');
    expect(mac.chordLabel('Mod+Shift++')).toBe('⇧⌘+');
  });
});

describe('bindings', () => {
  it('uses the defaults until the user overrides or removes a shortcut', async () => {
    const { actionFor, bindings, conflictFor } = await on('windows');
    expect(bindings('zoomIn', {})).toEqual(['+', '=']);
    expect(actionFor('=', {})).toBe('zoomIn');

    const overrides = { zoomIn: 'Z', slideshow: null };
    expect(bindings('zoomIn', overrides)).toEqual(['Z']);
    expect(actionFor('=', overrides)).toBeNull();
    expect(actionFor('Z', overrides)).toBe('zoomIn');
    expect(actionFor('S', overrides)).toBeNull();

    expect(conflictFor('R', 'flipHorizontal', {})).toBe('rotateRight');
    expect(conflictFor('R', 'rotateRight', {})).toBeNull();
  });

  it('gives every action a unique default shortcut', async () => {
    const { ACTIONS } = await on('windows');
    const chords = ACTIONS.flatMap((action) => action.keys);
    expect(new Set(chords).size).toBe(chords.length);
  });

  it('offers openPhotos with a unique shortcut only when photosPicker is true', async () => {
    const without = await on('macos');
    expect(without.ACTIONS.some((action) => action.id === 'openPhotos')).toBe(false);

    const enabled = await on('macos', { photosPicker: true });
    const openPhotos = enabled.ACTIONS.find((action) => action.id === 'openPhotos');
    expect(openPhotos?.keys).toEqual(['Mod+Shift+O']);
    const chords = enabled.ACTIONS.flatMap((action) => action.keys);
    expect(new Set(chords).size).toBe(chords.length);
  });
});
