// @ts-check
/** What a page says of its connection to the server while it does not follow the work. */

import { clockText } from './clock-text.js';

/** The element of the frame that says so; what sends something names it while the server is lost. */
export const CONNECTION_ID = 'connection';

/** On the button that reads the page again. */
export const READ_AGAIN = 'Read it again';

/**
 * @param {import('./connection.js').Standing} standing
 * @param {Date} now
 * @returns {string} empty while the page follows the work
 */
export function connectionWords({ link, asOf }, now) {
  const at = `This is how it was at ${clockText(asOf, now)}.`;
  switch (link) {
    case 'live':
      return '';
    case 'quiet':
      return `This page does not follow the work by itself. ${at}`;
    case 'lost':
      return `Not connected. ${at} Reconnecting…`;
  }
}
