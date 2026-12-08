/**
 * Choices behind the Stitch sheet (DESIGN.md §6.7). The layout itself is
 * planned in Rust (`picos_core::stitch::plan`).
 */
import type { StitchLayout } from '../../lib/ipc/api';

export type LayoutKind = StitchLayout['kind'];

/** Backgrounds to choose from: white, light and dark gray, black, and none. */
export const BACKGROUNDS = ['#ffffff', '#f5f5f7', '#3a3a3c', '#000000', 'transparent'] as const;

/** Outputs larger than this many pixels get a warning before export (100 MP). */
export const LARGE_OUTPUT = 100_000_000;

/** The layout for `kind`; a grid takes `columns`, a whole number of at least one. */
export function layoutOf(kind: LayoutKind, columns: number): StitchLayout {
  if (kind !== 'grid') return { kind };
  return { kind, columns: Number.isFinite(columns) ? Math.max(1, Math.round(columns)) : 1 };
}

/** `items` with the one at `index` moved `by` places, staying in the list. */
export function move<T>(items: readonly T[], index: number, by: number): T[] {
  const to = Math.min(Math.max(index + by, 0), items.length - 1);
  const next = [...items];
  const [item] = next.splice(index, 1);
  if (item !== undefined) next.splice(to, 0, item);
  return next;
}

/** The folder part of `path`, with its separator, so a name can follow. */
export function folderOf(path: string): string {
  return path.slice(0, Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}
