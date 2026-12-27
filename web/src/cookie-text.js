// @ts-check
/**
 * The text of the cookies the page's scripts keep for the server: read by their exact name, and written
 * for a year, for the pages alone.
 */

/** How long the browser keeps one, in seconds: a year. */
const ONE_YEAR_SECONDS = 31_536_000;

/**
 * The value a `document.cookie` text holds under a name, if it holds one.
 * @param {string} cookies `name=value` pairs separated by `;`
 * @param {string} name
 * @returns {string | null}
 */
export function cookieValue(cookies, name) {
  for (const pair of cookies.split(';')) {
    const at = pair.indexOf('=');
    if (at !== -1 && pair.slice(0, at).trim() === name) {
      return pair.slice(at + 1).trim();
    }
  }
  return null;
}

/** @param {string} name @param {string} value @param {number} seconds */
const written = (name, value, seconds) => `${name}=${value}; Path=/ui; Max-Age=${seconds}; SameSite=Strict; Secure`;

/** The cookie to write to keep a value. @param {string} name @param {string} value */
export const lastingCookie = (name, value) => written(name, value, ONE_YEAR_SECONDS);

/** The cookie to write to forget a value. @param {string} name */
export const goneCookie = (name) => written(name, '', 0);
