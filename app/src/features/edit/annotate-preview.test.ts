import { describe, expect, it, vi } from 'vitest';

import { drawEffects } from './annotate-preview';

interface DrawImageCall {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
  dx: number;
  dy: number;
  dw: number;
  dh: number;
}

function makeMockCanvas(width: number, height: number) {
  const drawImageCalls: DrawImageCall[] = [];
  const fillRectCalls: [number, number, number, number][] = [];
  const pixels = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < pixels.length; i += 4) {
    pixels[i] = 100;
    pixels[i + 1] = 150;
    pixels[i + 2] = 200;
    pixels[i + 3] = 255;
  }

  const ctx = {
    imageSmoothingEnabled: false,
    imageSmoothingQuality: 'low' as ImageSmoothingQuality,
    fillStyle: '',
    clearRect: vi.fn(),
    save: vi.fn(),
    restore: vi.fn(),
    beginPath: vi.fn(),
    arc: vi.fn(),
    clip: vi.fn(),
    fillRect: vi.fn((x: number, y: number, w: number, h: number) => {
      fillRectCalls.push([x, y, w, h]);
    }),
    drawImage: vi.fn((...args: unknown[]) => {
      if (args.length === 9) {
        drawImageCalls.push({
          sx: args[1] as number,
          sy: args[2] as number,
          sw: args[3] as number,
          sh: args[4] as number,
          dx: args[5] as number,
          dy: args[6] as number,
          dw: args[7] as number,
          dh: args[8] as number,
        });
      }
    }),
    getImageData: vi.fn((_x: number, _y: number, w: number, h: number) => ({
      width: w,
      height: h,
      data: new Uint8ClampedArray(w * h * 4).fill(128),
    })),
    putImageData: vi.fn(),
  };

  const canvas = {
    width,
    height,
    getContext: vi.fn(() => ctx),
  } as unknown as HTMLCanvasElement;

  return { canvas, ctx, drawImageCalls, fillRectCalls };
}

describe('annotate-preview drawEffects', () => {
  it('draws interior magnifier in a single crop call', () => {
    const main = makeMockCanvas(100, 80);
    const snapshot = makeMockCanvas(100, 80);
    vi.stubGlobal('document', {
      createElement: vi.fn(() => snapshot.canvas),
    });

    try {
      drawEffects(main.canvas, {} as CanvasImageSource, { width: 100, height: 80 }, [
        {
          kind: 'magnifier',
          source: { x: 50, y: 40 },
          target: { x: 50, y: 40 },
          radius: 20,
          zoom: 2,
          color: '#ffffff',
          stroke: 2,
        },
      ]);

      expect(main.ctx.arc).toHaveBeenCalledWith(50, 40, 20, 0, Math.PI * 2);
      expect(main.ctx.clip).toHaveBeenCalledTimes(1);
      // Reach is 20 / 2 = 10 -> [40..60, 30..50] fits cleanly inside 100x80.
      expect(main.drawImageCalls).toEqual([
        { sx: 40, sy: 30, sw: 20, sh: 20, dx: 30, dy: 20, dw: 40, dh: 40 },
      ]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('clamps out-of-bounds magnifier edges and corners to border pixels', () => {
    const main = makeMockCanvas(100, 80);
    const snapshot = makeMockCanvas(100, 80);
    vi.stubGlobal('document', {
      createElement: vi.fn(() => snapshot.canvas),
    });

    try {
      // Source near top-left corner (2, 2) with reach = 20 / 2 = 10 -> extends past left & top edges.
      drawEffects(main.canvas, {} as CanvasImageSource, { width: 100, height: 80 }, [
        {
          kind: 'magnifier',
          source: { x: 2, y: 2 },
          target: { x: 30, y: 30 },
          radius: 20,
          zoom: 2,
          color: '#ffffff',
          stroke: 2,
        },
      ]);

      // Expect top-left corner pixel (0,0,1,1), top strip (0,0,100,1), left strip (0,0,1,80), and full image interior.
      expect(main.drawImageCalls).toContainEqual({
        sx: 0,
        sy: 0,
        sw: 1,
        sh: 1,
        dx: 10,
        dy: 10,
        dw: 16,
        dh: 16,
      });
      expect(main.drawImageCalls).toContainEqual({
        sx: 0,
        sy: 0,
        sw: 100,
        sh: 1,
        dx: 26,
        dy: 10,
        dw: 200,
        dh: 16,
      });
      expect(main.drawImageCalls).toContainEqual({
        sx: 0,
        sy: 0,
        sw: 1,
        sh: 80,
        dx: 10,
        dy: 26,
        dw: 16,
        dh: 160,
      });
      expect(main.drawImageCalls).toContainEqual({
        sx: 0,
        sy: 0,
        sw: 100,
        sh: 80,
        dx: 26,
        dy: 26,
        dw: 200,
        dh: 160,
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('applies solid, pixelate, and blur redactions within clamped image bounds', () => {
    const main = makeMockCanvas(50, 40);
    drawEffects(main.canvas, {} as CanvasImageSource, { width: 100, height: 80 }, [
      { kind: 'redact', rect: { x: -10, y: 10, width: 30, height: 20 }, mode: 'solid', cell: 8 },
      { kind: 'redact', rect: { x: 20, y: 20, width: 20, height: 20 }, mode: 'pixelate', cell: 4 },
      { kind: 'redact', rect: { x: 40, y: 20, width: 20, height: 20 }, mode: 'blur', cell: 4 },
    ]);

    // Scale is 0.5: x clamped to [0, 20] -> canvas [0, 10], y [10, 30] -> canvas [5, 10].
    expect(main.fillRectCalls).toEqual([[0, 5, 10, 10]]);
    expect(main.ctx.putImageData).toHaveBeenCalledTimes(2);
  });
});
