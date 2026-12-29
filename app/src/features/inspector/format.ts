/**
 * Text for the info panel: pure functions from an image and its metadata to
 * the sections the inspector shows, each left out when it has nothing to
 * show. Numbers and dates follow the UI language through `Intl`; words come
 * from the message catalogs through `t`.
 */
import type { MessageKey } from '../../lib/i18n/en';
import type { Locale, Params } from '../../lib/i18n/format';
import type {
  ExifSummary,
  ImageFormat,
  ImageMetadata,
  OpenedImage,
  RawFormat,
  VideoFormat,
} from '../../lib/ipc/api';
import { formatTimecode } from '../video/video-edit.svelte';

/** Looks up a message in the current language (`t` from `lib/i18n`). */
export type Translate = (key: MessageKey, params?: Params) => string;

export type SectionId =
  | 'file'
  | 'video'
  | 'camera'
  | 'exposure'
  | 'dateTaken'
  | 'color'
  | 'animation'
  | 'location'
  | 'more';

export interface Row {
  label: string;
  value: string;
}

/** A titled group of label/value rows, or a title over one line of text. */
export type Section =
  | { id: SectionId; title: string; rows: Row[] }
  | { id: SectionId; title: string; text: string };

/** U+2212, the minus sign, instead of the hyphen `Intl` prints for en and zh-CN. */
const MINUS = '\u2212';

const FORMAT_NAMES: Record<ImageFormat, string> = {
  jpeg: 'JPEG',
  png: 'PNG',
  gif: 'GIF',
  webp: 'WebP',
  bmp: 'BMP',
  ico: 'ICO',
  tiff: 'TIFF',
  avif: 'AVIF',
  jxl: 'JPEG XL',
  heif: 'HEIF',
  dng: 'DNG',
  cr2: 'Canon CR2',
  cr3: 'Canon CR3',
  nef: 'Nikon NEF',
  arw: 'Sony ARW',
  orf: 'Olympus ORF',
  rw2: 'Panasonic RW2',
  pef: 'Pentax PEF',
  srw: 'Samsung SRW',
  raf: 'Fujifilm RAF',
  mp4: 'MP4',
  mov: 'QuickTime',
  webm: 'WebM',
};

const VIDEO_FORMATS: Record<VideoFormat, true> = {
  mp4: true,
  mov: true,
  webm: true,
};

/** RAW formats, which show the preview the camera embeds and say so in their kind. */
const RAW_FORMATS: Record<RawFormat, true> = {
  dng: true,
  cr2: true,
  cr3: true,
  nef: true,
  arw: true,
  orf: true,
  rw2: true,
  pef: true,
  srw: true,
  raf: true,
};

/** The info panel's kind of a file: `JPEG image`, `Canon CR3 (preview)`, `MP4 video`. */
export function formatKind(format: ImageFormat, t: Translate): string {
  const name = FORMAT_NAMES[format];
  if (Object.hasOwn(VIDEO_FORMATS, format)) {
    return t('inspector.videoKindValue', { format: name });
  }
  return Object.hasOwn(RAW_FORMATS, format)
    ? t('format.rawPreview', { format: name })
    : t('inspector.kindValue', { format: name });
}

/** Decimal units and the fraction digits macOS's Finder shows for each. */
const SIZE_UNITS: readonly (readonly [unit: string, digits: number])[] = [
  ['KB', 0],
  ['MB', 1],
  ['GB', 2],
  ['TB', 2],
];

/**
 * How pixel counts are grouped: millions in English (`24 MP`), ten
 * thousands (万) in Chinese (`2400 万像素`).
 */
const PIXEL_COUNT: Record<Locale, { unit: number; digits: number }> = {
  en: { unit: 1_000_000, digits: 1 },
  'zh-CN': { unit: 10_000, digits: 0 },
};

const CHANNEL_MODELS: Record<ImageMetadata['colorType'], MessageKey> = {
  gray: 'inspector.gray',
  grayAlpha: 'inspector.gray',
  rgb: 'inspector.rgb',
  rgba: 'inspector.rgb',
  cmyk: 'inspector.cmyk',
};

/**
 * Trailing words of a camera maker's name that only say it is a company:
 * `NIKON CORPORATION`, `OLYMPUS IMAGING CORP.`, `CASIO COMPUTER CO.,LTD.`.
 */
const CORPORATE_WORDS: Record<string, true> = {
  ag: true,
  camera: true,
  co: true,
  company: true,
  computer: true,
  corp: true,
  corporation: true,
  digital: true,
  electric: true,
  electronics: true,
  film: true,
  gmbh: true,
  imaging: true,
  inc: true,
  industries: true,
  international: true,
  limited: true,
  ltd: true,
  optical: true,
  photo: true,
  solutions: true,
};

