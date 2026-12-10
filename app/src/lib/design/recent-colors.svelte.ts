/**
 * The colors picked with the color picker since picos opened, newest first
 * (DESIGN.md §7.4), which every picker offers again.
 */

const MAX = 8;

export const recentColors = $state<string[]>([]);

export function rememberColor(color: string): void {
  const at = recentColors.indexOf(color);
  if (at !== -1) recentColors.splice(at, 1);
  recentColors.unshift(color);
  recentColors.splice(MAX);
}
