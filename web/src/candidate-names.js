// @ts-check
/** What the changes of a report are called in a sentence. */

import { trCount, trList } from './translate.js';

/** How many names a sentence holds before it only counts the rest. */
const MOST_NAMES = 5;

/**
 * The names of the changes at these places, in a row.
 * @param {Pick<import('./candidate-report.js').CandidateReport, 'changes'>} report
 * @param {readonly number[]} places
 */
export function namesOf({ changes }, places) {
  const names = places.flatMap((place) => changes[place]?.name ?? []);
  const shown = names.length > MOST_NAMES ? names.slice(0, MOST_NAMES - 1) : names;
  return trList(shown.length === names.length ? names : [...shown, trCount('{count} more', '{count} more', names.length - shown.length)]);
}
