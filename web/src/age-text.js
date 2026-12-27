// @ts-check
/** How long ago something was, in the words the pages use beside a time. */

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
    return 'just now';
  }
  if (passed < HOUR) {
    return `${Math.floor(passed / MINUTE)} min`;
  }
  return passed < DAY ? `${Math.floor(passed / HOUR)} h` : `${Math.floor(passed / DAY)} d`;
}
