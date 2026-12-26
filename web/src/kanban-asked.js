// @ts-check
/**
 * What the board knows of each kind of request: whether a machine is asked for it, whether only the steps
 * of a run show it, what it is about when nothing was picked, and which item its form reads.
 */

import { holdToLift } from './kanban-card-work.js';
import { ownRun } from './kanban-cards.js';
import { copyPicked } from './kanban-new-item.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */

/** The requests a machine of the viewer's is asked for. @type {ReadonlySet<Ask>} */
export const ASKS_MACHINE = new Set(/** @type {const} */ (['claim', 'stop', 'resume', 'bring-in-base']));

/** The requests that only the steps of a run show. @type {ReadonlySet<Ask>} */
export const OF_STEPS = new Set(/** @type {const} */ (['tell', 'untell', 'remark']));

/**
 * What each request is about when nothing was picked with it, for those that depend on what the card
 * shows as the form opens: the hold that keeps the card where it is, or the run on it.
 * @type {Readonly<Partial<Record<Ask, (card: import('./kanban-cards.js').Card) => string>>>}
 */
export const MEANT = Object.freeze({
  lift: (card) => String(holdToLift(card)?.id ?? ''),
  stop: (card) => ownRun(card)?.run ?? '',
  resume: (card) => ownRun(card)?.run ?? '',
  'bring-in-base': (card) => ownRun(card)?.run ?? '',
});

/**
 * The item whose words the form of a request shows, by the item it is about and what was picked.
 * @type {Readonly<Partial<Record<Ask, (id: number | null, pick: string) => number | null>>>}
 */
export const READ_FOR = Object.freeze({
  claim: (id) => id,
  new: (_, pick) => copyPicked(pick),
});
