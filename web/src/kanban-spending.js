// @ts-check
/**
 * What a run took of what it may take, parsed, and the words for it: for the member who runs it alone.
 */

import { compactText, lengthText } from './amount-text.js';
import { count, flag, nullable, record } from './shape.js';
import { tr, trList } from './translate.js';

/**
 * How much of one thing a run took.
 * @typedef {object} Measure
 * @property {number} taken
 * @property {boolean} partial whether part of it is not known, so that the run took this much at least
 * @property {number | null} limit the most it may take; `null` when nothing limits it
 */

/**
 * What a run took so far: the time of its work in milliseconds, the cost of its agents in millionths
 * of a US dollar, the tokens they read and wrote, and how many times the work went back to them.
 * @typedef {{ time: Measure, cost: Measure, tokens: Measure, fixes: Measure }} Spending
 */

/** @type {import('./shape.js').Parse<Measure>} */
const measure = (value, path) => {
  const raw = record(value, path);
  return {
    taken: count(raw.taken, `${path}.taken`),
    partial: flag(raw.partial, `${path}.partial`),
    limit: nullable(count)(raw.limit, `${path}.limit`),
  };
};

/** @type {import('./shape.js').Parse<Spending>} */
export const spending = (value, path) => {
  const raw = record(value, path);
  return {
    time: measure(raw.time_ms, `${path}.time_ms`),
    cost: measure(raw.cost_micros, `${path}.cost_micros`),
    tokens: measure(raw.tokens, `${path}.tokens`),
    fixes: measure(raw.fixes, `${path}.fixes`),
  };
};

const MICROS = 1_000_000;

/** Less than this in millionths of a dollar shows no cent. */
const CENT = 10_000;

/** @param {number} micros @returns {string} */
const dollars = (micros) => `$${(micros / MICROS).toFixed(micros > 0 && micros < CENT ? 4 : 2)}`;

/** @param {number} ms @returns {string} */
const time = (ms) => lengthText(ms) ?? tr('under a second');

/**
 * How much of its limit was taken. Where nothing is known of what was taken, only the limit is told.
 * @param {Measure} measured
 * @param {(amount: number) => string} write
 * @returns {string}
 */
function measureWords({ taken, partial, limit }, write) {
  if (partial && taken === 0) {
    return limit === null ? tr('unknown') : tr('unknown, {limit} at most', { limit: write(limit) });
  }
  const told = partial ? tr('at least {amount}', { amount: write(taken) }) : write(taken);
  return limit === null ? told : tr('{amount} of {limit}', { amount: told, limit: write(limit) });
}

/**
 * What the run took, each thing under its name.
 * @param {Spending} spent
 * @returns {readonly { name: string, words: string }[]}
 */
export const spendingWords = (spent) => [
  { name: tr('Worked'), words: measureWords(spent.time, time) },
  { name: tr('Cost'), words: measureWords(spent.cost, dollars) },
  { name: tr('Tokens'), words: measureWords(spent.tokens, compactText) },
  { name: tr('Fix rounds'), words: measureWords(spent.fixes, String) },
];

/**
 * How much of a thing is left; `null` where nothing limits it, or nothing is known of what was taken.
 * @param {Measure} measured
 * @param {string} nothing what is said when all of it was taken
 * @param {(amount: number) => string} write
 * @returns {string | null}
 */
function leftOf({ taken, partial, limit }, nothing, write) {
  if (limit === null || (partial && taken === 0)) {
    return null;
  }
  if (taken >= limit) {
    return nothing;
  }
  const left = write(limit - taken);
  return partial ? tr('at most {amount}', { amount: left }) : left;
}

/**
 * How much time and money a run has left, in a sentence; `null` when neither is limited and known.
 * @param {Pick<Spending, 'time' | 'cost'>} spent
 * @returns {string | null}
 */
export function leftWords(spent) {
  const left = [leftOf(spent.time, tr('no time'), time), leftOf(spent.cost, tr('no money'), dollars)].filter((words) => words !== null);
  return left.length === 0 ? null : tr('The run has {left} left.', { left: trList(left) });
}
