import { describe, expect, it } from 'vitest';

import { en } from '../../lib/i18n/en';
import { format, type Locale } from '../../lib/i18n/format';
import { zhCN } from '../../lib/i18n/zh-CN';
import type { ScrubOptions, ScrubReport } from '../../lib/ipc/api';
import type { Translate } from '../inspector/format';
import { cleanPath, DEFAULT_OPTIONS, formatLocation, removesAnything, scrubRows } from './scrub';

const catalogs = { en, 'zh-CN': zhCN };

function translator(locale: Locale): Translate {
  return (key, params) => {
    const template = catalogs[locale][key];
    return params ? format(template, params) : template;
  };
}

const enT = translator('en');
const zhT = translator('zh-CN');

const KEEP_NOTHING: ScrubOptions = { keepColorProfile: false, keepOrientation: false };

const EMPTY: ScrubReport = {
  supported: true,
  exif: null,
  xmp: false,
  iptc: false,
  comments: [],
  trailer: false,
  other: 0,
  colorProfile: null,
  orientation: null,
};

const PHOTO: ScrubReport = {
  ...EMPTY,
  exif: {
    make: 'Canon',
    model: 'Canon EOS R5',
    dateTaken: '2026-05-01T14:03:22',
    artist: 'Ann',
    gps: { latitude: 31.2304, longitude: 121.4737, altitude: 12 },
  },
  xmp: true,
  comments: [
    { keyword: null, text: 'Hello' },
    { keyword: 'Description', text: null },
    { keyword: 'Title', text: 'Lake' },
  ],
  colorProfile: { description: 'Display P3' },
  orientation: 6,
};

describe('formatLocation', () => {
  it('writes degrees to four places with the hemisphere', () => {
    expect(formatLocation({ latitude: 31.2304, longitude: 121.4737 }, 'en', enT)).toBe('31.2304° N, 121.4737° E');
    expect(formatLocation({ latitude: -33.865, longitude: -70.6 }, 'en', enT)).toBe('33.8650° S, 70.6000° W');
    expect(formatLocation({ latitude: 31.2304, longitude: 121.4737 }, 'zh-CN', zhT)).toBe('北纬 31.2304°，东经 121.4737°');
  });

  it('rounds rather than cuts', () => {
    expect(formatLocation({ latitude: 0.000049, longitude: 179.99996 }, 'en', enT)).toBe('0.0000° N, 180.0000° E');
  });
});

describe('removesAnything', () => {
  it('finds nothing in an empty report, whatever is kept', () => {
    expect(removesAnything(EMPTY, DEFAULT_OPTIONS)).toBe(false);
    expect(removesAnything(EMPTY, KEEP_NOTHING)).toBe(false);
  });

  it('lets the switches decide about the profile and the orientation alone', () => {
    const kept: ScrubReport = { ...EMPTY, colorProfile: { description: null }, orientation: 8 };
    expect(removesAnything(kept, DEFAULT_OPTIONS)).toBe(false);
    expect(removesAnything(kept, { keepColorProfile: false, keepOrientation: true })).toBe(true);
    expect(removesAnything(kept, { keepColorProfile: true, keepOrientation: false })).toBe(true);
  });

  it('always removes EXIF, even without fields to name, and everything else', () => {
    expect(removesAnything({ ...EMPTY, exif: {} }, DEFAULT_OPTIONS)).toBe(true);
    expect(removesAnything({ ...EMPTY, trailer: true }, DEFAULT_OPTIONS)).toBe(true);
    expect(removesAnything({ ...EMPTY, other: 1 }, DEFAULT_OPTIONS)).toBe(true);
    expect(removesAnything({ ...EMPTY, comments: [{ keyword: null, text: null }] }, DEFAULT_OPTIONS)).toBe(true);
  });
});

describe('scrubRows', () => {
  it('lists the location first, then what else goes, then what can be kept', () => {
    const rows = scrubRows(PHOTO, DEFAULT_OPTIONS, 'en', enT);
    expect(rows.map((row) => [row.label, row.value, row.removed])).toEqual([
      ['Location', '31.2304° N, 121.4737° E', true],
      ['Camera', 'Canon EOS R5', true],
      ['Date Taken', expect.stringContaining('2026'), true],
      ['Artist', 'Ann', true],
      ['EXIF', 'Camera settings and other details', true],
      ['XMP', 'Descriptions, keywords, and edit history', true],
      ['Comment', 'Hello', true],
      ['Comment', 'Description', true],
      ['Comment', 'Title: Lake', true],
      ['Color Profile', 'Display P3', false],
      ['Orientation', 'Turned 90° right', false],
    ]);
    expect(rows[0]?.location).toBe(true);
    expect(rows.filter((row) => row.location)).toHaveLength(1);
    expect(new Set(rows.map((row) => row.id)).size).toBe(rows.length);
  });

  it('marks the profile and orientation removed when they are not kept', () => {
    const rows = scrubRows(PHOTO, KEEP_NOTHING, 'en', enT);
    expect(rows.every((row) => row.removed)).toBe(true);
  });

  it('shows EXIF without fields to name as one row, and names an unnamed profile', () => {
    const report: ScrubReport = { ...EMPTY, exif: {}, colorProfile: { description: null } };
    expect(scrubRows(report, DEFAULT_OPTIONS, 'zh-CN', zhT).map((row) => [row.label, row.value])).toEqual([
      ['EXIF', '相机设置和其他信息'],
      ['颜色描述文件', '未命名的描述文件'],
    ]);
  });
});

describe('cleanPath', () => {
  const clean = (stem: string) => enT('scrub.cleanName', { stem });

  it('offers the name with -clean beside the original, keeping its extension', () => {
    expect(cleanPath('C:\\Photos\\IMG_0001.JPG', clean)).toBe('C:\\Photos\\IMG_0001-clean.JPG');
    expect(cleanPath('/home/ann/trip.v2/beach.photo.webp', clean)).toBe('/home/ann/trip.v2/beach.photo-clean.webp');
  });

  it('keeps names without an extension, or starting with a dot, whole', () => {
    expect(cleanPath('/tmp/scan', clean)).toBe('/tmp/scan-clean');
    expect(cleanPath('/tmp/.png', clean)).toBe('/tmp/.png-clean');
  });

  it('uses the language’s suffix', () => {
    expect(cleanPath('/a/b.png', (stem) => zhT('scrub.cleanName', { stem }))).toBe('/a/b-已清理.png');
  });
});
