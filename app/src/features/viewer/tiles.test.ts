import { describe, expect, it } from 'vitest';

import { rotate, UPRIGHT } from './orientation';
import { MAX_LEVEL, pastRendition, tileLevel, visibleTiles } from './tiles';
import { centered } from './zoom';

const image = { width: 6000, height: 4000 };
const viewport = { width: 1000, height: 800 };

describe('pastRendition', () => {
  it('asks for full resolution only once the zoom shows more pixels than the rendition has', () => {
    // A 6000 px wide photo whose rendition is 1536 px wide.
    expect(pastRendition(0.256, 6000, 1536)).toBe(false);
    expect(pastRendition(0.258, 6000, 1536)).toBe(false);
    expect(pastRendition(0.26, 6000, 1536)).toBe(true);
    // The original itself is never past.
    expect(pastRendition(1, 6000, 6000)).toBe(false);
  });
});

describe('tileLevel', () => {
  it('uses full resolution from 100 % up', () => {
    expect(tileLevel(1)).toBe(0);
    expect(tileLevel(4)).toBe(0);
  });

  it('picks the most halved level that is still sharp', () => {
    expect(tileLevel(0.99)).toBe(0);
    expect(tileLevel(0.5)).toBe(1);
    expect(tileLevel(0.3)).toBe(1);
    expect(tileLevel(0.25)).toBe(2);
    expect(tileLevel(1e-9)).toBe(MAX_LEVEL);
  });
});

describe('visibleTiles', () => {
  it('covers the viewport at 100 % with one tile of margin', () => {
    // Centered: image pixels 2500–3500 × 1600–2400 are visible.
    const tiles = visibleTiles(image, centered(image, viewport, 1), viewport, 0);
    const columns = [...new Set(tiles.map((tile) => tile.x))];
    const rows = [...new Set(tiles.map((tile) => tile.y))];
    expect(columns).toEqual([3, 4, 5, 6, 7]);
    expect(rows).toEqual([2, 3, 4, 5]);
    expect(tiles).toHaveLength(columns.length * rows.length);
  });

  it('clips edge tiles to the image and stops at its borders', () => {
    const view = { scale: 1, x: -(image.width - viewport.width), y: -(image.height - viewport.height) };
    const tiles = visibleTiles(image, view, viewport, 0, 0);
    const corner = tiles.find((tile) => tile.x === 11 && tile.y === 7)!;
    expect(corner).toMatchObject({ left: 5632, top: 3584, width: 368, height: 416 });
    expect(Math.max(...tiles.map((tile) => tile.x))).toBe(11);
    expect(Math.max(...tiles.map((tile) => tile.y))).toBe(7);
  });

  it('places deeper levels in full-resolution pixels', () => {
    const tiles = visibleTiles(image, centered(image, viewport, 0.5), viewport, 1, 0);
    for (const tile of tiles) {
      expect(tile.left).toBe(tile.x * 1024);
      expect(tile.top).toBe(tile.y * 1024);
      expect(tile.key).toBe(`1/${tile.x}/${tile.y}`);
    }
    expect(tiles.map((tile) => tile.x)).toContain(2);
  });

  it('returns nothing when the image is off screen', () => {
    expect(visibleTiles(image, { scale: 1, x: 2000, y: 0 }, viewport, 0)).toEqual([]);
  });

  it('finds the image pixels under a turned view', () => {
    // Turned clockwise, the top-left of the screen shows the image's bottom-left corner.
    const small = { width: 2000, height: 1000 };
    const area = { width: 512, height: 512 };
    const tiles = visibleTiles(small, { scale: 1, x: 0, y: 0 }, area, 0, 0, rotate(UPRIGHT, 1));
    expect(tiles.map((tile) => tile.key)).toEqual(['0/0/0', '0/0/1']);
  });
});
