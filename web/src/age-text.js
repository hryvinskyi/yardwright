// @ts-check
/** How long ago something was, in the words the pages use beside a time. */

import { tr } from './translate.js';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** Whether something was under a minute ago, or at a time the clock places after `now`. @param {Date} at @param {Date} now */
export const isJustNow = (at, now) => now.getTime() - at.getTime() < MINUTE;

/**
 * `just now`, or whole minutes, hours or days, the rest dropped.
 * @param {Date} at
 * @param {Date} now
 * @returns {string}
 */
export function ageText(at, now) {
  if (isJustNow(at, now)) {
    return tr('just now');
  }
  const passed = now.getTime() - at.getTime();
  if (passed < HOUR) {
    return tr('{count} min', { count: Math.floor(passed / MINUTE) });
  }
  return passed < DAY ? tr('{count} h', { count: Math.floor(passed / HOUR) }) : tr('{count} d', { count: Math.floor(passed / DAY) });
}
