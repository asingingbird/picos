/**
 * The watermark tool's settings (DESIGN.md §6.10, "Watermark"): what the panel offers, the
 * operation they make, how a drag on the image moves the mark, and how the history names it.
 * Rust draws it (`picos_core::watermark`).
 */

import type { MessageKey } from '../../lib/i18n/index.svelte';
import type { Params } from '../../lib/i18n/format';
import type { Area, EditOp, Watermark, WatermarkCorner, WatermarkImage } from '../../lib/ipc/api';

/** Where a mark goes: a corner, the center, where a drag left it, or rows across the image. */
export type Position = WatermarkCorner | 'center' | 'free' | 'tiled';

/** A position the picker offers: any but where a drag left the mark. */
export type PickerPosition = Exclude<Position, 'free'>;

/** The positions in the order the picker lists them. */
export const POSITIONS: readonly PickerPosition[] = [
  'topLeft',
  'topRight',
  'center',
  'bottomLeft',
  'bottomRight',
  'tiled',
];

/** The operation the tool adds. */
export type WatermarkOp = Extract<EditOp, { kind: 'watermark' }>;

/** The sliders' settings. */
export type Setting = 'size' | 'opacity' | 'margin' | 'angle' | 'spacing';

/**
 * The range and step of each setting, as `picos_core::watermark` takes them: the size in
 * thousandths of the image's width, the margin and spacing in thousandths of its shorter side,
 * the opacity in percent, and the angle in degrees counterclockwise.
 */
export const RANGES: Readonly<Record<Setting, { min: number; max: number; step: number }>> = {
  size: { min: 20, max: 1000, step: 10 },
  opacity: { min: 1, max: 100, step: 1 },
  margin: { min: 0, max: 200, step: 10 },
  angle: { min: -45, max: 45, step: 1 },
  spacing: { min: 0, max: 500, step: 10 },
};

/** Longest text Rust takes, in characters. */
export const MAX_TEXT = 500;

export const WHITE = '#ffffff';
export const BLACK = '#000000';
/** Apple's system gray, red, and blue, as annotate's red and blue. */
export const GRAY = '#8e8e93';
export const RED = '#ff3b30';
export const BLUE = '#007aff';

export interface WatermarkSettings {
  content: 'text' | 'image';
  text: string;
  font: string;
  weight: 'regular' | 'bold';
  italic: boolean;
  /** `#rrggbb`. */
  color: string;
  shadow: boolean;
  /** The image chosen for an image mark, kept in memory by Rust. */
  image: WatermarkImage | null;
  position: Position;
  margin: number;
  /** Where a dragged (`free`) mark is centered, in thousandths of the image's width and height. */
  x: number;
  y: number;
  angle: number;
  spacing: number;
  /** How far dragged tiles moved from the image's center, in thousandths of its width and height. */
  offsetX: number;
  offsetY: number;
  size: number;
  opacity: number;
}

/** What the tool starts with: this year's copyright sign in white, with a shadow, bottom right. */
export function defaultSettings(year = new Date().getFullYear()): WatermarkSettings {
  return {
    content: 'text',
    text: `© ${year}`,
    font: 'Inter',
    weight: 'regular',
    italic: false,
    color: WHITE,
    shadow: true,
    image: null,
    position: 'bottomRight',
    margin: 30,
    x: 500,
    y: 500,
    angle: 30,
    spacing: 120,
    offsetX: 0,
    offsetY: 0,
    size: 250,
    opacity: 70,
  };
}

/** `value` as the whole number in range Rust takes for `setting`; anything else is the minimum. */
export function settingValue(setting: Setting, value: number): number {
  const { min, max } = RANGES[setting];
  if (!Number.isFinite(value)) return min;
  return Math.min(Math.max(Math.round(value), min), max);
}

/** The text as Rust takes it: one line (tabs and line breaks pasted in become spaces), at most `MAX_TEXT` characters. */
export function markText(text: string): string {
  return Array.from(text.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' '))
    .slice(0, MAX_TEXT)
    .join('');
}

/** Why the settings make no operation yet: no text, or no image chosen. */
export function problem(settings: WatermarkSettings): 'emptyText' | 'noImage' | null {
  if (settings.content === 'image') return settings.image ? null : 'noImage';
  return markText(settings.text).trim() ? null : 'emptyText';
}

