// @ts-check
/** How long ago something was, in the words the pages use beside a time. */

import { tr } from './translate.js';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/**
 * `just now` under a minute, and for a time the clock places after `now`; then whole minutes, hours
 * or days, the rest dropped.
 * @param {Date} at
 * @param {Date} now
 * @returns {string}
 */
export function ageText(at, now) {
  const passed = now.getTime() - at.getTime();
  if (passed < MINUTE) {
    return tr('just now');
  }
  if (passed < HOUR) {
    return tr('{count} min', { count: Math.floor(passed / MINUTE) });
  }
  return passed < DAY ? tr('{count} h', { count: Math.floor(passed / HOUR) }) : tr('{count} d', { count: Math.floor(passed / DAY) });
}
