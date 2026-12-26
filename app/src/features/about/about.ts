/**
 * What the About sheet shows (DESIGN.md §10.5): picos's license and
 * copyright, as the installers state them (`tauri.conf.json`), and the
 * third-party notices `tool/notices/generate.ts` writes to
 * `third-party-notices.json`.
 */

export const LICENSE = 'LicenseRef-MITNC-1.1 OR Apache-2.0';
export const COPYRIGHT = '© 2026 The picos contributors';
/** With a trailing slash: the opener scope allows `https://github.com/asingingbird/picos/*`. */
export const REPOSITORY = 'https://github.com/asingingbird/picos/';

/** What a component is, in the order the notices list them. */
export const NOTICE_KINDS = ['font', 'library', 'npm', 'crate'] as const;
export type NoticeKind = (typeof NOTICE_KINDS)[number];

/** A component bundled into picos. */
export interface Notice {
  name: string;
  version: string;
  kind: NoticeKind;
  /** The SPDX expression the component declares, e.g. `MIT OR Apache-2.0`. */
  license: string;
  /** Its license texts, as indices into `Notices.texts`. */
  texts: number[];
}

export interface Notices {
  /** By kind, then name, then version. */
  components: Notice[];
  /** Each distinct license text once. */
  texts: string[];
}

/**
 * The notices. A dynamic import, so Vite puts the 560 KB file in a chunk of
 * its own that loads only when the notices open, not with the window.
 */
export async function loadNotices(): Promise<Notices> {
  const { default: text } = await import('./third-party-notices.json?raw');
  return JSON.parse(text) as Notices;
}

/** The components whose name or license contains every word of `query`, ignoring case. */
export function filterNotices(components: readonly Notice[], query: string): Notice[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...components];
  return components.filter((component) => {
    const haystack = `${component.name} ${component.license}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}