/** `DateTimeOriginal` as `image_metadata` sends it, with an optional UTC offset. */
const EXIF_DATE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:([+-])(\d{2}):(\d{2}))?$/;

function formatNumber(
  locale: Locale,
  value: number,
  maximumFractionDigits = 0,
  options?: Intl.NumberFormatOptions,
): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits, ...options }).format(value);
}

function roundTo(value: number, digits: number): number {
  const scale = 10 ** digits;
  return Math.round(value * scale) / scale;
}

/** A trimmed string, or null when there is nothing in it. */
function text(value: string | null | undefined): string | null {
  const trimmed = value?.trim();
  return trimmed ? trimmed : null;
}

/** EXIF writes 0 for values a camera did not record, such as the aperture of a manual lens. */
function positive(value: number | undefined): number | null {
  return value !== undefined && Number.isFinite(value) && value > 0 ? value : null;
}

/** Decimal sizes with the precision macOS uses: `512 bytes`, `245 KB`, `4.2 MB`, `1.23 GB`. */
export function formatFileSize(bytes: number, locale: Locale): string {
  if (bytes < 1000) {
    return new Intl.NumberFormat(locale, {
      style: 'unit',
      unit: 'byte',
      unitDisplay: 'long',
    }).format(bytes);
  }
  let value = bytes / 1000;
  for (const [index, [unit, digits]] of SIZE_UNITS.entries()) {
    // Round before choosing, so 999,999 bytes reads `1 MB`, not `1,000 KB`.
    if (index === SIZE_UNITS.length - 1 || roundTo(value, digits) < 1000) {
      return `${formatNumber(locale, value, digits)} ${unit}`;
    }
    value /= 1000;
  }
  throw new Error('unreachable');
}

/** `6000 × 4000 (24 MP)`; the pixel count is left out when it rounds to zero. */
export function formatDimensions(width: number, height: number, locale: Locale, t: Translate): string {
  const size = `${width} × ${height}`;
  const { unit, digits } = PIXEL_COUNT[locale];
  const count = roundTo((width * height) / unit, digits);
  if (count === 0) return size;
  const value = formatNumber(locale, count, digits, { useGrouping: false });
  return t('inspector.dimensionsValue', { size, pixels: t('inspector.megapixels', { value }) });
}

/** A file time in the user's time zone: `Dec 7, 2026, 5:15 PM`. */
export function formatDateTime(ms: number, locale: Locale): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(ms);
}

/**
 * `ExifSummary.dateTaken` as the camera's clock showed it, followed by the
 * offset from UTC when the file records one: `Dec 7, 2026, 5:15 PM GMT+8`.
 * Null for the placeholder dates some cameras write, such as
 * `0000-00-00T00:00:00`.
 */
export function formatDateTaken(value: string, locale: Locale): string | null {
  const match = EXIF_DATE.exec(value);
  if (!match) return null;
  const [year, month, day, hour, minute, second] = match.slice(1, 7).map(Number) as [
    number,
    number,
    number,
    number,
    number,
    number,
  ];
  const date = new Date(0);
  date.setUTCFullYear(year, month - 1, day);
  date.setUTCHours(hour, minute, second);
  // Date rolls invalid fields over (month 0, February 30); those are not dates.
  if (year === 0 || date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day || hour > 23) {
    return null;
  }
  // Formatted in UTC so the viewer's own time zone does not shift the camera's clock.
  const shown = new Intl.DateTimeFormat(locale, {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: 'UTC',
  }).format(date);
  const [, , , , , , , sign, offsetHours, offsetMinutes] = match;
  if (!sign || !offsetHours || !offsetMinutes) return shown;
  const hours = Number(offsetHours);
  const minutes = Number(offsetMinutes);
  if (hours === 0 && minutes === 0) return `${shown} GMT`;
  const signText = sign === '-' ? MINUS : '+';
  return `${shown} GMT${signText}${hours}${minutes ? `:${offsetMinutes}` : ''}`;
}

/**
 * The maker and model as one name, without saying the maker twice:
 * `Canon` + `Canon EOS R5` is `Canon EOS R5`, `NIKON CORPORATION` +
 * `NIKON D850` is `NIKON D850`, `SONY` + `ILCE-7M3` is `SONY ILCE-7M3`.
 */
