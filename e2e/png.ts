// Reading the PNG screenshots WebDriver returns.

import { inflateSync } from 'node:zlib';

/** Decoded 8-bit pixels, row by row, `channels` bytes each. */
export interface Pixels {
  width: number;
  height: number;
  channels: number;
  data: Buffer;
}

/** What PNG's filter `type` predicts from the bytes to the left, above, and above left. */
function predict(type: number, left: number, up: number, upLeft: number): number {
  switch (type) {
    case 0:
      return 0;
    case 1:
      return left;
    case 2:
      return up;
    case 3:
      return (left + up) >> 1;
    case 4: {
      // Paeth: whichever neighbor is closest to left + up - upLeft.
      const estimate = left + up - upLeft;
      const [toLeft, toUp, toUpLeft] = [left, up, upLeft].map((value) => Math.abs(estimate - value));
      if (toLeft! <= toUp! && toLeft! <= toUpLeft!) return left;
      return toUp! <= toUpLeft! ? up : upLeft;
    }
    default:
      throw new Error(`unknown PNG filter type ${type}`);
  }
}

/** Decodes an 8-bit, non-interlaced RGB or RGBA PNG. */
export function readPng(png: Buffer): Pixels {
  let width = 0;
  let height = 0;
  let channels = 0;
  const compressed: Buffer[] = [];
  for (let offset = 8; offset < png.length; ) {
    const length = png.readUInt32BE(offset);
    const type = png.toString('latin1', offset + 4, offset + 8);
    const data = png.subarray(offset + 8, offset + 8 + length);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      const [depth, colorType, , , interlace] = data.subarray(8, 13);
      if (depth !== 8 || interlace !== 0 || (colorType !== 2 && colorType !== 6)) {
        throw new Error(`unsupported PNG: depth ${depth}, color type ${colorType}, interlace ${interlace}`);
      }
      channels = colorType === 6 ? 4 : 3;
    } else if (type === 'IDAT') {
      compressed.push(data);
    } else if (type === 'IEND') {
      break;
    }
    offset += 12 + length;
  }

  // Each row is its filter type, then the row filtered against the one above.
  const raw = inflateSync(Buffer.concat(compressed));
  const stride = width * channels;
  const out = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)]!;
    for (let x = 0; x < stride; x++) {
      const at = y * stride + x;
      const left = x >= channels ? out[at - channels]! : 0;
      const up = y > 0 ? out[at - stride]! : 0;
      const upLeft = x >= channels && y > 0 ? out[at - stride - channels]! : 0;
      out[at] = (raw[y * (stride + 1) + 1 + x]! + predict(filter, left, up, upLeft)) & 0xff;
    }
  }
  return { width, height, channels, data: out };
}
