import { describe, expect, it } from 'vitest';

import { en } from '../../lib/i18n/en';
import { format, type Locale } from '../../lib/i18n/format';
import { zhCN } from '../../lib/i18n/zh-CN';
import type { ImageMetadata, OpenedImage } from '../../lib/ipc/api';
import {
  folderOf,
  formatAltitude,
  formatAperture,
  formatCamera,
  formatDateTaken,
  formatDateTime,
  formatDimensions,
  formatExposureBias,
  formatFileSize,
  formatFocalLength,
  formatKind,
  formatLatitude,
  formatLongitude,
  formatShutter,
  inspectorSections,
  type Section,
  type Translate,
} from './format';

const catalogs = { en, 'zh-CN': zhCN };

function translator(locale: Locale): Translate {
  return (key, params) => {
    const template = catalogs[locale][key];
    return params ? format(template, params) : template;
  };
}

const enT = translator('en');
const zhT = translator('zh-CN');

/** ICU versions differ on the space before AM/PM (U+0020 or U+202F). */
function plain(text: string | null): string | null {
  return text?.replace(/\u202f/g, ' ') ?? null;
}

describe('formatKind', () => {
  it('names RAW files as the preview picos shows', () => {
    expect(formatKind('jpeg', enT)).toBe('JPEG image');
    expect(formatKind('jxl', enT)).toBe('JPEG XL image');
    expect(formatKind('heif', enT)).toBe('HEIF image');
    expect(formatKind('heif', zhT)).toBe('HEIF 图像');
    expect(formatKind('cr3', enT)).toBe('Canon CR3 (preview)');
    expect(formatKind('cr3', zhT)).toBe('Canon CR3（预览）');
    expect(formatKind('raf', enT)).toBe('Fujifilm RAF (preview)');
  });
});

describe('formatFileSize', () => {
  it('counts bytes below a kilobyte', () => {
    expect(formatFileSize(0, 'en')).toBe('0 bytes');
    expect(formatFileSize(1, 'en')).toBe('1 byte');
    expect(formatFileSize(999, 'en')).toBe('999 bytes');
    expect(formatFileSize(512, 'zh-CN')).toBe('512字节');
  });

  it('uses decimal units with the precision macOS shows', () => {
    expect(formatFileSize(1000, 'en')).toBe('1 KB');
    expect(formatFileSize(245_300, 'en')).toBe('245 KB');
    expect(formatFileSize(4_200_000, 'en')).toBe('4.2 MB');
    expect(formatFileSize(4_249_999, 'en')).toBe('4.2 MB');
    expect(formatFileSize(10_000_000, 'en')).toBe('10 MB');
    expect(formatFileSize(1_234_567_890, 'en')).toBe('1.23 GB');
    expect(formatFileSize(5_000_000_000_000, 'en')).toBe('5 TB');
    expect(formatFileSize(1_500_000_000_000_000, 'en')).toBe('1,500 TB');
    expect(formatFileSize(4_200_000, 'zh-CN')).toBe('4.2 MB');
  });

  it('moves to the next unit when rounding reaches 1000', () => {
    expect(formatFileSize(999_499, 'en')).toBe('999 KB');
    expect(formatFileSize(999_500, 'en')).toBe('1 MB');
    expect(formatFileSize(999_960_000, 'en')).toBe('1 GB');
  });
});

describe('formatDimensions', () => {
  it('adds megapixels in English and 万像素 in Chinese', () => {
    expect(formatDimensions(6000, 4000, 'en', enT)).toBe('6000 × 4000 (24 MP)');
    expect(formatDimensions(4032, 3024, 'en', enT)).toBe('4032 × 3024 (12.2 MP)');
    expect(formatDimensions(640, 480, 'en', enT)).toBe('640 × 480 (0.3 MP)');
    expect(formatDimensions(6000, 4000, 'zh-CN', zhT)).toBe('6000 × 4000（2400 万像素）');
    expect(formatDimensions(640, 480, 'zh-CN', zhT)).toBe('640 × 480（31 万像素）');
  });

  it('leaves out a pixel count that rounds to zero', () => {
    expect(formatDimensions(16, 16, 'en', enT)).toBe('16 × 16');
    expect(formatDimensions(16, 16, 'zh-CN', zhT)).toBe('16 × 16');
  });
});