export function formatCamera(make: string | undefined, model: string | undefined): string | null {
  const maker = text(make);
  const name = text(model);
  const brand = maker ? brandWords(maker) : [];
  if (!name) return brand.length ? brand.join(' ') : null;
  const lower = name.toLowerCase();
  // The model already names the maker when it starts with one of the maker's
  // words followed by a non-alphanumeric character (`OM` + `OM-1`, not `Nikon` + `Nikonos V`).
  const named = brand.some((word) => {
    const prefix = word.toLowerCase();
    return lower.startsWith(prefix) && !/[\p{L}\p{N}]/u.test(lower.charAt(prefix.length));
  });
  if (brand.length === 0 || named) return name;
  return `${brand.join(' ')} ${name}`;
}

/** The maker's name without trailing company words; keeps at least one word. */
function brandWords(make: string): string[] {
  const words = make.split(/[\s,]+/).filter(Boolean);
  while (words.length > 1) {
    const last = words[words.length - 1]!.replace(/\.+$/, '').toLowerCase();
    if (!Object.hasOwn(CORPORATE_WORDS, last)) break;
    words.pop();
  }
  return words;
}

/** `1/250 s` for a quarter second or less, otherwise `0.3 s`, `2 s`, `1.5 s` (as exiftool prints them). */
export function formatShutter(seconds: number, locale: Locale, t: Translate): string {
  const value =
    seconds < 0.25001
      ? `1/${formatNumber(locale, Math.round(1 / seconds), 0, { useGrouping: false })}`
      : formatNumber(locale, seconds, 1);
  return t('inspector.seconds', { value });
}

/** `ƒ/2.8`, `ƒ/8`. */
export function formatAperture(fNumber: number, locale: Locale): string {
  return `ƒ/${formatNumber(locale, fNumber, 1)}`;
}

/**
 * `4.2 mm (24 mm equivalent)`, or just `50 mm` when the 35 mm equivalent is
 * the same; null when neither is recorded.
 */
export function formatFocalLength(
  focal: number | null,
  equivalent: number | null,
  locale: Locale,
  t: Translate,
): string | null {
  const mm = (value: number) => t('inspector.millimeters', { value: formatNumber(locale, value, 1) });
  if (focal === null) {
    return equivalent === null ? null : t('inspector.focalEquivalentOnly', { equivalent: mm(equivalent) });
  }
  if (equivalent === null || roundTo(equivalent, 1) === roundTo(focal, 1)) return mm(focal);
  return t('inspector.focalEquivalent', { focal: mm(focal), equivalent: mm(equivalent) });
}

/** `+0.7 EV`, `−1.3 EV`, `0 EV`. */
export function formatExposureBias(ev: number, locale: Locale): string {
  const value = formatNumber(locale, ev, 1, { signDisplay: 'exceptZero' }).replace('-', MINUS);
  return `${value} EV`;
}

/** `37° 46.494′`: whole degrees and minutes to three decimals, about 2 m. */
function formatDegrees(value: number, locale: Locale): string {
  const thousandths = Math.round(Math.abs(value) * 60_000);
  const degrees = Math.floor(thousandths / 60_000);
  const minutes = (thousandths % 60_000) / 1000;
  const minutesText = formatNumber(locale, minutes, 3, { minimumFractionDigits: 3 });
  return `${formatNumber(locale, degrees)}° ${minutesText}′`;
}

/** `37° 46.494′ N` (`北纬 37° 46.494′` in Chinese); south is negative. */
export function formatLatitude(latitude: number, locale: Locale, t: Translate): string {
  const value = formatDegrees(latitude, locale);
  return t(latitude < 0 ? 'inspector.south' : 'inspector.north', { value });
}

/** `122° 25.164′ W` (`西经 122° 25.164′` in Chinese); west is negative. */
export function formatLongitude(longitude: number, locale: Locale, t: Translate): string {
  const value = formatDegrees(longitude, locale);
  return t(longitude < 0 ? 'inspector.west' : 'inspector.east', { value });
}

/** `52 m`; below sea level `−3 m`. */
export function formatAltitude(meters: number, locale: Locale, t: Translate): string {
  // `|| 0` turns −0 (from −0.3 m) into 0, which Intl would print as `-0`.
  const value = formatNumber(locale, Math.round(meters) || 0).replace('-', MINUS);
  return t('inspector.meters', { value });
}

/** The folder holding `path`, keeping a root such as `/` or `C:\` whole. */
export function folderOf(path: string): string | null {
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  if (cut < 0) return null;
  const folder = path.slice(0, cut);
  if (folder === '' || /^[A-Za-z]:$/.test(folder)) return path.slice(0, cut + 1);
  return folder;
}

