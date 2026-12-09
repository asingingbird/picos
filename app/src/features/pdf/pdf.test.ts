import { describe, expect, it } from 'vitest';

import type { PdfPage } from '../../lib/ipc/api';
import { move } from '../stitch/stitch';
import { drawPage, dropIndex, pageDimensions, pdfPathFor } from './pdf';

/** An A4 page in points with 5 mm margins and a landscape photo across it. */
const A4: PdfPage = {
  width: 595.28,
  height: 841.89,
  margin: 14.17,
  image: { x: 14.17, y: 307.33, width: 566.94, height: 227.23 },
};

describe('pdfPathFor', () => {
  it('names the PDF after the first image, beside it', () => {
    expect(pdfPathFor('C:\\Photos\\photo_01.jpg')).toBe('C:\\Photos\\photo_01.pdf');
    expect(pdfPathFor('/home/me/trip.2024.png')).toBe('/home/me/trip.2024.pdf');
    expect(pdfPathFor('/home/me/README')).toBe('/home/me/README.pdf');
    expect(pdfPathFor('/home/me/.hidden')).toBe('/home/me/.hidden.pdf');
  });
});

describe('drawPage', () => {
  it('fits the page in the box and keeps the image where the plan put it', () => {
    const drawn = drawPage(A4, 200, 200);
    expect(drawn.height).toBeCloseTo(200);
    expect(drawn.width).toBeCloseTo((200 * 595.28) / 841.89);
    const scale = 200 / 841.89;
    expect(drawn.image.x).toBeCloseTo(14.17 * scale);
    expect(drawn.image.y).toBeCloseTo(307.33 * scale);
    expect(drawn.image.width).toBeCloseTo(566.94 * scale);
    // The margins, inside every edge.
    expect(drawn.room.x).toBeCloseTo(14.17 * scale);
    expect(drawn.room.x + drawn.room.width).toBeCloseTo(drawn.width - 14.17 * scale);
    expect(drawn.room.y + drawn.room.height).toBeCloseTo(drawn.height - 14.17 * scale);
  });

  it('is limited by the width for a landscape page', () => {
    const landscape: PdfPage = { ...A4, width: A4.height, height: A4.width };
    const drawn = drawPage(landscape, 200, 200);
    expect(drawn.width).toBeCloseTo(200);
    expect(drawn.height).toBeLessThan(200);
  });
});

describe('pageDimensions', () => {
  it('gives paper in millimetres, and US paper in inches', () => {
    expect(pageDimensions(A4, 'a4')).toEqual({ width: 210, height: 297, unit: 'mm' });
    const letter = { ...A4, width: 792, height: 612 };
    expect(pageDimensions(letter, 'letter')).toEqual({ width: 11, height: 8.5, unit: 'in' });
    const legal = { ...A4, width: 612, height: 1008 };
    expect(pageDimensions(legal, 'legal')).toEqual({ width: 8.5, height: 14, unit: 'in' });
    const image = { ...A4, width: 1440, height: 720 };
    expect(pageDimensions(image, 'image')).toEqual({ width: 508, height: 254, unit: 'mm' });
  });
});

describe('dropIndex', () => {
  // Four rows 20 px tall, their middles at 10, 30, 50, 70.
  const middles = [10, 30, 50, 70];

  it('lands a row past every other row whose middle it has crossed', () => {
    expect(dropIndex(middles, 0, 5)).toBe(0);
    expect(dropIndex(middles, 0, 25)).toBe(0);
    expect(dropIndex(middles, 0, 35)).toBe(1);
    expect(dropIndex(middles, 0, 90)).toBe(3);
    expect(dropIndex(middles, 3, 0)).toBe(0);
    expect(dropIndex(middles, 3, 45)).toBe(2);
  });

  it('moves the row to where it was dropped', () => {
    const rows = ['a', 'b', 'c', 'd'];
    const to = dropIndex(middles, 0, 55);
    expect(move(rows, 0, to - 0)).toEqual(['b', 'c', 'a', 'd']);
    const back = dropIndex(middles, 3, 15);
    expect(move(rows, 3, back - 3)).toEqual(['a', 'd', 'b', 'c']);
  });
});
