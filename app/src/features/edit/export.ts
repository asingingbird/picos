/**
 * Choices behind the Export sheet and Save (DESIGN.md §6.2): which formats
 * picos writes, the name a copy is offered under, and when a JPEG copy is
 * lossless.
 */
import type { EditOp, ExportFormat, ImageFormat } from '../../lib/ipc/api';

export const EXPORT_FORMATS: readonly ExportFormat[] = ['jpeg', 'png', 'webp', 'tiff'];

/** JPEG quality an export starts at (`picos_core::export::DEFAULT_JPEG_QUALITY`). */
export const DEFAULT_QUALITY = 92;

export const FORMAT_NAMES: Record<ExportFormat, string> = {
  jpeg: 'JPEG',
  png: 'PNG',
  webp: 'WebP',
  tiff: 'TIFF',
};

/** File extensions of each format, the one picos writes first. */
export const EXTENSIONS: Record<ExportFormat, readonly string[]> = {
  jpeg: ['jpg', 'jpeg'],
  png: ['png'],
  webp: ['webp'],
  tiff: ['tiff', 'tif'],
};

/** The format a file is saved back in, or null when picos does not write it (`ExportFormat::for_saving`). */
export function savingFormat(format: ImageFormat): ExportFormat | null {
  return (EXPORT_FORMATS as readonly string[]).includes(format) ? (format as ExportFormat) : null;
}

/** Whether every operation only turns or flips, so a JPEG kept as a JPEG is re-tagged, not encoded again. */
export function onlyTurns(ops: readonly EditOp[]): boolean {
  return ops.every((op) => op.kind === 'rotate90' || op.kind === 'flip');
}

/**
 * Where the save dialog suggests writing a copy of `path`: the same folder,
 * the same name or `rename(name)` for an edited image, and `format`'s extension.
 */
export function suggestedPath(path: string, format: ExportFormat, rename?: (stem: string) => string): string {
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1;
  const name = path.slice(cut);
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  return `${path.slice(0, cut)}${rename ? rename(stem) : stem}.${EXTENSIONS[format][0]}`;
}

/** The file name at the end of `path`, for messages. */
export function fileName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}
