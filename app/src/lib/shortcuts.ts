/**
 * Every action the keyboard and the command palette can trigger, with its
 * default shortcuts (DESIGN.md §7.5). Users can rebind any of them; their
 * choices arrive as `overrides` (`Settings.shortcuts`).
 *
 * A chord is a string such as `Mod+Shift+C`: modifiers in the order `Mod`,
 * `Ctrl`, `Alt`, `Shift`, then one key. `Mod` is ⌘ on macOS and Ctrl
 * elsewhere; `Ctrl` appears only on macOS, where it is a separate key.
 * Letters are uppercase; other keys use `KeyboardEvent.key` names
 * (`ArrowRight`, `Delete`, `Space`), and symbols are the character typed, so
 * `?` needs no `Shift`.
 */
import type { MessageKey } from './i18n/index.svelte';
import { isMac, offersOcr, offersPhotosPicker, offersUpscale, platform } from './platform';

export type ActionId =
  | 'open'
  | 'openPhotos'
  | 'previous'
  | 'next'
  | 'first'
  | 'last'
  | 'zoomIn'
  | 'zoomOut'
  | 'fit'
  | 'actualSize'
  | 'rotateRight'
  | 'rotateLeft'
  | 'flipHorizontal'
  | 'flipVertical'
  | 'compare'
  | 'playLivePhoto'
  | 'videoPrevFrame'
  | 'videoNextFrame'
  | 'videoSlower'
  | 'videoFaster'
  | 'videoMute'
  | 'videoLoop'
  | 'fullscreen'
  | 'slideshow'
  | 'info'
  | 'filmstrip'
  | 'copyImage'
  | 'copyPath'
  | 'reveal'
  | 'trash'
  | 'commandPalette'
  | 'settings'
  | 'shortcuts'
  | 'customizeTitleBar'
  | 'about'
  | 'checkUpdates'
  | 'edit'
  | 'undo'
  | 'redo'
  | 'crop'
  | 'resize'
  | 'annotate'
  | 'adjust'
  | 'watermark'
  | 'export'
  | 'exportLiveVideo'
  | 'exportVideoFrame'
  | 'save'
  | 'removeMetadata'
  | 'screenshot'
  | 'scanQr'
  | 'createQr'
  | 'pickColor'
  | 'extractPalette'
  | 'recognizeText'
  | 'upscale'
  | 'stitch'
  | 'batch'
  | 'makePdf'
  | 'pin'
  | 'releasePins'
  | 'closePins';

export type ActionGroup = 'file' | 'navigate' | 'view' | 'edit' | 'tools' | 'window';

export interface ActionSpec {
  id: ActionId;
  label: MessageKey;
  group: ActionGroup;
  /** Default chords; the first is the one shown in tooltips and menus. */
  keys: readonly string[];
}

function revealLabel(): MessageKey {
  if (isMac) return 'action.revealFinder';
  return platform === 'windows' ? 'action.revealExplorer' : 'action.revealFolder';
}

