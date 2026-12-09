/**
 * Choices and preview math behind the Make PDF sheet (DESIGN.md §6.10).
 * The pages themselves are planned in Rust (`picos_core::pdf::plan`).
 */
import type { PdfMargin, PdfOrientation, PdfPage, PdfPageSize } from '../../lib/ipc/api';
import { folderOf } from '../stitch/stitch';

export const PAGE_SIZES: readonly PdfPageSize[] = ['a4', 'letter', 'legal', 'a3', 'a5', 'image'];
export const ORIENTATIONS: readonly PdfOrientation[] = ['portrait', 'landscape', 'auto'];
export const MARGINS: readonly PdfMargin[] = ['none', 'small', 'medium', 'large'];

/** Points (the PDF unit) per inch. */
const POINTS_PER_INCH = 72;

/** Where the PDF of images starting with `first` goes by default: beside it, named after it. */
export function pdfPathFor(first: string): string {
  const folder = folderOf(first);
  const name = first.slice(folder.length);
  const dot = name.lastIndexOf('.');
  return `${folder}${dot > 0 ? name.slice(0, dot) : name}.pdf`;
}

/** A rectangle in CSS pixels. */
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A page drawn at a size that fits a preview, in CSS pixels. */
export interface DrawnPage {
  width: number;
  height: number;
  /** The area inside the margins. */
  room: Box;
  image: Box;
}

/** `page` scaled, keeping its proportions, to the largest size inside `width` × `height`. */
export function drawPage(page: PdfPage, width: number, height: number): DrawnPage {
  const scale = Math.min(width / page.width, height / page.height);
  const margin = page.margin * scale;
  return {
    width: page.width * scale,
    height: page.height * scale,
    room: {
      x: margin,
      y: margin,
      width: page.width * scale - 2 * margin,
      height: page.height * scale - 2 * margin,
    },
    image: {
      x: page.image.x * scale,
      y: page.image.y * scale,
      width: page.image.width * scale,
      height: page.image.height * scale,
    },
  };
}

/** A page's size as people know it: inches for US paper, whole millimetres otherwise. */
export function pageDimensions(
  page: PdfPage,
  size: PdfPageSize,
): { width: number; height: number; unit: 'in' | 'mm' } {
  if (size === 'letter' || size === 'legal') {
    const inches = (points: number) => Math.round((points / POINTS_PER_INCH) * 10) / 10;
    return { width: inches(page.width), height: inches(page.height), unit: 'in' };
  }
  const millimeters = (points: number) => Math.round((points / POINTS_PER_INCH) * 25.4);
  return { width: millimeters(page.width), height: millimeters(page.height), unit: 'mm' };
}

/**
 * Where a row being dragged from `from` lands, as an index into the list
 * without it: past every other row whose middle (`middles`, in list order)
 * is above the pointer at `y`.
 */
export function dropIndex(middles: readonly number[], from: number, y: number): number {
  return middles.filter((middle, index) => index !== from && middle < y).length;
}
