import { describe, expect, it } from 'vitest';

import { followReducedMotion, milliseconds, type MotionSource } from './motion';

/** A root element that records `data-reduce-motion`. */
function fakeRoot() {
  const root = {
    reduced: false,
    toggleAttribute(name: string, force?: boolean) {
      expect(name).toBe('data-reduce-motion');
      root.reduced = force ?? !root.reduced;
      return root.reduced;
    },
  };
  return root;
}

/** The OS's setting: `native` as picos reads it on macOS, `matches` as the webview's media query has it. */
function fakeSource(native: boolean | undefined, matches: boolean) {
  const nativeListeners: ((reduce: boolean) => void)[] = [];
  const mediaListeners: ((event: { matches: boolean }) => void)[] = [];
  const source: MotionSource = {
    native,
    onNativeChange: (apply) => void nativeListeners.push(apply),
    media: () => ({
      matches,
      addEventListener: (_type: string, listener: (event: { matches: boolean }) => void) =>
        void mediaListeners.push(listener),
    }) as unknown as MediaQueryList,
  };
  return {
    source,
    sendNative: (reduce: boolean) => nativeListeners.forEach((apply) => apply(reduce)),
    changeMedia: (reduce: boolean) => mediaListeners.forEach((listener) => listener({ matches: reduce })),
  };
}

describe('followReducedMotion', () => {
  it('follows the setting picos reads on macOS, not the media query that stops following it', () => {
    const root = fakeRoot();
    const os = fakeSource(true, false);
    followReducedMotion(root, os.source);
    expect(root.reduced).toBe(true);

    os.sendNative(false);
    expect(root.reduced).toBe(false);
    os.changeMedia(true);
    expect(root.reduced).toBe(false);
    os.sendNative(true);
    expect(root.reduced).toBe(true);
  });

  it('follows the media query where picos sends no setting', () => {
    const root = fakeRoot();
    const os = fakeSource(undefined, true);
    followReducedMotion(root, os.source);
    expect(root.reduced).toBe(true);

    os.changeMedia(false);
    expect(root.reduced).toBe(false);
  });
});

describe('milliseconds', () => {
  it('reads a motion token in the units the minified CSS gives', () => {
    expect(milliseconds('.2s')).toBe(200);
    expect(milliseconds(' 0.3s')).toBe(300);
    expect(milliseconds('80ms')).toBe(80);
    expect(milliseconds('0ms')).toBe(0);
  });
});
