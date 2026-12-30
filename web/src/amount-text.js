// @ts-check
/** Amounts in words: how many there are of something, exactly or roughly, how long it took or goes on, and how large a text is. */

import { tr, trCount, trNumber } from './translate.js';

/**
 * `one` thing, or `n` of `many`.
 * @param {number} n
 * @param {string} one
 * @param {string} [many]
 * @returns {string}
 */
export const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** Roughly how many: `812`, `200K`, `1.2M`. @param {number} n @returns {string} */
export const compactText = (n) => trNumber(n, { notation: 'compact', maximumFractionDigits: 1 });

const SECOND = 1000;
const MINUTE = 60;
const HOUR = 60 * MINUTE;

const inHours = (/** @type {number} */ count) => tr('{count} h', { count });
const inMinutes = (/** @type {number} */ count) => tr('{count} min', { count });
const inSeconds = (/** @type {number} */ count) => tr('{count} s', { count });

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
  /** @type {[number, (count: number) => string][]} */
  const units = seconds < HOUR
    ? [[Math.floor(seconds / MINUTE), inMinutes], [seconds % MINUTE, inSeconds]]
    : [[Math.floor(seconds / HOUR), inHours], [Math.floor(seconds / MINUTE) % MINUTE, inMinutes]];
  return units.filter(([count]) => count > 0).map(([count, inUnit]) => inUnit(count)).join(' ');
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
    return trCount('1 byte', '{count} bytes', bytes);
  }
  const whole = Math.round(bytes / KB);
  return whole < KB
    ? tr('{size} KB', { size: whole })
    : tr('{size} MB', { size: trNumber(bytes / KB / KB, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) });
}
