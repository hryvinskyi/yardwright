// @ts-check
/**
 * The address of an editor that the person names themselves, with `{path}` where the file goes and
 * `{line}` where its line goes. The page only follows it, as it follows any address, so an address that the
 * browser would open by itself is refused. It is read sign by sign and not by `URL`, which drops the tabs and
 * the new lines that such an address could hide its scheme behind.
 */

/**
 * What is wrong with a pattern: it holds other signs than the visible ones of ASCII; it is too long; no
 * scheme begins it; its scheme is one that the browser opens; or it does not hold `{path}` exactly once.
 * @typedef {'signs' | 'long' | 'scheme' | 'browser' | 'path'} PatternFault
 */

export const LONGEST_PATTERN = 500;

const VISIBLE = /^[\x21-\x7e]*$/;

const SCHEME = /^([a-z][a-z0-9+.-]*):/i;

/** The schemes a browser opens itself, and in some of them runs what the address holds. @type {ReadonlySet<string>} */
const OF_BROWSERS = new Set([
  'about', 'blob', 'data', 'file', 'filesystem', 'ftp', 'http', 'https', 'javascript', 'vbscript', 'view-source', 'ws', 'wss',
]);

/** @param {string} pattern @returns {PatternFault | null} */
export function patternFault(pattern) {
  if (!VISIBLE.test(pattern)) {
    return 'signs';
  }
  if (pattern.length > LONGEST_PATTERN) {
    return 'long';
  }
  const scheme = SCHEME.exec(pattern)?.[1];
  if (scheme === undefined) {
    return 'scheme';
  }
  if (OF_BROWSERS.has(scheme.toLowerCase())) {
    return 'browser';
  }
  return pattern.split('{path}').length === 2 ? null : 'path';
}

/** A path as it stands in an address. @param {string} path an absolute one */
export const inAddress = (path) => path.split('/').map(encodeURIComponent).join('/');

/**
 * The address of a file by a pattern without a fault. After `?` or `#` the path is one value, so its
 * slashes are written in signs too.
 * @param {string} pattern
 * @param {string} path an absolute one
 * @param {number | null} line `null` for a folder, which opens as at its first line
 */
export function addressBy(pattern, path, line) {
  const value = pattern.search(/[?#]/);
  const isValue = value !== -1 && value < pattern.indexOf('{path}');
  const written = isValue ? encodeURIComponent(path) : inAddress(path);
  return pattern.replace(/\{(path|line)\}/g, (_, what) => (what === 'path' ? written : String(line ?? 1)));
}
