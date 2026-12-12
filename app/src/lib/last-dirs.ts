/**
 * Remembers the folder last opened from and the folder last saved to separately
 * in Settings (`lastOpenDir`, `lastSaveDir`), so subsequent open and save
 * dialogs start in their own last-used folder.
 */
import { settings } from './settings.svelte';

/** The parent directory of `path` without a trailing separator, or null if `path` has none. */
export function parentDir(path: string): string | null {
  const trimmed = path.replace(/[\\/]+$/, '');
  const slash = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  if (slash < 0) return null;
  if (slash === 0) return trimmed.slice(0, 1);
  // Windows drive root (`C:\` -> keep the trailing separator).
  if (slash === 2 && /^[A-Za-z]:/.test(trimmed)) return trimmed.slice(0, 3);
  return trimmed.slice(0, slash);
}

/** Joins `dir` and `name` using the separator `dir` already uses. */
export function joinDir(dir: string, name: string): string {
  const sep = dir.includes('\\') && !dir.includes('/') ? '\\' : '/';
  return dir.endsWith('/') || dir.endsWith('\\') ? `${dir}${name}` : `${dir}${sep}${name}`;
}

/** The file name portion of `path` (after the last `/` or `\`). */
export function baseName(path: string): string {
  const slash = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  return slash >= 0 ? path.slice(slash + 1) : path;
}

/** Starting folder for an Open dialog: the remembered open folder, or `fallback`. */
export function defaultOpenDir(fallback?: string): string | undefined {
  return settings.value.lastOpenDir ?? fallback;
}

/**
 * Starting path for a Save dialog: puts the suggested file name inside the
 * remembered save folder when one is stored; otherwise keeps `suggested` as-is.
 */
export function defaultSavePath(suggested: string): string {
  const saved = settings.value.lastSaveDir;
  if (!saved) return suggested;
  const name = baseName(suggested);
  return name ? joinDir(saved, name) : saved;
}

/** Starting folder for a folder-picking Save dialog (e.g. Batch output folder). */
export function defaultSaveDir(fallback?: string): string | undefined {
  return settings.value.lastSaveDir ?? fallback;
}

/** Records the folder containing `path` (or `path` itself when `isDir`) as the last open folder. */
export function rememberOpenPath(path: string, isDir = false): void {
  const dir = isDir ? path : parentDir(path);
  if (dir && dir !== settings.value.lastOpenDir) settings.update({ lastOpenDir: dir });
}

/** Records the folder containing `path` (or `path` itself when `isDir`) as the last save folder. */
export function rememberSavePath(path: string, isDir = false): void {
  const dir = isDir ? path : parentDir(path);
  if (dir && dir !== settings.value.lastSaveDir) settings.update({ lastSaveDir: dir });
}