describe('formatDateTime', () => {
  it('shows a file time in the local time zone', () => {
    const ms = new Date(2026, 11, 7, 17, 15, 30).getTime();
    expect(plain(formatDateTime(ms, 'en'))).toBe('Dec 7, 2026, 5:15 PM');
    expect(formatDateTime(ms, 'zh-CN')).toBe('2026年12月7日 17:15');
  });
});

describe('formatDateTaken', () => {
  it('shows the camera clock without shifting it to the local time zone', () => {
    expect(plain(formatDateTaken('2026-12-07T17:15:30', 'en'))).toBe('Dec 7, 2026, 5:15 PM');
    expect(formatDateTaken('2026-12-07T17:15:30', 'zh-CN')).toBe('2026年12月7日 17:15');
    expect(plain(formatDateTaken('2001-01-01T00:00:00', 'en'))).toBe('Jan 1, 2001, 12:00 AM');
  });

  it('adds the recorded offset from UTC', () => {
    expect(plain(formatDateTaken('2026-12-07T17:15:30+08:00', 'en'))).toBe(
      'Dec 7, 2026, 5:15 PM GMT+8',
    );
    expect(plain(formatDateTaken('2026-12-07T17:15:30-03:30', 'en'))).toBe(
      'Dec 7, 2026, 5:15 PM GMT\u22123:30',
    );
    expect(plain(formatDateTaken('2026-12-07T17:15:30+00:00', 'en'))).toBe(
      'Dec 7, 2026, 5:15 PM GMT',
    );
  });

  it('rejects placeholder and impossible dates', () => {
    expect(formatDateTaken('0000-00-00T00:00:00', 'en')).toBeNull();
    expect(formatDateTaken('2026-02-30T10:00:00', 'en')).toBeNull();
    expect(formatDateTaken('2026-13-01T10:00:00', 'en')).toBeNull();
    expect(formatDateTaken('2026-12-07T24:00:00', 'en')).toBeNull();
    expect(formatDateTaken('2026:12:07 17:15:30', 'en')).toBeNull();
  });
});

describe('formatCamera', () => {
  it('names the maker once', () => {
    expect(formatCamera('Canon', 'Canon EOS R5')).toBe('Canon EOS R5');
    expect(formatCamera('NIKON CORPORATION', 'NIKON D850')).toBe('NIKON D850');
    expect(formatCamera('EASTMAN KODAK COMPANY', 'KODAK Z1012 IS DIGITAL CAMERA')).toBe(
      'KODAK Z1012 IS DIGITAL CAMERA',
    );
    expect(formatCamera('OM Digital Solutions', 'OM-1')).toBe('OM-1');
    expect(formatCamera('OnePlus', 'ONEPLUS A6003')).toBe('ONEPLUS A6003');
  });

  it('puts the maker before a model that does not name it, without company words', () => {
    expect(formatCamera('SONY', 'ILCE-7M3')).toBe('SONY ILCE-7M3');
    expect(formatCamera('Apple', 'iPhone 15 Pro')).toBe('Apple iPhone 15 Pro');
    expect(formatCamera('OLYMPUS IMAGING CORP.', 'E-M1MarkII')).toBe('OLYMPUS E-M1MarkII');
    expect(formatCamera('CASIO COMPUTER CO.,LTD.', 'EX-Z750')).toBe('CASIO EX-Z750');
    expect(formatCamera('LEICA CAMERA AG', 'M10')).toBe('LEICA M10');
    expect(formatCamera('Nikon', 'Nikonos V')).toBe('Nikon Nikonos V');
  });

  it('uses whichever part is present', () => {
    expect(formatCamera(undefined, 'X100V')).toBe('X100V');
    expect(formatCamera('FUJIFILM', undefined)).toBe('FUJIFILM');
    expect(formatCamera('NIKON CORPORATION', '  ')).toBe('NIKON');
    expect(formatCamera(' ', undefined)).toBeNull();
    expect(formatCamera(undefined, undefined)).toBeNull();
  });
});

describe('formatShutter', () => {
  it('writes short exposures as fractions of a second', () => {
    expect(formatShutter(0.004, 'en', enT)).toBe('1/250 s');
    expect(formatShutter(1 / 60, 'en', enT)).toBe('1/60 s');
    expect(formatShutter(1 / 8000, 'en', enT)).toBe('1/8000 s');
    expect(formatShutter(0.25, 'en', enT)).toBe('1/4 s');
    expect(formatShutter(0.004, 'zh-CN', zhT)).toBe('1/250 秒');
  });

  it('writes longer exposures as decimal seconds', () => {
    expect(formatShutter(1 / 3, 'en', enT)).toBe('0.3 s');
    expect(formatShutter(1.5, 'en', enT)).toBe('1.5 s');
    expect(formatShutter(2, 'en', enT)).toBe('2 s');
    expect(formatShutter(30, 'zh-CN', zhT)).toBe('30 秒');
  });
});

