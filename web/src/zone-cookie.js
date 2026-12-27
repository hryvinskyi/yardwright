// @ts-check
/**
 * The cookie that tells the server the viewer's UTC offset, so that a page counts "today" from the
 * viewer's own midnight: whole minutes east of UTC, written only when it changed.
 */

import { cookieValue, lastingCookie } from './cookie-text.js';

/** The cookie's name. */
export const ZONE_COOKIE = 'dibs_tz';

/**
 * The cookie to write for a viewer `offsetMinutes` east of UTC, or `null` when `cookies` already
 * holds that offset.
 * @param {string} cookies the current `document.cookie`
 * @param {number} offsetMinutes minutes east of UTC, as `-Date#getTimezoneOffset()` gives them
 * @returns {string | null}
 */
export function zoneCookie(cookies, offsetMinutes) {
  const value = String(Math.trunc(offsetMinutes) || 0);
  if (cookieValue(cookies, ZONE_COOKIE) === value) {
    return null;
  }
  return lastingCookie(ZONE_COOKIE, value);
}