export const ACTIONS: readonly ActionSpec[] = [
  { id: 'open', label: 'action.open', group: 'file', keys: ['Mod+O'] },
  ...(offersPhotosPicker
    ? [{ id: 'openPhotos', label: 'action.openPhotos', group: 'file', keys: ['Mod+Shift+O'] } as const]
    : []),
  { id: 'copyImage', label: 'action.copyImage', group: 'file', keys: ['Mod+C'] },
  { id: 'copyPath', label: 'action.copyPath', group: 'file', keys: ['Mod+Shift+C'] },
  { id: 'reveal', label: revealLabel(), group: 'file', keys: [] },
  {
    id: 'trash',
    label: platform === 'windows' ? 'action.trashWindows' : 'action.trash',
    group: 'file',
    keys: [isMac ? 'Mod+Backspace' : 'Delete'],
  },
  { id: 'previous', label: 'viewer.previous', group: 'navigate', keys: ['ArrowLeft'] },
  { id: 'next', label: 'viewer.next', group: 'navigate', keys: ['ArrowRight'] },
  { id: 'first', label: 'action.first', group: 'navigate', keys: ['Home'] },
  { id: 'last', label: 'action.last', group: 'navigate', keys: ['End'] },
  { id: 'slideshow', label: 'action.slideshow', group: 'navigate', keys: ['S'] },
  { id: 'zoomIn', label: 'viewer.zoomIn', group: 'view', keys: ['+', '='] },
  { id: 'zoomOut', label: 'viewer.zoomOut', group: 'view', keys: ['-'] },
  { id: 'fit', label: 'action.fit', group: 'view', keys: ['0'] },
  { id: 'actualSize', label: 'viewer.actualSize', group: 'view', keys: ['1'] },
  { id: 'rotateRight', label: 'action.rotateRight', group: 'view', keys: ['R'] },
  { id: 'rotateLeft', label: 'action.rotateLeft', group: 'view', keys: ['Shift+R'] },
  { id: 'flipHorizontal', label: 'action.flipHorizontal', group: 'view', keys: ['H'] },
  { id: 'flipVertical', label: 'action.flipVertical', group: 'view', keys: ['V'] },
  { id: 'compare', label: 'action.compare', group: 'view', keys: [] },
  { id: 'playLivePhoto', label: 'action.playLivePhoto', group: 'view', keys: ['Space'] },
  { id: 'videoPrevFrame', label: 'action.videoPrevFrame', group: 'view', keys: [','] },
  { id: 'videoNextFrame', label: 'action.videoNextFrame', group: 'view', keys: ['.'] },
  { id: 'videoSlower', label: 'action.videoSlower', group: 'view', keys: ['['] },
  { id: 'videoFaster', label: 'action.videoFaster', group: 'view', keys: [']'] },
  { id: 'videoMute', label: 'action.videoMute', group: 'view', keys: ['M'] },
  { id: 'videoLoop', label: 'action.videoLoop', group: 'view', keys: ['L'] },
  { id: 'edit', label: 'action.edit', group: 'edit', keys: ['E'] },
  { id: 'undo', label: 'action.undo', group: 'edit', keys: ['Mod+Z'] },
  { id: 'redo', label: 'action.redo', group: 'edit', keys: ['Mod+Shift+Z'] },
  { id: 'crop', label: 'action.crop', group: 'edit', keys: ['C'] },
  { id: 'resize', label: 'action.resize', group: 'edit', keys: ['Mod+Alt+I'] },
  { id: 'annotate', label: 'action.annotate', group: 'edit', keys: ['A'] },
  // Preview's Adjust Color… key, as resize takes its Adjust Size… key.
  { id: 'adjust', label: 'action.adjust', group: 'edit', keys: ['Mod+Alt+C'] },
  // W for watermark, as C crops and A annotates.
  { id: 'watermark', label: 'action.watermark', group: 'edit', keys: ['W'] },
  { id: 'export', label: 'action.export', group: 'file', keys: ['Mod+Shift+S'] },
  { id: 'exportLiveVideo', label: 'action.exportLiveVideo', group: 'file', keys: [] },
  { id: 'exportVideoFrame', label: 'action.exportVideoFrame', group: 'file', keys: [] },
  { id: 'save', label: 'action.save', group: 'file', keys: ['Mod+S'] },
  { id: 'removeMetadata', label: 'action.removeMetadata', group: 'file', keys: [] },
  { id: 'screenshot', label: 'action.screenshot', group: 'tools', keys: ['Mod+Shift+X'] },
  { id: 'scanQr', label: 'action.scanQr', group: 'tools', keys: [] },
  { id: 'createQr', label: 'action.createQr', group: 'tools', keys: [] },
  // Photoshop's and Figma's eyedropper key is I, the info panel's here; Shift+I
  // is the key Photoshop steps through its eyedropper tools with.
  { id: 'pickColor', label: 'action.pickColor', group: 'tools', keys: ['Shift+I'] },
  { id: 'extractPalette', label: 'action.extractPalette', group: 'tools', keys: [] },
  // Hidden where OCR cannot be downloaded (DESIGN.md §6.8).
  ...(offersOcr
    ? [{ id: 'recognizeText', label: 'action.recognizeText', group: 'tools', keys: ['Mod+Shift+T'] } as const]
    : []),
  ...(offersUpscale ? [{ id: 'upscale', label: 'action.upscale', group: 'tools', keys: [] } as const] : []),
  { id: 'stitch', label: 'action.stitch', group: 'tools', keys: [] },
  { id: 'batch', label: 'action.batch', group: 'tools', keys: [] },
  { id: 'makePdf', label: 'action.makePdf', group: 'tools', keys: [] },
  { id: 'pin', label: 'action.pin', group: 'tools', keys: [] },
  { id: 'releasePins', label: 'action.releasePins', group: 'tools', keys: [] },
  { id: 'closePins', label: 'action.closePins', group: 'tools', keys: [] },
  { id: 'info', label: 'action.info', group: 'window', keys: ['I'] },
  { id: 'filmstrip', label: 'action.filmstrip', group: 'window', keys: ['T'] },
  { id: 'fullscreen', label: 'action.fullscreen', group: 'window', keys: ['F'] },
  { id: 'commandPalette', label: 'action.commandPalette', group: 'window', keys: ['Mod+K'] },
  { id: 'settings', label: 'action.settings', group: 'window', keys: ['Mod+,'] },
  { id: 'shortcuts', label: 'action.shortcuts', group: 'window', keys: ['?'] },
  { id: 'customizeTitleBar', label: 'action.customizeTitleBar', group: 'window', keys: [] },
  { id: 'about', label: 'action.about', group: 'window', keys: [] },
  { id: 'checkUpdates', label: 'action.checkUpdates', group: 'window', keys: [] },
];

export type ShortcutOverrides = Readonly<Record<string, string | null>>;

export function actionSpec(id: ActionId): ActionSpec {
  const spec = ACTIONS.find((action) => action.id === id);
  if (!spec) throw new Error(`unknown action ${id}`);
  return spec;
}

/** The chords bound to `id`: the user's one override, none, or the defaults. */
export function bindings(id: ActionId, overrides: ShortcutOverrides): readonly string[] {
  if (!Object.hasOwn(overrides, id)) return actionSpec(id).keys;
  const chord = overrides[id];
  return chord ? [chord] : [];
}