describe('formatAperture', () => {
  it('writes the f-number to one decimal', () => {
    expect(formatAperture(2.8, 'en')).toBe('ƒ/2.8');
    expect(formatAperture(8, 'en')).toBe('ƒ/8');
    expect(formatAperture(1.78, 'en')).toBe('ƒ/1.8');
  });
});

describe('formatFocalLength', () => {
  it('adds a different 35 mm equivalent', () => {
    expect(formatFocalLength(4.2, 24, 'en', enT)).toBe('4.2 mm (24 mm equivalent)');
    expect(formatFocalLength(4.2, 24, 'zh-CN', zhT)).toBe('4.2 毫米（等效 24 毫米）');
  });

  it('shows one length when both are the same or only one is known', () => {
    expect(formatFocalLength(50, 50, 'en', enT)).toBe('50 mm');
    expect(formatFocalLength(50, null, 'en', enT)).toBe('50 mm');
    expect(formatFocalLength(null, 28, 'en', enT)).toBe('28 mm equivalent');
    expect(formatFocalLength(null, 28, 'zh-CN', zhT)).toBe('等效 28 毫米');
    expect(formatFocalLength(null, null, 'en', enT)).toBeNull();
  });
});

describe('formatExposureBias', () => {
  it('signs the value with a real minus sign', () => {
    expect(formatExposureBias(-0.67, 'en')).toBe('\u22120.7 EV');
    expect(formatExposureBias(-1, 'en')).toBe('\u22121 EV');
    expect(formatExposureBias(0.7, 'en')).toBe('+0.7 EV');
  });

  it('shows no sign for zero', () => {
    expect(formatExposureBias(0, 'en')).toBe('0 EV');
    expect(formatExposureBias(-0.04, 'en')).toBe('0 EV');
  });
});

describe('GPS', () => {
  it('writes degrees and decimal minutes with the hemisphere', () => {
    expect(formatLatitude(37.7749, 'en', enT)).toBe('37° 46.494′ N');
    expect(formatLatitude(-33.8688, 'en', enT)).toBe('33° 52.128′ S');
    expect(formatLongitude(-122.4194, 'en', enT)).toBe('122° 25.164′ W');
    expect(formatLongitude(151.2093, 'en', enT)).toBe('151° 12.558′ E');
  });

  it('puts the hemisphere first in Chinese', () => {
    expect(formatLatitude(37.7749, 'zh-CN', zhT)).toBe('北纬 37° 46.494′');
    expect(formatLongitude(-122.4194, 'zh-CN', zhT)).toBe('西经 122° 25.164′');
  });

  it('carries minutes that round up to 60 into the degrees', () => {
    expect(formatLatitude(10.9999999, 'en', enT)).toBe('11° 0.000′ N');
  });

  it('writes the altitude in whole meters with a real minus sign', () => {
    expect(formatAltitude(52.4, 'en', enT)).toBe('52 m');
    expect(formatAltitude(8848, 'en', enT)).toBe('8,848 m');
    expect(formatAltitude(-3.2, 'en', enT)).toBe('\u22123 m');
    expect(formatAltitude(-0.3, 'en', enT)).toBe('0 m');
    expect(formatAltitude(52, 'zh-CN', zhT)).toBe('52 米');
  });
});

describe('folderOf', () => {
  it('drops the file name', () => {
    expect(folderOf('/Users/ann/Pictures/a.jpg')).toBe('/Users/ann/Pictures');
    expect(folderOf('C:\\Users\\ann\\Pictures\\a.jpg')).toBe('C:\\Users\\ann\\Pictures');
    expect(folderOf('\\\\server\\share\\a.jpg')).toBe('\\\\server\\share');
  });

  it('keeps a root whole', () => {
    expect(folderOf('/a.jpg')).toBe('/');
    expect(folderOf('C:\\a.jpg')).toBe('C:\\');
    expect(folderOf('a.jpg')).toBeNull();
  });
});

