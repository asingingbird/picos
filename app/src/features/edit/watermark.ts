/**
 * The watermark tool's settings (DESIGN.md §6.10, "Watermark"): what the panel offers, the
 * operation they make, and how the history names it. Rust draws it (`picos_core::watermark`).
 */

import type { MessageKey } from '../../lib/i18n/index.svelte';
import type { Params } from '../../lib/i18n/format';
import type { EditOp, Watermark, WatermarkCorner, WatermarkImage } from '../../lib/ipc/api';

/** Where a mark goes: a corner, the center, or rows across the image. */
export type Position = WatermarkCorner | 'center' | 'tiled';

/** The positions in the order the picker lists them. */
export const POSITIONS: readonly Position[] = ['topLeft', 'topRight', 'center', 'bottomLeft', 'bottomRight', 'tiled'];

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
  weight: 'regular' | 'bold';
  /** `#rrggbb`. */
  color: string;
  shadow: boolean;
  /** The image chosen for an image mark, kept in memory by Rust. */
  image: WatermarkImage | null;
  position: Position;
  margin: number;
  angle: number;
  spacing: number;
  size: number;
  opacity: number;
}

/** What the tool starts with: this year's copyright sign in white, with a shadow, bottom right. */
export function defaultSettings(year = new Date().getFullYear()): WatermarkSettings {
  return {
    content: 'text',
    text: `© ${year}`,
    weight: 'regular',
    color: WHITE,
    shadow: true,
    image: null,
    position: 'bottomRight',
    margin: 30,
    angle: 30,
    spacing: 120,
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
export function watermarkOp(settings: WatermarkSettings): EditOp | null {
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
        };
  const { position } = settings;
  const placement: Watermark['placement'] =
    position === 'center'
      ? { kind: 'center' }
      : position === 'tiled'
        ? { kind: 'tiled', angle: settings.angle, spacing: settings.spacing }
        : { kind: 'corner', corner: position, margin: settings.margin };
  return { kind: 'watermark', mark, placement, size: settings.size, opacity: settings.opacity };
}

/** The settings of the document's last step when it is a watermark, which opening the tool again edits. */
export function trailingWatermark(ops: readonly EditOp[]): WatermarkSettings | null {
  const last = ops.at(-1);
  if (last?.kind !== 'watermark') return null;
  const settings = { ...defaultSettings(), size: last.size, opacity: last.opacity };
  const { mark, placement } = last;
  if (mark.kind === 'text') {
    Object.assign(settings, { text: mark.text, weight: mark.weight, color: mark.color, shadow: mark.shadow });
  } else {
    Object.assign(settings, { content: 'image', image: { key: mark.key, name: mark.name } });
  }
  if (placement.kind === 'corner') Object.assign(settings, { position: placement.corner, margin: placement.margin });
  else if (placement.kind === 'tiled')
    Object.assign(settings, { position: 'tiled', angle: placement.angle, spacing: placement.spacing });
  else settings.position = 'center';
  return settings;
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
