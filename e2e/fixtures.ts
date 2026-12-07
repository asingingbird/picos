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
}

type Rgb = readonly [number, number, number];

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

/** Side of the animated GIF: larger than a 500 × 360 window at any common display scale. */
export const ANIMATION_SIDE = 1200;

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

/** An 8-bit RGB PNG of one color. */
export function solidPng(width: number, height: number, color: Rgb): Buffer {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 2, 0, 0, 0], 8); // bit depth, RGB, deflate, no filter, no interlace
  // Each scanline starts with its filter type, 0 (none).
  const row = Buffer.alloc(1 + width * 3);
  for (let x = 0; x < width; x++) row.set(color, 1 + x * 3);
  const pixels = Buffer.concat(Array.from({ length: height }, () => row));
  return Buffer.concat([
    PNG_SIGNATURE,
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(pixels)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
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
    [
      '02-animated.gif',
      animatedGif(ANIMATION_SIDE, ANIMATION_SIDE, [[220, 38, 38], [37, 99, 235]], 20),
    ],
  ]);
  const trash = writeFolder(join(root, 'trash'), [
    ['01-throwaway.png', solidPng(6, 6, [168, 85, 247])],
    ['02-kept.png', solidPng(6, 6, [20, 184, 166])],
  ]);

  const avifDir = join(root, 'avif');
  mkdirSync(avifDir, { recursive: true });
  const avif = join(avifDir, 'quadrants.avif');
  copyFileSync(AVIF, avif);

  return { folder, damaged: damaged!, camera: camera!, animation, trash, avif };
}