describe('inspectorSections', () => {
  const image: OpenedImage = {
    id: 1,
    path: '/Users/ann/Pictures/IMG_0231.jpg',
    name: 'IMG_0231.jpg',
    info: {
      format: 'jpeg',
      width: 6000,
      height: 4000,
      orientation: 1,
      fileSize: 4_200_000,
      animated: false,
      iccProfile: false,
    },
    webviewNative: true,
  };

  const full: ImageMetadata = {
    modifiedMs: new Date(2026, 11, 7, 18, 0).getTime(),
    colorType: 'rgb',
    bitDepth: 8,
    colorProfile: 'Display P3',
    frames: 1,
    exif: {
      make: 'Canon',
      model: 'Canon EOS R5',
      lens: 'RF24-105mm F4 L IS USM',
      dateTaken: '2026-12-07T17:15:30+01:00',
      exposureTime: 0.004,
      fNumber: 2.8,
      iso: 400,
      focalLength: 50,
      exposureBias: -0.7,
      flashFired: false,
      software: 'Firmware 1.8.1',
      artist: 'Ann',
      copyright: '© 2026 Ann',
      gps: { latitude: 37.7749, longitude: -122.4194, altitude: 52 },
    },
  };

  const rows = (sections: Section[], id: string) => {
    const section = sections.find((candidate) => candidate.id === id);
    return section && 'rows' in section
      ? Object.fromEntries(section.rows.map((row) => [row.label, row.value]))
      : undefined;
  };

  it('shows every section of a photo with full EXIF, in order', () => {
    const sections = inspectorSections(image, full, 'en', enT);
    expect(sections.map((section) => section.id)).toEqual([
      'file',
      'camera',
      'exposure',
      'dateTaken',
      'color',
      'location',
      'more',
    ]);
    expect(rows(sections, 'file')).toEqual({
      Name: 'IMG_0231.jpg',
      Kind: 'JPEG image',
      Dimensions: '6000 × 4000 (24 MP)',
      Size: '4.2 MB',
      Modified: plain(formatDateTime(full.modifiedMs!, 'en')),
      Folder: '/Users/ann/Pictures',
    });
    expect(rows(sections, 'camera')).toEqual({
      Model: 'Canon EOS R5',
      Lens: 'RF24-105mm F4 L IS USM',
    });
    expect(rows(sections, 'exposure')).toEqual({
      'Shutter speed': '1/250 s',
      Aperture: 'ƒ/2.8',
      ISO: '400',
      'Focal length': '50 mm',
      'Exposure bias': '\u22120.7 EV',
      Flash: 'Did not fire',
    });
    expect(sections.find((section) => section.id === 'dateTaken')).toMatchObject({
      title: 'Date Taken',
    });
    expect(rows(sections, 'color')).toEqual({
      Profile: 'Display P3',
      Channels: 'RGB, 8-bit',
      'Alpha channel': 'No',
    });
    expect(rows(sections, 'location')).toEqual({
      Latitude: '37° 46.494′ N',
      Longitude: '122° 25.164′ W',
      Altitude: '52 m',
    });
    expect(rows(sections, 'more')).toEqual({
      Artist: 'Ann',
      Copyright: '© 2026 Ann',
      Software: 'Firmware 1.8.1',
    });
  });

  it('shows only the file section before metadata arrives', () => {
    const sections = inspectorSections(image, null, 'en', enT);
    expect(sections.map((section) => section.id)).toEqual(['file']);
    expect(Object.keys(rows(sections, 'file')!)).toEqual([
      'Name',
      'Kind',
      'Dimensions',
      'Size',
      'Folder',
    ]);
  });

  it('shows file and color details for an image without EXIF', () => {
    const metadata: ImageMetadata = {
      modifiedMs: null,
      colorType: 'grayAlpha',
      bitDepth: 16,
      colorProfile: null,
      frames: 1,
      exif: null,
    };
    const sections = inspectorSections(image, metadata, 'zh-CN', zhT);
    expect(sections.map((section) => section.id)).toEqual(['file', 'color']);
    expect(rows(sections, 'color')).toEqual({ 通道: '灰度，16 位', 'Alpha 通道': '有' });
  });

  it('hides blank strings, zero values, and unreadable dates', () => {
    const metadata: ImageMetadata = {
      ...full,
      frames: 24,
      exif: {
        make: '  ',
        model: '',
        dateTaken: '0000-00-00T00:00:00',
        fNumber: 0,
        exposureTime: 0,
        artist: '   ',
      },
    };
    const sections = inspectorSections(image, metadata, 'en', enT);
    expect(sections.map((section) => section.id)).toEqual(['file', 'color', 'animation']);
    expect(rows(sections, 'animation')).toEqual({ Frames: '24' });
  });
});
