/** The GitHub release picos compares itself with (DESIGN.md §8.3, §10.4). */
import { isNewerVersion } from './semver';

/** GitHub's latest published release: not a draft and not a pre-release. */
export const LATEST_RELEASE_API = 'https://api.github.com/repos/asingingbird/picos/releases/latest';
/** Release pages; the opener capability allows exactly this prefix. */
export const RELEASES_PAGE = 'https://github.com/asingingbird/picos/releases';

export interface Release {
  /** The version without the tag's `v`, e.g. `0.2.0`. */
  version: string;
  /** The release page. */
  url: string;
}

/** The release in a `releases/latest` response if it is newer than `current`, else null. */
export function newerRelease(response: unknown, current: string): Release | null {
  if (typeof response !== 'object' || response === null) return null;
  const { tag_name: tag, html_url: url } = response as Record<string, unknown>;
  if (typeof tag !== 'string' || !isNewerVersion(tag, current)) return null;
  return {
    version: tag.replace(/^v/, ''),
    url: typeof url === 'string' && url.startsWith(`${RELEASES_PAGE}/`) ? url : `${RELEASES_PAGE}/latest`,
  };
}