/** The operation the settings make, or null while there is nothing to draw. */
export function watermarkOp(settings: WatermarkSettings): WatermarkOp | null {
  if (problem(settings)) return null;
  const { image } = settings;
  const mark: Watermark['mark'] =
    settings.content === 'image' && image
      ? { kind: 'image', key: image.key, name: image.name }
      : {
          kind: 'text',
          text: markText(settings.text),
          weight: settings.weight,
          color: settings.color,
          shadow: settings.shadow,
          ...(settings.font && settings.font !== 'Inter' ? { font: settings.font } : {}),
          ...(settings.italic ? { italic: true } : {}),
        };
  return { kind: 'watermark', mark, placement: placement(settings), size: settings.size, opacity: settings.opacity };
}

/** The placement the settings name, with only that position's own settings. */
function placement(settings: WatermarkSettings): Watermark['placement'] {
  const { position } = settings;
  switch (position) {
    case 'center':
      return { kind: 'center' };
    case 'free':
      return { kind: 'free', x: settings.x, y: settings.y };
    case 'tiled': {
      const { angle, spacing, offsetX, offsetY } = settings;
      return { kind: 'tiled', angle, spacing, offsetX, offsetY };
    }
    default:
      return { kind: 'corner', corner: position, margin: settings.margin };
  }
}

/** The settings of the document's last step when it is a watermark, which opening the tool again edits. */
export function trailingWatermark(ops: readonly EditOp[]): WatermarkSettings | null {
  const last = ops.at(-1);
  if (last?.kind !== 'watermark') return null;
  const settings = { ...defaultSettings(), size: last.size, opacity: last.opacity };
  const { mark, placement } = last;
  if (mark.kind === 'text') {
    Object.assign(settings, {
      text: mark.text,
      font: mark.font ?? 'Inter',
      weight: mark.weight,
      italic: Boolean(mark.italic),
      color: mark.color,
      shadow: mark.shadow,
    });
  } else {
    Object.assign(settings, { content: 'image', image: { key: mark.key, name: mark.name } });
  }
  switch (placement.kind) {
    case 'corner':
      return { ...settings, position: placement.corner, margin: placement.margin };
    case 'center':
      return { ...settings, position: 'center' };
    case 'free':
      return { ...settings, position: 'free', x: placement.x, y: placement.y };
    case 'tiled': {
      const { angle, spacing, offsetX, offsetY } = placement;
      return { ...settings, position: 'tiled', angle, spacing, offsetX, offsetY };
    }
  }
}

/** Farthest tiles move from the image's center either way, in thousandths of its width or height. */
export const MAX_OFFSET = 1000;

/**
 * The placement after dragging the mark by `dx`, `dy` (fractions of the image's width and height)
 * from `start`, the settings when the drag began. A single mark becomes free, centered where it
 * was, as Rust laid it out (`area`; nothing moves while that is unknown), plus the drag, its center
 * kept on the image; tiles move together, at most `MAX_OFFSET` from the image's center.
 */
export function dragPlacement(
  start: WatermarkSettings,
  area: Area | null,
  dx: number,
  dy: number,
): Partial<WatermarkSettings> {
  const thousandths = (share: number, min: number, max: number) =>
    Math.min(Math.max(Math.round(share * 1000), min), max);
  if (start.position === 'tiled') {
    return {
      offsetX: thousandths(start.offsetX / 1000 + dx, -MAX_OFFSET, MAX_OFFSET),
      offsetY: thousandths(start.offsetY / 1000 + dy, -MAX_OFFSET, MAX_OFFSET),
    };
  }
  // A free mark is centered exactly where its settings say.
  const center =
    start.position === 'free'
      ? { x: start.x / 1000, y: start.y / 1000 }
      : area && { x: area.x + area.width / 2, y: area.y + area.height / 2 };
  if (!center) return {};
  return { position: 'free', x: thousandths(center.x + dx, 0, 1000), y: thousandths(center.y + dy, 0, 1000) };
}

/** Longest text the history shows of a text mark, in characters. */
const LABEL_TEXT = 32;

/** How the history names a watermark: its text, or its image's file name. */
export function watermarkLabel(op: Watermark, t: (key: MessageKey, params?: Params) => string): string {
  if (op.mark.kind === 'image') return t('watermark.op', { name: op.mark.name });
  const characters = Array.from(op.mark.text.trim());
  const name = characters.length > LABEL_TEXT ? `${characters.slice(0, LABEL_TEXT - 1).join('')}…` : characters.join('');
  return t('watermark.op', { name });
}

/** A setting as the panel shows it: thousandths and opacity as a percent ("2.5 %"), the angle with a true minus sign ("−30°"). */
export function formatSetting(
  setting: Setting,
  value: number,
  t: (key: MessageKey, params?: Params) => string,
): string {
  if (setting === 'angle') return `${value < 0 ? '−' : ''}${Math.abs(value)}°`;
  return t('watermark.percent', { percent: setting === 'opacity' ? value : value / 10 });
}
