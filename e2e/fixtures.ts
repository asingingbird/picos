// Test images, written at run time so the repository holds no binaries.

import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';

/** Paths of the files the specs open. */
export interface Fixtures {
  /** A folder of images, in the order picos lists them. */
  folder: string[];
  /** Plain text in a file named like a JPEG, alone in its folder. */
  damaged: string;
  /** A JPEG whose EXIF holds `CAMERA`, alone in its folder. */
  camera: string;
  /** A small PNG, then a looping two-frame GIF larger than any window. */
  animation: string[];
  /** Two images in a folder of their own; the trash spec deletes the first. */
  trash: string[];
  /** An AVIF from picos-core's test fixtures, copied. */
  avif: string;
  /**
   * Red images: an untagged PNG, then a PNG larger than any window and a
   * small WebP, both tagged with `swappedProfile`.
   */
  colorProfile: string[];
  /** A still PNG larger than any window, alone in its folder. */
  large: string;
  /** A JPEG with EXIF, alone in its folder; the edit spec saves over it. */
  edit: string;
  /** A patterned PNG of `ANNOTATE_SIZE`, alone in its folder, for the annotate spec. */
  annotate: string;
}

export type Rgb = readonly [number, number, number];

/** What the EXIF of `Fixtures.camera` records. */
export const CAMERA = {
  make: 'Picos',
  /** Starts with the make, so picos shows it on its own. */
  model: 'Picos E2E-1',
  taken: '2026:12:07 10:30:00',
  /** 1/250 s. */
  exposureTime: [1, 250],
  /** ƒ/2.8. */
  fNumber: [28, 10],
  iso: 200,
} as const;

/** Side of the fixtures larger than a 500 × 360 window at any common display scale. */
export const LARGE_SIDE = 1200;

/** The annotate fixture's size: small enough to show at one CSS pixel per pixel beside the edit panel. */
export const ANNOTATE_SIZE = { width: 600, height: 400 } as const;

/** A 6 × 4 baseline JPEG of one blue (ImageMagick, quality 80, 4:2:0, stripped). */
const JPEG = Buffer.from(
  '/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAYEBQYFBAYGBQYHBwYIChAKCgkJChQODwwQFxQYGBcUFhYaHSUfGhsjHBYWICwgIyYnKSopGR8tMC0oMCUoKSj/2wBDAQcHBwoIChMKChMoGhYaKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCj/wAARCAAEAAYDASIAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAT/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFQEBAQAAAAAAAAAAAAAAAAAABgf/xAAUEQEAAAAAAAAAAAAAAAAAAAAA/9oADAMBAAIRAxEAPwCcBUAx/9k=',
  'base64',
);

const AVIF = fileURLToPath(new URL('../crates/picos-core/fixtures/quadrants.avif', import.meta.url));

const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** One PNG chunk: length, type, data, and the CRC of type and data. */
function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, crc]);
}

/** An 8-bit RGB PNG of one color, with `profile` embedded (iCCP) when given. */
export function solidPng(width: number, height: number, color: Rgb, profile?: Buffer): Buffer {
  return rgbPng(width, height, () => color, profile);
}

