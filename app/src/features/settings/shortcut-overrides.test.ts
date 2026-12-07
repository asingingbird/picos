import { describe, expect, it, vi } from 'vitest';

// `lib/platform.ts` reads the platform the Rust side injects.
vi.hoisted(() => {
  vi.stubGlobal('window', { __PICOS__: { platform: 'windows' } });
});

import { bindings } from '../../lib/shortcuts';
import { assign, isCustomized, takenFrom } from './shortcut-overrides';

describe('assign', () => {
  it('binds a free chord', () => {
    expect(takenFrom({}, 'open', 'Mod+P')).toEqual([]);
    expect(assign({}, 'open', 'Mod+P')).toEqual({ open: 'Mod+P' });
  });

  it('takes a chord from the action that had it', () => {
    expect(takenFrom({}, 'open', 'Mod+K')).toEqual([{ action: 'commandPalette', chord: 'Mod+K' }]);
    const next = assign({}, 'open', 'Mod+K');
    expect(next).toEqual({ open: 'Mod+K', commandPalette: null });
    expect(bindings('commandPalette', next)).toEqual([]);
  });

  it('leaves an action that loses one of two chords the other one', () => {
    expect(takenFrom({}, 'fit', '=')).toEqual([{ action: 'zoomIn', chord: '=' }]);
    const next = assign({}, 'fit', '=');
    expect(next).toEqual({ fit: '=', zoomIn: '+' });
    expect(bindings('zoomIn', next)).toEqual(['+']);
  });

  it('stores no override for a binding that equals the defaults', () => {
    expect(assign({ open: 'Mod+P' }, 'open', 'Mod+O')).toEqual({});
    expect(assign({}, 'reveal', null)).toEqual({});
  });

  it('removes and resets a binding', () => {
    const removed = assign({}, 'open', null);
    expect(removed).toEqual({ open: null });
    expect(isCustomized(removed, 'open')).toBe(true);
    expect(takenFrom(removed, 'open', undefined)).toEqual([]);
    expect(assign(removed, 'open', undefined)).toEqual({});
  });

  it('takes the defaults back from the action that has them when resetting', () => {
    const overrides = assign({}, 'open', 'Mod+K');
    expect(takenFrom(overrides, 'commandPalette', undefined)).toEqual([{ action: 'open', chord: 'Mod+K' }]);
    expect(assign(overrides, 'commandPalette', undefined)).toEqual({ open: null });
  });

  it('does not touch other overrides', () => {
    const overrides = { slideshow: 'P', info: null };
    expect(assign(overrides, 'open', 'Mod+P')).toEqual({ slideshow: 'P', info: null, open: 'Mod+P' });
  });
});
