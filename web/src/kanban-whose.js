// @ts-check
/**
 * Whose a card is, and the run on it that is the viewer's own. Pure.
 */

import { isAtWork, waitsForPerson } from './kanban-runs.js';

/** @typedef {import('./kanban-cards.js').Card} Card */

/**
 * Whose a card is: who holds the item, or who completed it; `null` when nobody does.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Person | null}
 */
export const personOf = ({ claim, done }) => claim?.holder ?? done?.by ?? null;

/**
 * The run on a card, when the viewer runs it.
 * @param {Card} card
 * @returns {import('./kanban-cards.js').RunTag | null}
 */
export const ownRun = ({ claim, run }) => ((claim?.mine ?? run?.runner?.mine) === true ? run : null);

/**
 * Whether the viewer runs a run on the card that goes on only as long as a process does its work.
 * @param {Card} card
 * @returns {boolean}
 */
export function hasOwnRunAtWork(card) {
  const run = ownRun(card);
  return run !== null && isAtWork(run.standing) && !waitsForPerson(run.standing);
}