/**
 * The inspector's sections for `image`, in display order, leaving out each
 * section with nothing to show. `metadata` is null until `image_metadata`
 * answers, or when it fails; the file section then shows what opening the
 * image already told.
 */
export function inspectorSections(
  image: OpenedImage,
  metadata: ImageMetadata | null,
  locale: Locale,
  t: Translate,
): Section[] {
  const { info } = image;
  const exif: ExifSummary = metadata?.exif ?? {};
  const sections: Section[] = [];
  const add = (id: SectionId, title: MessageKey, rows: [MessageKey, string | null][]) => {
    const shown = rows.flatMap(([label, value]) => (value === null ? [] : [{ label: t(label), value }]));
    if (shown.length > 0) sections.push({ id, title: t(title), rows: shown });
  };

  const modified = metadata?.modifiedMs ?? null;
  add('file', 'inspector.file', [
    ['inspector.name', image.name],
    ['inspector.kind', formatKind(info.format, t)],
    ['inspector.dimensions', formatDimensions(info.width, info.height, locale, t)],
    ['inspector.size', formatFileSize(info.fileSize, locale)],
    ['inspector.modified', modified === null ? null : formatDateTime(modified, locale)],
    ['inspector.folder', folderOf(image.path)],
  ]);

  if (info.video) {
    const v = info.video;
    add('video', 'inspector.video', [
      ['inspector.duration', formatTimecode(v.durationSecs)],
      [
        'inspector.frameRate',
        v.fps > 0 ? t('inspector.frameRateValue', { value: formatNumber(locale, v.fps, 2) }) : null,
      ],
      ['inspector.frames', v.frameCount > 0 ? formatNumber(locale, v.frameCount) : null],
      ['inspector.videoCodec', v.videoCodec ?? null],
      ['inspector.audioCodec', v.hasAudio ? (v.audioCodec ?? null) : t('inspector.noAudio')],
    ]);
    return sections;
  }

  add('camera', 'inspector.camera', [
    ['inspector.model', formatCamera(exif.make, exif.model)],
    ['inspector.lens', text(exif.lens)],
  ]);

  const shutter = positive(exif.exposureTime);
  const fNumber = positive(exif.fNumber);
  const iso = positive(exif.iso);
  const bias = exif.exposureBias;
  const flash = exif.flashFired;
  add('exposure', 'inspector.exposure', [
    ['inspector.shutter', shutter === null ? null : formatShutter(shutter, locale, t)],
    ['inspector.aperture', fNumber === null ? null : formatAperture(fNumber, locale)],
    ['inspector.iso', iso === null ? null : formatNumber(locale, iso, 0, { useGrouping: false })],
    [
      'inspector.focalLength',
      formatFocalLength(positive(exif.focalLength), positive(exif.focalLength35), locale, t),
    ],
    ['inspector.exposureBias', bias === undefined ? null : formatExposureBias(bias, locale)],
    [
      'inspector.flash',
      flash === undefined ? null : t(flash ? 'inspector.flashFired' : 'inspector.flashNotFired'),
    ],
  ]);

  const taken = exif.dateTaken === undefined ? null : formatDateTaken(exif.dateTaken, locale);
  if (taken !== null) sections.push({ id: 'dateTaken', title: t('inspector.dateTaken'), text: taken });

  if (metadata) {
    const alpha = metadata.colorType === 'rgba' || metadata.colorType === 'grayAlpha';
    const model = t(CHANNEL_MODELS[metadata.colorType]);
    add('color', 'inspector.color', [
      ['inspector.profile', text(metadata.colorProfile)],
      ['inspector.channels', t('inspector.channelsValue', { model, bits: metadata.bitDepth })],
      ['inspector.alpha', t(alpha ? 'inspector.hasAlpha' : 'inspector.noAlpha')],
    ]);
    add('animation', 'inspector.animation', [
      ['inspector.frames', metadata.frames > 1 ? formatNumber(locale, metadata.frames) : null],
    ]);
  }

  const { gps } = exif;
  if (gps) {
    const { altitude } = gps;
    add('location', 'inspector.location', [
      ['inspector.latitude', formatLatitude(gps.latitude, locale, t)],
      ['inspector.longitude', formatLongitude(gps.longitude, locale, t)],
      ['inspector.altitude', altitude === undefined ? null : formatAltitude(altitude, locale, t)],
    ]);
  }

  add('more', 'inspector.more', [
    ['inspector.artist', text(exif.artist)],
    ['inspector.copyright', text(exif.copyright)],
    ['inspector.software', text(exif.software)],
  ]);
  return sections;
}
