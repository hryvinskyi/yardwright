// @ts-check
/** Amounts in words: how many there are of something, exactly or roughly, how long it took or goes on, and how large a text is. */

/**
 * `one` thing, or `n` of `many`.
 * @param {number} n
 * @param {string} one
 * @param {string} [many]
 * @returns {string}
 */
export const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

const COMPACT = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

/** Roughly how many: `812`, `200K`, `1.2M`. @param {number} n @returns {string} */
export const compactText = (n) => COMPACT.format(n);

const SECOND = 1000;
const MINUTE = 60;
const HOUR = 60 * MINUTE;

/**
 * A length of time by its two largest units, such as `4 s`, `2 min 5 s` or `1 h 3 min`; `null` for
 * less than a second, which is not worth telling.
 * @param {number} ms
 * @returns {string | null}
 */
export function lengthText(ms) {
  const seconds = Math.floor(ms / SECOND);
  if (seconds < 1) {
    return null;
  }
  const [large, unit, small, part] = seconds < HOUR
    ? [Math.floor(seconds / MINUTE), 'min', seconds % MINUTE, 's']
    : [Math.floor(seconds / HOUR), 'h', Math.floor(seconds / MINUTE) % MINUTE, 'min'];
  return [...(large === 0 ? [] : [`${large} ${unit}`]), ...(small === 0 ? [] : [`${small} ${part}`])].join(' ');
}

/**
 * The time a thing goes on for, as a running clock shows it: `0:07`, `12:30`, `1:02:03`.
 * @param {number} ms
 * @returns {string}
 */
export function runningText(ms) {
  const seconds = Math.max(0, Math.floor(ms / SECOND));
  const parts = [Math.floor(seconds / MINUTE) % MINUTE, seconds % MINUTE];
  const hours = Math.floor(seconds / HOUR);
  const [first, ...rest] = hours === 0 ? parts : [hours, ...parts];
  return [String(first), ...rest.map((part) => String(part).padStart(2, '0'))].join(':');
}

const KB = 1000;

/**
 * The size of a text: `812 bytes`, `143 KB`, `3.1 MB`.
 * @param {number} bytes
 * @returns {string}
 */
export function sizeText(bytes) {
  if (bytes < KB) {
    return plural(bytes, 'byte');
  }
  const whole = Math.round(bytes / KB);
  return whole < KB ? `${whole} KB` : `${(bytes / KB / KB).toFixed(1)} MB`;
}