/** An 8-bit RGB PNG whose pixel at `x`, `y` is `color(x, y)`, with `profile` embedded (iCCP) when given. */
function rgbPng(width: number, height: number, color: (x: number, y: number) => Rgb, profile?: Buffer): Buffer {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 2, 0, 0, 0], 8); // bit depth, RGB, deflate, no filter, no interlace
  // Each scanline starts with its filter type, 0 (none).
  const rows = Array.from({ length: height }, (_, y) => {
    const row = Buffer.alloc(1 + width * 3);
    for (let x = 0; x < width; x++) row.set(color(x, y), 1 + x * 3);
    return row;
  });
  // The profile's name, its terminator, then the compression method (deflate).
  const iccp = profile && Buffer.concat([Buffer.from('picos\0\0', 'latin1'), deflateSync(profile)]);
  return Buffer.concat([
    PNG_SIGNATURE,
    chunk('IHDR', header),
    ...(iccp ? [chunk('iCCP', iccp)] : []),
    chunk('IDAT', deflateSync(Buffer.concat(rows))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** A gradient under a checkerboard of 16-pixel squares, so covering, pixelating, and enlarging all show. */
export function patternPng(width: number, height: number): Buffer {
  return rgbPng(width, height, (x, y) => [
    Math.round(40 + (180 * x) / width),
    Math.round(40 + (180 * y) / height),
    ((x >> 4) + (y >> 4)) % 2 ? 210 : 60,
  ]);
}

function u16(value: number): Buffer {
  const bytes = Buffer.alloc(2);
  bytes.writeUInt16BE(value);
  return bytes;
}

function u32(value: number): Buffer {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(value);
  return bytes;
}

/** An ICC `XYZType` holding one XYZ value as s15Fixed16 numbers. */
function xyzTag([x, y, z]: readonly [number, number, number]): Buffer {
  const value = Buffer.alloc(12);
  [x, y, z].forEach((part, index) => value.writeInt32BE(Math.round(part * 65536), index * 4));
  return Buffer.concat([Buffer.from('XYZ \0\0\0\0', 'latin1'), value]);
}

/** The D50 white point, and sRGB's colorants adapted to it (as in the sRGB IEC61966-2.1 profile). */
const D50 = [0.9642, 1, 0.8249] as const;
const SRGB_RED = [0.436066, 0.222488, 0.013916] as const;
const SRGB_GREEN = [0.385147, 0.716873, 0.097076] as const;
const SRGB_BLUE = [0.143066, 0.060608, 0.714096] as const;

/**
 * A version 2.1 display profile like sRGB, but with the red and blue
 * colorants swapped and a plain 2.2 gamma: a viewer that applies it shows
 * pure red as pure blue, and one that ignores it shows red.
 */
export function swappedProfile(): Buffer {
  const name = 'picos red-blue swap';
  const desc = Buffer.concat([
    Buffer.from('desc\0\0\0\0', 'latin1'),
    u32(name.length + 1),
    Buffer.from(`${name}\0`, 'latin1'),
    Buffer.alloc(8 + 3 + 67), // empty Unicode and ScriptCode descriptions
  ]);
  const gamma = Buffer.concat([Buffer.from('curv\0\0\0\0', 'latin1'), u32(1), u16(0x0233)]); // 2.2, u8Fixed8
  const tags: ReadonlyArray<readonly [string, Buffer]> = [
    ['desc', desc],
    ['cprt', Buffer.from('text\0\0\0\0No copyright\0', 'latin1')],
    ['wtpt', xyzTag(D50)],
    ['rXYZ', xyzTag(SRGB_BLUE)],
    ['gXYZ', xyzTag(SRGB_GREEN)],
    ['bXYZ', xyzTag(SRGB_RED)],
    ['rTRC', gamma],
    ['gTRC', gamma],
    ['bTRC', gamma],
  ];

  // Tag data follows the table, each piece starting on a 4-byte boundary.
  const table: Buffer[] = [u32(tags.length)];
  const data: Buffer[] = [];
  let offset = 128 + 4 + 12 * tags.length;
  for (const [signature, tag] of tags) {
    table.push(Buffer.from(signature, 'latin1'), u32(offset), u32(tag.length));
    const padded = Buffer.alloc(Math.ceil(tag.length / 4) * 4);
    tag.copy(padded);
    data.push(padded);
    offset += padded.length;
  }

  const header = Buffer.alloc(128);
  header.writeUInt32BE(offset, 0); // profile size
  header.writeUInt32BE(0x02100000, 8); // version 2.1
  header.write('mntrRGB XYZ ', 12, 'latin1'); // device class, data color space, connection space
  [2026, 12, 8, 0, 0, 0].forEach((part, index) => header.writeUInt16BE(part, 24 + index * 2));
  header.write('acsp', 36, 'latin1');
  xyzTag(D50).copy(header, 68, 8); // the connection space's illuminant
  return Buffer.concat([header, ...table, ...data]);
}

/** One RIFF chunk: FourCC, little-endian size, payload, padded to an even length. */
function riffChunk(fourcc: string, payload: Buffer): Buffer {
  const size = Buffer.alloc(4);
  size.writeUInt32LE(payload.length);
  const padding = Buffer.alloc(payload.length % 2);
  return Buffer.concat([Buffer.from(fourcc, 'latin1'), size, payload, padding]);
}

function u24le(value: number): Buffer {
  const bytes = Buffer.alloc(3);
  bytes.writeUIntLE(value, 0, 3);
  return bytes;
}

/** Bits written least significant first, as WebP lossless reads them. */
class BitWriter {
  #bytes: number[] = [];
  #count = 0;

  write(value: number, bits: number): void {
    for (let bit = 0; bit < bits; bit++, this.#count++) {
      if (this.#count % 8 === 0) this.#bytes.push(0);
      if ((value >> bit) & 1) this.#bytes[this.#bytes.length - 1]! |= 1 << this.#count % 8;
    }
  }

  bytes(): Buffer {
    return Buffer.from(this.#bytes);
  }
}

/**
 * A lossless WebP of one opaque color with `profile` embedded: a VP8X
 * header with the ICC flag, an ICCP chunk, then a VP8L bitstream (RFC 9649)
 * whose five prefix codes hold one symbol each, so the pixels take no bits.
 */
export function solidWebp(width: number, height: number, [red, green, blue]: Rgb, profile: Buffer): Buffer {
  const bits = new BitWriter();
  bits.write(0x2f, 8); // signature
  bits.write(width - 1, 14);
  bits.write(height - 1, 14);
  bits.write(0, 1); // alpha is not used
  bits.write(0, 3); // version
  bits.write(0, 1); // no transform
  bits.write(0, 1); // no color cache
  bits.write(0, 1); // no meta prefix codes
  // Green (with lengths and cache), red, blue, alpha, distance.
  for (const symbol of [green, red, blue, 255, 0]) {
    bits.write(1, 1); // simple code
    bits.write(0, 1); // one symbol
    const wide = symbol > 1 ? 1 : 0;
    bits.write(wide, 1);
    bits.write(symbol, wide ? 8 : 1);
  }

  const ICC_FLAG = 0x20;
  const vp8x = Buffer.concat([Buffer.from([ICC_FLAG, 0, 0, 0]), u24le(width - 1), u24le(height - 1)]);
  const body = Buffer.concat([
    Buffer.from('WEBP', 'latin1'),
    riffChunk('VP8X', vp8x),
    riffChunk('ICCP', profile),
    riffChunk('VP8L', bits.bytes()),
  ]);
  return riffChunk('RIFF', body);
}

/** An EXIF value and the TIFF type it is stored as. */
type TiffValue =
  | { type: 'ascii'; value: string }
  | { type: 'short'; value: number }
  | { type: 'long'; value: number }
  | { type: 'rational'; value: readonly [number, number] };

interface TiffEntry {
  tag: number;
  value: TiffValue;
}

/** The TIFF type code, count, and big-endian bytes of `value`. */
function tiffValue(value: TiffValue): { type: number; count: number; bytes: Buffer } {
  switch (value.type) {
    case 'ascii': {
      const bytes = Buffer.from(`${value.value}\0`, 'latin1');
      return { type: 2, count: bytes.length, bytes };
    }
    case 'short': {
      const bytes = Buffer.alloc(2);
      bytes.writeUInt16BE(value.value);
      return { type: 3, count: 1, bytes };
    }
    case 'long': {
      const bytes = Buffer.alloc(4);
      bytes.writeUInt32BE(value.value);
      return { type: 4, count: 1, bytes };
    }
    case 'rational': {
      const bytes = Buffer.alloc(8);
      bytes.writeUInt32BE(value.value[0], 0);
      bytes.writeUInt32BE(value.value[1], 4);
      return { type: 5, count: 1, bytes };
    }
  }
}

/**
 * A big-endian TIFF IFD that starts `offset` bytes into the TIFF data: the
 * entries (sorted by tag), no next IFD, then the values longer than 4 bytes,
 * each at an even offset.
 */
function tiffIfd(entries: readonly TiffEntry[], offset: number): Buffer {
  const table = Buffer.alloc(2 + entries.length * 12 + 4);
  table.writeUInt16BE(entries.length, 0);
  const values: Buffer[] = [];
  let valueOffset = offset + table.length;
  entries.forEach(({ tag, value }, index) => {
    const { type, count, bytes } = tiffValue(value);
    const at = 2 + index * 12;
    table.writeUInt16BE(tag, at);
    table.writeUInt16BE(type, at + 2);
    table.writeUInt32BE(count, at + 4);
    if (bytes.length <= 4) {
      bytes.copy(table, at + 8);
      return;
    }
    const padded = bytes.length % 2 ? Buffer.concat([bytes, Buffer.alloc(1)]) : bytes;
    table.writeUInt32BE(valueOffset, at + 8);
    values.push(padded);
    valueOffset += padded.length;
  });
  return Buffer.concat([table, ...values]);
}

/** The JPEG with an Exif APP1 segment holding `CAMERA`. */
export function exifJpeg(): Buffer {
  const ifd0 = (exifOffset: number) =>
    tiffIfd(
      [
        { tag: 0x010f, value: { type: 'ascii', value: CAMERA.make } },
        { tag: 0x0110, value: { type: 'ascii', value: CAMERA.model } },
        { tag: 0x8769, value: { type: 'long', value: exifOffset } }, // Exif IFD pointer
      ],
      8,
    );
  const exifOffset = 8 + ifd0(0).length;
  const exifIfd = tiffIfd(
    [
      { tag: 0x829a, value: { type: 'rational', value: CAMERA.exposureTime } }, // ExposureTime
      { tag: 0x829d, value: { type: 'rational', value: CAMERA.fNumber } }, // FNumber
      { tag: 0x8827, value: { type: 'short', value: CAMERA.iso } }, // PhotographicSensitivity
      { tag: 0x9003, value: { type: 'ascii', value: CAMERA.taken } }, // DateTimeOriginal
    ],
    exifOffset,
  );
  const header = Buffer.from([0x4d, 0x4d, 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08]); // "MM", 42, IFD0 at 8
  const payload = Buffer.concat([Buffer.from('Exif\0\0', 'latin1'), header, ifd0(exifOffset), exifIfd]);
  const marker = Buffer.alloc(4);
  marker.writeUInt16BE(0xffe1, 0); // APP1
  marker.writeUInt16BE(payload.length + 2, 2);
  // Right after the start-of-image marker.
  return Buffer.concat([JPEG.subarray(0, 2), marker, payload, JPEG.subarray(2)]);
}

/** GIF's variable-width LZW code stream for `indices` (at most 256 colors). */
function lzw(indices: Uint8Array, minCodeSize: number): Buffer {
  const clear = 1 << minCodeSize;
  const end = clear + 1;
  const out: number[] = [];
  let pending = 0;
  let pendingBits = 0;
  let codeSize = minCodeSize + 1;
  let next = end + 1;
  // A known string as its prefix code × 256 + its last index.
  let table = new Map<number, number>();
  const write = (code: number) => {
    pending |= code << pendingBits;
    pendingBits += codeSize;
    while (pendingBits >= 8) {
      out.push(pending & 0xff);
      pending >>>= 8;
      pendingBits -= 8;
    }
  };

  write(clear);
  let prefix = indices[0] ?? 0;
  for (let i = 1; i < indices.length; i++) {
    const index = indices[i]!;
    const key = prefix * 256 + index;
    const known = table.get(key);
    if (known !== undefined) {
      prefix = known;
      continue;
    }
    write(prefix);
    if (next === 4096) {
      // The table is full: start over, as the decoder will.
      write(clear);
      table = new Map();
      codeSize = minCodeSize + 1;
      next = end + 1;
    } else {
      table.set(key, next++);
      // The decoder adds each entry one code later, so it widens its codes
      // once `next` has passed the current width.
      if (next > 1 << codeSize && codeSize < 12) codeSize++;
    }
    prefix = index;
  }
  write(prefix);
  write(end);
  if (pendingBits > 0) out.push(pending & 0xff);
  return Buffer.from(out);
}

/** `data` as GIF sub-blocks: up to 255 bytes each, then an empty block. */
function subBlocks(data: Buffer): Buffer {
  const blocks: Buffer[] = [];
  for (let at = 0; at < data.length; at += 255) {
    const block = data.subarray(at, at + 255);
    blocks.push(Buffer.from([block.length]), block);
  }
  blocks.push(Buffer.from([0]));
  return Buffer.concat(blocks);
}

/** A forever-looping GIF with one solid-color frame per color, `delayCs` hundredths of a second each. */
export function animatedGif(width: number, height: number, colors: readonly Rgb[], delayCs: number): Buffer {
  const paletteBits = Math.max(1, Math.ceil(Math.log2(colors.length)));
  const palette = Buffer.alloc(3 << paletteBits);
  colors.forEach((color, index) => palette.set(color, index * 3));

  const screen = Buffer.alloc(7);
  screen.writeUInt16LE(width, 0);
  screen.writeUInt16LE(height, 2);
  // Global color table, its color resolution and size; background 0; square pixels.
  screen[4] = 0x80 | ((paletteBits - 1) << 4) | (paletteBits - 1);

  const loop = Buffer.concat([
    Buffer.from([0x21, 0xff, 0x0b]),
    Buffer.from('NETSCAPE2.0', 'latin1'),
    Buffer.from([0x03, 0x01, 0x00, 0x00, 0x00]), // loop forever
  ]);

  const minCodeSize = Math.max(2, paletteBits);
  const frames = colors.map((_, index) => {
    const control = Buffer.from([0x21, 0xf9, 0x04, 0x00, delayCs & 0xff, delayCs >> 8, 0x00, 0x00]);
    const descriptor = Buffer.alloc(10);
    descriptor[0] = 0x2c;
    descriptor.writeUInt16LE(width, 5);
    descriptor.writeUInt16LE(height, 7);
    const pixels = lzw(new Uint8Array(width * height).fill(index), minCodeSize);
    return Buffer.concat([control, descriptor, Buffer.from([minCodeSize]), subBlocks(pixels)]);
  });

  return Buffer.concat([
    Buffer.from('GIF89a', 'latin1'),
    screen,
    palette,
    loop,
    ...frames,
    Buffer.from([0x3b]),
  ]);
}

/** Writes `files` into `dir` (created) and returns their paths in order. */
function writeFolder(dir: string, files: ReadonlyArray<readonly [string, Buffer | string]>): string[] {
  mkdirSync(dir, { recursive: true });
  return files.map(([name, contents]) => {
    const path = join(dir, name);
    writeFileSync(path, contents);
    return path;
  });
}

/**
 * Writes the fixtures under `root` and returns their paths. File names sort
 * the same way in every order picos might use (natural, case-insensitive).
 */
export function writeFixtures(root: string): Fixtures {
  const folder = writeFolder(join(root, 'folder'), [
    ['01-red.png', solidPng(8, 6, [220, 38, 38])],
    ['02-blue.jpg', JPEG],
    ['03-green.png', solidPng(5, 7, [22, 163, 74])],
    ['04-amber.png', solidPng(9, 9, [217, 119, 6])],
  ]);
  const [damaged] = writeFolder(join(root, 'damaged'), [['notes.jpg', 'These are notes, not a JPEG.\n']]);
  const [camera] = writeFolder(join(root, 'camera'), [['exif.jpg', exifJpeg()]]);
  const animation = writeFolder(join(root, 'animation'), [
    ['01-still.png', solidPng(8, 8, [120, 120, 120])],
    ['02-animated.gif', animatedGif(LARGE_SIDE, LARGE_SIDE, [[220, 38, 38], [37, 99, 235]], 20)],
  ]);
  const trash = writeFolder(join(root, 'trash'), [
    ['01-throwaway.png', solidPng(6, 6, [168, 85, 247])],
    ['02-kept.png', solidPng(6, 6, [20, 184, 166])],
  ]);
  const red: Rgb = [255, 0, 0];
  const colorProfile = writeFolder(join(root, 'color-profile'), [
    ['01-plain.png', solidPng(64, 64, red)],
    ['02-swapped-large.png', solidPng(LARGE_SIDE, LARGE_SIDE, red, swappedProfile())],
    ['03-swapped.webp', solidWebp(64, 64, red, swappedProfile())],
  ]);
  const [large] = writeFolder(join(root, 'large'), [['large.png', solidPng(LARGE_SIDE, LARGE_SIDE, [120, 120, 120])]]);
  const [edit] = writeFolder(join(root, 'edit'), [['photo.jpg', exifJpeg()]]);
  const [annotate] = writeFolder(join(root, 'annotate'), [
    ['shot.png', patternPng(ANNOTATE_SIZE.width, ANNOTATE_SIZE.height)],
  ]);

  const avifDir = join(root, 'avif');
  mkdirSync(avifDir, { recursive: true });
  const avif = join(avifDir, 'quadrants.avif');
  copyFileSync(AVIF, avif);

  return {
    folder,
    damaged: damaged!,
    camera: camera!,
    animation,
    trash,
    avif,
    colorProfile,
    large: large!,
    edit: edit!,
    annotate: annotate!,
  };
}
