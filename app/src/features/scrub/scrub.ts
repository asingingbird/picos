/**
 * What the Remove Metadata sheet (DESIGN.md §6.10) shows: the rows of a
 * file's report, whether a copy leaves each out, and the name a copy is
 * offered under. Rust decides what a copy keeps (`picos_core::scrub`);
 * `removesAnything` follows the same rule as `ScrubReport::removes_anything`.
 */
import type { MessageKey } from '../../lib/i18n/en';
import type { Locale } from '../../lib/i18n/format';
import type { GpsPosition, ScrubComment, ScrubOptions, ScrubReport } from '../../lib/ipc/api';
import { formatCamera, formatDateTaken, type Translate } from '../inspector/format';

/** Both switches start on: the profile says what the colors mean, the orientation which way is up. */
export const DEFAULT_OPTIONS: ScrubOptions = { keepColorProfile: true, keepOrientation: true };

export interface ScrubRow {
  /** Unique within one report. */
  id: string;
  label: string;
  value: string | null;
  /** Whether a copy made with the chosen options leaves it out. */
  removed: boolean;
  /** Where the image was taken, which the sheet calls out. */
  location?: boolean;
}

/** How each EXIF orientation that is not upright shows the stored pixels. */
const ORIENTATIONS: Record<number, MessageKey> = {
  2: 'scrub.orientation.mirrored',
  3: 'scrub.orientation.upsideDown',
  4: 'scrub.orientation.flipped',
  5: 'scrub.orientation.mirroredLeft',
  6: 'scrub.orientation.right',
  7: 'scrub.orientation.mirroredRight',
  8: 'scrub.orientation.left',
};

/** Whether a copy made with `options` leaves out anything the file holds. */
export function removesAnything(report: ScrubReport, options: ScrubOptions): boolean {
  return (
    report.exif !== null ||
    report.xmp ||
    report.iptc ||
    report.comments.length > 0 ||
    report.trailer ||
    report.other > 0 ||
    (report.colorProfile !== null && !options.keepColorProfile) ||
    (report.orientation !== null && !options.keepOrientation)
  );
}

/** `31.2304° N, 121.4737° E` (`北纬 31.2304°，东经 121.4737°`): four decimals, about 11 m. */
export function formatLocation(gps: GpsPosition, locale: Locale, t: Translate): string {
  const degrees = (value: number) =>
    `${new Intl.NumberFormat(locale, { minimumFractionDigits: 4, maximumFractionDigits: 4 }).format(Math.abs(value))}°`;
  return t('scrub.locationValue', {
    latitude: t(gps.latitude < 0 ? 'inspector.south' : 'inspector.north', { value: degrees(gps.latitude) }),
    longitude: t(gps.longitude < 0 ? 'inspector.west' : 'inspector.east', { value: degrees(gps.longitude) }),
  });
}

/** A comment as one line: `Keyword: text`, or whichever of the two it has. */
function commentText(comment: ScrubComment): string | null {
  if (comment.keyword !== null && comment.text !== null) return `${comment.keyword}: ${comment.text}`;
  return comment.keyword ?? comment.text;
}

/**
 * The sheet's list for `report`, the location first, in the order a person
 * would look for them; each says whether a copy made with `options` leaves
 * it out.
 */
export function scrubRows(report: ScrubReport, options: ScrubOptions, locale: Locale, t: Translate): ScrubRow[] {
  const rows: ScrubRow[] = [];
  const add = (id: string, label: MessageKey, value: string | null, removed = true, location = false) =>
    rows.push({ id, label: t(label), value, removed, ...(location ? { location } : {}) });
  const exif = report.exif;
  if (exif) {
    if (exif.gps) add('location', 'scrub.location', formatLocation(exif.gps, locale, t), true, true);
    const camera = formatCamera(exif.make, exif.model);
    if (camera) add('camera', 'scrub.camera', camera);
    const taken = exif.dateTaken ? formatDateTaken(exif.dateTaken, locale) : null;
    if (taken) add('dateTaken', 'scrub.dateTaken', taken);
    if (exif.artist) add('artist', 'scrub.artist', exif.artist);
    if (exif.copyright) add('copyright', 'scrub.copyright', exif.copyright);
    if (exif.software) add('software', 'scrub.software', exif.software);
    add('exif', 'scrub.exif', t('scrub.exifValue'));
  }
  if (report.xmp) add('xmp', 'scrub.xmp', t('scrub.xmpValue'));
  if (report.iptc) add('iptc', 'scrub.iptc', t('scrub.iptcValue'));
  report.comments.forEach((comment, index) => add(`comment${index}`, 'scrub.comment', commentText(comment)));
  if (report.trailer) add('trailer', 'scrub.trailer', t('scrub.trailerValue'));
  if (report.other > 0) add('other', 'scrub.other', t('scrub.otherValue'));
  if (report.colorProfile) {
    const name = report.colorProfile.description ?? t('scrub.colorProfileUnnamed');
    add('colorProfile', 'scrub.colorProfile', name, !options.keepColorProfile);
  }
  const turn = report.orientation === null ? undefined : ORIENTATIONS[report.orientation];
  if (turn) add('orientation', 'scrub.orientation', t(turn), !options.keepOrientation);
  return rows;
}

/**
 * Where the save dialog suggests writing a copy of `path`: the same folder,
 * the name `rename(name)` gives, and the same extension.
 */
export function cleanPath(path: string, rename: (stem: string) => string): string {
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1;
  const name = path.slice(cut);
  const dot = name.lastIndexOf('.');
  if (dot <= 0) return `${path.slice(0, cut)}${rename(name)}`;
  return `${path.slice(0, cut)}${rename(name.slice(0, dot))}${name.slice(dot)}`;
}