/** The action `chord` triggers, if any. */
export function actionFor(chord: string, overrides: ShortcutOverrides): ActionId | null {
  return ACTIONS.find((action) => bindings(action.id, overrides).includes(chord))?.id ?? null;
}

/** Another action already bound to `chord`, which rebinding `id` to it would take over. */
export function conflictFor(
  chord: string,
  id: ActionId,
  overrides: ShortcutOverrides,
): ActionId | null {
  const owner = actionFor(chord, overrides);
  return owner === id ? null : owner;
}

const MODIFIER_KEYS: Record<string, true> = {
  Shift: true,
  Control: true,
  Alt: true,
  Meta: true,
  AltGraph: true,
  CapsLock: true,
  Fn: true,
  Dead: true,
  Unidentified: true,
};

/** The chord a key press makes, or null for a modifier pressed on its own. */
export function chordFromEvent(event: KeyboardEvent): string | null {
  if (MODIFIER_KEYS[event.key]) return null;
  // Option changes the character typed on macOS (⌥R is ®), so letters and
  // digits come from the physical key there.
  let key = event.key;
  if (event.altKey && /^(Key[A-Z]|Digit\d)$/.test(event.code)) key = event.code.slice(-1);
  if (key === ' ') key = 'Space';
  if (key === 'Esc') key = 'Escape';
  const letter = /^[a-z]$/i.test(key);
  const named = key.length > 1;

  const parts: string[] = [];
  if (isMac ? event.metaKey : event.ctrlKey) parts.push('Mod');
  if (isMac && event.ctrlKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  // A symbol already reflects Shift (`?` is Shift+/ on many layouts).
  if (event.shiftKey && (letter || named)) parts.push('Shift');
  parts.push(letter ? key.toUpperCase() : key);
  return parts.join('+');
}

/** A chord's modifiers and its key, which may itself be `+`, as in `+` and `Mod++`. */
function splitChord(chord: string): { modifiers: string[]; key: string } {
  const plus = chord === '+' || chord.endsWith('++');
  const modifiers = (plus ? chord.slice(0, -1) : chord).split('+').filter(Boolean);
  const key = plus ? '+' : (modifiers.pop() ?? '');
  return { modifiers, key };
}

/**
 * The key press `chord` stands for, which `chordFromEvent` reads back as `chord`. The OS gives a press of the
 * system-wide screenshot shortcut to that shortcut, not to the page, even with picos in front; picos hands the page
 * this press in its place (DESIGN.md §6.5).
 */
export function chordKeyInit(chord: string): KeyboardEventInit {
  const { modifiers, key } = splitChord(chord);
  const has = (modifier: string) => modifiers.includes(modifier);
  return {
    key: key === 'Space' ? ' ' : key,
    code: /^[A-Z]$/.test(key) ? `Key${key}` : /^\d$/.test(key) ? `Digit${key}` : '',
    metaKey: isMac && has('Mod'),
    ctrlKey: isMac ? has('Ctrl') : has('Mod'),
    altKey: has('Alt'),
    shiftKey: has('Shift'),
    bubbles: true,
    cancelable: true,
  };
}

const MAC_KEYS: Record<string, string> = {
  Mod: '⌘',
  Ctrl: '⌃',
  Alt: '⌥',
  Shift: '⇧',
  Backspace: '⌫',
  Delete: '⌦',
  Enter: '↩',
  Escape: '⎋',
};

const KEY_NAMES: Record<string, string> = {
  ArrowLeft: '←',
  ArrowRight: '→',
  ArrowUp: '↑',
  ArrowDown: '↓',
  Escape: 'Esc',
  '-': '−',
};

/** How a chord is shown: `⇧⌘C` on macOS, `Ctrl+Shift+C` elsewhere. */
export function chordLabel(chord: string): string {
  const { modifiers: parts, key } = splitChord(chord);
  const modifiers = parts.map((part) => (isMac ? (MAC_KEYS[part] ?? part) : part === 'Mod' ? 'Ctrl' : part));
  const shownKey = (isMac ? MAC_KEYS[key] : undefined) ?? KEY_NAMES[key] ?? key;
  if (isMac) {
    // Apple's order: ⌃ ⌥ ⇧ ⌘.
    const order = ['⌃', '⌥', '⇧', '⌘'];
    modifiers.sort((a, b) => order.indexOf(a) - order.indexOf(b));
    return modifiers.join('') + shownKey;
  }
  return [...modifiers, shownKey].join('+');
}

/** The label of the first chord bound to `id`, or undefined when it has none. */
export function shortcutLabel(id: ActionId, overrides: ShortcutOverrides): string | undefined {
  const [first] = bindings(id, overrides);
  return first === undefined ? undefined : chordLabel(first);
}

/** Whether the platform's primary modifier (⌘ on macOS, Ctrl elsewhere) is held. */
export function hasMod(event: KeyboardEvent | MouseEvent | WheelEvent): boolean {
  return isMac ? event.metaKey : event.ctrlKey;
}
