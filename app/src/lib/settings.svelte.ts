/**
 * The user's settings (DESIGN.md §5.7). Rust stores them (`get_settings`,
 * `set_settings`); this store holds the current values, saves every change,
 * and applies the appearance settings to the document and the window.
 */
import { getCurrentWindow } from '@tauri-apps/api/window';

import { api, type Accent, type CanvasColor, type Settings } from './ipc/api';

export const DEFAULT_SETTINGS: Settings = {
  language: 'system',
  theme: 'system',
  accent: 'blue',
  canvas: 'auto',
  uiScale: 1,
  updateChecks: null,
  slideshowSeconds: 4,
  filmstrip: true,
  inspector: false,
  shortcuts: {},
  titleBar: null,
  trayIcon: true,
  lastOpenDir: null,
  lastSaveDir: null,
};

/** A resolved color scheme: what the `system` theme becomes. */
export type ColorScheme = 'light' | 'dark';

/** Apple's system colors for each accent, in the order macOS lists them. */
export const ACCENT_COLORS: Readonly<Record<Accent, Readonly<Record<ColorScheme, string>>>> = {
  blue: { light: '#007aff', dark: '#0a84ff' },
  purple: { light: '#af52de', dark: '#bf5af2' },
  pink: { light: '#ff2d55', dark: '#ff375f' },
  red: { light: '#ff3b30', dark: '#ff453a' },
  orange: { light: '#ff9500', dark: '#ff9f0a' },
  yellow: { light: '#ffcc00', dark: '#ffd60a' },
  green: { light: '#34c759', dark: '#30d158' },
  graphite: { light: '#8e8e93', dark: '#98989d' },
};

export const ACCENTS = Object.keys(ACCENT_COLORS) as readonly Accent[];

export const CANVAS_COLORS: readonly CanvasColor[] = ['auto', 'black', 'dark', 'light', 'checkerboard'];

/** UI scale steps offered in Settings (DESIGN.md §7.6: 90 to 130 %). */
export const UI_SCALES: readonly number[] = [0.9, 1, 1.1, 1.2, 1.3];

