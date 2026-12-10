/**
 * The title bar's buttons (DESIGN.md §7.2): the tools the user put on each
 * side of the title, in order, chosen in Customize Title Bar. Only the ⋯
 * menu is fixed.
 */
import type { ActionId } from './shortcuts';

export interface TitleBarLayout {
  leading: ActionId[];
  trailing: ActionId[];
}

export type TitleBarSide = keyof TitleBarLayout;

/** Every action the title bar can hold, in the order the shelf lists them. */
export const BAR_TOOLS: readonly ActionId[] = [
  'open',
  'copyImage',
  'copyPath',
  'reveal',
  'trash',
  'export',
  'save',
  'removeMetadata',
  'compare',
  'slideshow',
  'fullscreen',
  'filmstrip',
  'info',
  'rotateLeft',
  'rotateRight',
  'flipHorizontal',
  'flipVertical',
  'edit',
  'undo',
  'redo',
  'crop',
  'resize',
  'annotate',
  'adjust',
  'watermark',
  'screenshot',
  'scanQr',
  'scanScreenQr',
  'scanClipboardQr',
  'createQr',
  'recognizeText',
  'pickColor',
  'pickScreenColor',
  'extractPalette',
  'upscale',
  'stitch',
  'makePdf',
  'batch',
  'pin',
  'commandPalette',
  'settings',
];

/** The bar until the user changes it (owner, 2026-12-10). */
export const DEFAULT_TITLE_BAR: Readonly<TitleBarLayout> = {
  leading: ['open', 'screenshot', 'scanQr', 'recognizeText'],
  trailing: ['copyImage', 'trash', 'commandPalette', 'edit', 'info'],
};

type Stored = Readonly<{ leading: readonly string[]; trailing: readonly string[] }>;

/**
 * The bar `stored` describes, or the default one while it is null: tools
 * this system offers (`offered`: Recognize Text and AI upscale are missing
 * on some Macs), each once.
 */
export function barLayout(stored: Stored | null, offered: (id: ActionId) => boolean): TitleBarLayout {
  const source = stored ?? DEFAULT_TITLE_BAR;
  const seen = new Set<string>();
  const keep = (ids: readonly string[]): ActionId[] =>
    ids.filter((id): id is ActionId => {
      if (seen.has(id) || !(BAR_TOOLS as readonly string[]).includes(id) || !offered(id as ActionId)) return false;
      seen.add(id);
      return true;
    });
  return { leading: keep(source.leading), trailing: keep(source.trailing) };
}

/** The tools this system offers that are not in the bar, in the shelf's order. */
export function shelfTools(layout: TitleBarLayout, offered: (id: ActionId) => boolean): ActionId[] {
  return BAR_TOOLS.filter((id) => offered(id) && !layout.leading.includes(id) && !layout.trailing.includes(id));
}

export function removeTool(layout: TitleBarLayout, id: ActionId): TitleBarLayout {
  return {
    leading: layout.leading.filter((other) => other !== id),
    trailing: layout.trailing.filter((other) => other !== id),
  };
}

/** `layout` with `id` taken from wherever it was and put at `index` of `side`. */
export function placeTool(layout: TitleBarLayout, id: ActionId, side: TitleBarSide, index: number): TitleBarLayout {
  const without = removeTool(layout, id);
  const tools = [...without[side]];
  tools.splice(Math.max(0, Math.min(index, tools.length)), 0, id);
  return { ...without, [side]: tools };
}

/**
 * `id` moved one place toward the end (`by` 1) or the start (-1) of the
 * bar, crossing the title from one side's inner end to the other's; at
 * either outer end it stays.
 */
export function stepTool(layout: TitleBarLayout, id: ActionId, by: -1 | 1): TitleBarLayout {
  const side: TitleBarSide = layout.leading.includes(id) ? 'leading' : 'trailing';
  const next = layout[side].indexOf(id) + by;
  if (side === 'leading' && next === layout.leading.length) return placeTool(layout, id, 'trailing', 0);
  if (side === 'trailing' && next === -1) return placeTool(layout, id, 'leading', layout.leading.length);
  if (next < 0 || next >= layout[side].length) return layout;
  return placeTool(layout, id, side, next);
}
