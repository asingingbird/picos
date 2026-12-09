/**
 * The light adjustments (DESIGN.md §6.10): their settings, ranges, and how
 * the panel shows them. Rust applies them (`picos_core::adjust`).
 */

import type { Adjustments, EditOp } from '../../lib/ipc/api';

/** The settings, in the order the panel lists them. */
export const SETTINGS = ['exposure', 'contrast', 'saturation', 'temperature', 'tint'] as const;

export type Setting = (typeof SETTINGS)[number];

/**
 * How far each setting goes either way (`picos_core::adjust::MAX_EXPOSURE`
 * and `MAX_LEVEL`): exposure in hundredths of a stop, the others in steps.
 */
export const LIMITS: Readonly<Record<Setting, number>> = {
  exposure: 200,
  contrast: 100,
  saturation: 100,
  temperature: 100,
  tint: 100,
};

export const NO_ADJUSTMENTS: Readonly<Adjustments> = {
  exposure: 0,
  contrast: 0,
  saturation: 0,
  temperature: 0,
  tint: 0,
};

/** `value` as the whole number in range Rust accepts; anything else is 0. */
export function settingValue(setting: Setting, value: number): number {
  if (!Number.isFinite(value)) return 0;
  const limit = LIMITS[setting];
  return Math.min(Math.max(Math.round(value), -limit), limit);
}

/** The operation `settings` make, or null when they change nothing. */
export function adjustOp(settings: Adjustments): EditOp | null {
  if (SETTINGS.every((setting) => settings[setting] === 0)) return null;
  return { kind: 'adjust', ...settings };
}

/** The settings of the document's last step when it is an adjustment, which opening the tool again edits. */
export function trailingAdjustment(ops: readonly EditOp[]): Adjustments | null {
  const last = ops.at(-1);
  if (last?.kind !== 'adjust') return null;
  const { exposure, contrast, saturation, temperature, tint } = last;
  return { exposure, contrast, saturation, temperature, tint };
}

/**
 * A setting as the panel shows it, with a sign and a true minus sign:
 * exposure in stops with two decimals ("+0.50"), the others as they are ("−12").
 */
export function formatSetting(setting: Setting, value: number): string {
  const magnitude = setting === 'exposure' ? (Math.abs(value) / 100).toFixed(2) : String(Math.abs(value));
  return `${value > 0 ? '+' : value < 0 ? '−' : ''}${magnitude}`;
}