/** Relative luminance of a `#rrggbb` color (WCAG 2). */
function luminance(hex: string): number {
  const linear = (offset: number) => {
    const value = parseInt(hex.slice(offset, offset + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * linear(1) + 0.7152 * linear(3) + 0.0722 * linear(5);
}

/** WCAG 2 contrast ratio of two `#rrggbb` colors, from 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (light + 0.05) / (dark + 0.05);
}

/**
 * Text on an accent fill: white, as Apple draws it, unless white falls below
 * 3:1 on the accent itself; then black. `accentFillColor` then adjusts the
 * fill until that text reads at 4.5:1.
 */
export function onAccentColor(accent: string): string {
  return contrastRatio(accent, '#ffffff') >= 3 ? '#ffffff' : '#000000';
}

/** `from` moved a share `amount` (0 to 1) of the way to `to`, in sRGB. */
function mix(from: string, to: string, amount: number): string {
  const channel = (hex: string, offset: number) => parseInt(hex.slice(offset, offset + 2), 16);
  return `#${[1, 3, 5]
    .map((offset) => {
      const value = channel(from, offset) + (channel(to, offset) - channel(from, offset)) * amount;
      return Math.round(value).toString(16).padStart(2, '0');
    })
    .join('')}`;
}

/** `color`, moved toward `toward` in 1 % steps until it has `ratio` contrast with `background`. */
function readableOn(color: string, background: string, ratio: number, toward: string): string {
  for (let step = 0; step < 100; step++) {
    const candidate = mix(color, toward, step / 100);
    if (contrastRatio(candidate, background) >= ratio) return candidate;
  }
  return toward;
}

/** WCAG AA for body text. */
const TEXT_CONTRAST = 4.5;

/**
 * The darkest surface accent text sits on in each scheme: a hover fill over
 * a raised surface (tokens.css), such as Settings' selected tab.
 */
const TEXT_SURFACE: Record<ColorScheme, string> = { light: '#f2f2f2', dark: '#3a3a3c' };

/**
 * The accent as text, focus rings, and thin marks in `scheme`
 * (`--accent-text`): darkened in the light scheme, lightened in the dark
 * one, only as far as 4.5:1 on every surface needs.
 */
export function accentTextColor(accent: string, scheme: ColorScheme): string {
  return readableOn(accent, TEXT_SURFACE[scheme], TEXT_CONTRAST, scheme === 'light' ? '#000000' : '#ffffff');
}

/** The accent behind `onAccentColor` text (`--accent-fill`), adjusted until that text reads at 4.5:1. */
export function accentFillColor(accent: string): string {
  const text = onAccentColor(accent);
  return readableOn(accent, text, TEXT_CONTRAST, text === '#ffffff' ? '#000000' : '#ffffff');
}

/** Checkerboard squares behind transparent pixels, in screen pixels. */
const CHECKER_SQUARE = 8;
const CHECKER_COLORS: Record<ColorScheme, readonly [string, string]> = {
  light: ['#ffffff', '#e5e5ea'],
  dark: ['#3a3a3c', '#2c2c2e'],
};

/** The canvas `background` in `scheme`: a color, or a pattern for the checkerboard. */
export function canvasBackground(canvas: CanvasColor, scheme: ColorScheme): string {
  switch (canvas) {
    case 'auto':
      return scheme === 'dark' ? '#000000' : '#f5f5f7';
    case 'black':
      return '#000000';
    case 'dark':
      return '#1c1c1e';
    case 'light':
      return '#f5f5f7';
    case 'checkerboard': {
      const [a, b] = CHECKER_COLORS[scheme];
      const tile = `${CHECKER_SQUARE * 2}px`;
      return `repeating-conic-gradient(${a} 0 25%, ${b} 0 50%) 0 0 / ${tile} ${tile}`;
    }
  }
}

/**
 * The root CSS variables `tokens.css` reads for the appearance settings. The
 * theme itself is the root's `data-theme`, so `system` follows the OS in CSS.
 */
export function appearanceVars(
  settings: Pick<Settings, 'accent' | 'canvas' | 'uiScale'>,
): Record<string, string> {
  const accent = ACCENT_COLORS[settings.accent];
  return {
    '--accent-light': accent.light,
    '--accent-dark': accent.dark,
    '--accent-text-light': accentTextColor(accent.light, 'light'),
    '--accent-text-dark': accentTextColor(accent.dark, 'dark'),
    '--accent-fill-light': accentFillColor(accent.light),
    '--accent-fill-dark': accentFillColor(accent.dark),
    '--on-accent-light': onAccentColor(accent.light),
    '--on-accent-dark': onAccentColor(accent.dark),
    '--canvas-light': canvasBackground(settings.canvas, 'light'),
    '--canvas-dark': canvasBackground(settings.canvas, 'dark'),
    '--ui-scale': String(settings.uiScale),
  };
}

const APPEARANCE_KEYS = ['theme', 'accent', 'canvas', 'uiScale'] as const;

/** Changes saved within this long of each other are written once. */
export const SAVE_DELAY_MS = 300;

/** Where the settings come from and go to; tests pass their own. */
export interface SettingsBackend {
  read(): Promise<Settings>;
  write(settings: Settings): Promise<void>;
  /** Applies the theme, accent, canvas, and UI scale. */
  apply(settings: Settings): void;
  /** Runs `save` before the window closes, so the last change is never lost. */
  beforeClose(save: () => Promise<void>): void;
}

export class SettingsStore {
  readonly #backend: SettingsBackend;
  #value = $state.raw<Settings>(DEFAULT_SETTINGS);
  #loaded = $state(false);
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** The latest write; writes run one at a time, so an older one never lands last. */
  #saved: Promise<void> = Promise.resolve();
  /** Patches applied before `load()` resolved, re-applied on top of disk settings so they are never clobbered. */
  #preLoadPatch: Partial<Settings> = {};

  constructor(backend: SettingsBackend) {
    this.#backend = backend;
  }

  /** The current settings, the defaults until `load` finishes. Each change replaces the object. */
  get value(): Readonly<Settings> {
    return this.#value;
  }

  get loaded(): boolean {
    return this.#loaded;
  }

  /** Reads the stored settings and applies them. The App awaits it before showing the window. */
  async load(): Promise<void> {
    try {
      const fromDisk = await this.#backend.read();
      this.#value = Object.keys(this.#preLoadPatch).length > 0 ? { ...fromDisk, ...this.#preLoadPatch } : fromDisk;
    } catch (error) {
      console.error('picos: could not read the settings; using the defaults', error);
    }
    this.#preLoadPatch = {};
    this.#loaded = true;
    this.#backend.apply(this.#value);
    this.#backend.beforeClose(() => this.flush());
  }

  /** Applies `patch` at once and saves the whole settings shortly after. */
  update(patch: Partial<Settings>): void {
    const previous = this.#value;
    const next = { ...previous, ...patch };
    const keys = Object.keys(patch) as (keyof Settings)[];
    if (keys.every((key) => next[key] === previous[key])) return;
    if (!this.#loaded) this.#preLoadPatch = { ...this.#preLoadPatch, ...patch };
    this.#value = next;
    if (APPEARANCE_KEYS.some((key) => next[key] !== previous[key])) this.#backend.apply(next);
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), SAVE_DELAY_MS);
  }

  /** Writes a waiting change now; resolves once every change so far is written. */
  flush(): Promise<void> {
    if (this.#timer === undefined) return this.#saved;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    const snapshot = this.#value;
    // A failed write is healed by the next one: every write holds everything.
    this.#saved = this.#saved
      .then(() => this.#backend.write(snapshot))
      .catch((error: unknown) => console.error('picos: could not save the settings', error));
    return this.#saved;
  }
}

let windowTheme: Settings['theme'] | undefined;

/** Gives the document the theme, accent, and interface size of `settings`, as every window of picos with a panel shows them. */
export function applyAppearance(settings: Settings): void {
  const root = document.documentElement;
  root.dataset.theme = settings.theme;
  for (const [name, value] of Object.entries(appearanceVars(settings))) {
    root.style.setProperty(name, value);
  }
}

function applyToDocument(settings: Settings): void {
  applyAppearance(settings);
  if (settings.theme === windowTheme) return;
  windowTheme = settings.theme;
  // The Windows title bar and the macOS traffic lights follow the window's theme.
  void getCurrentWindow().setTheme(settings.theme === 'system' ? null : settings.theme);
}

export const settings = new SettingsStore({
  read: api.getSettings,
  write: api.setSettings,
  apply: applyToDocument,
  beforeClose: (save) => {
    // Tauri closes the window once the handler resolves.
    void getCurrentWindow().onCloseRequested(save);
  },
});
