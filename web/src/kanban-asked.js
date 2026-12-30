// @ts-check
/**
 * What the board knows of each kind of request: whether a machine is asked for it, whether only the steps
 * of a run show it, which one is sent right after it, what it is about when nothing was picked, and which
 * item its form reads.
 */

import { FIELDS } from './kanban-back.js';
import { holdToLift } from './kanban-card-work.js';
import { copyPicked } from './kanban-new-item.js';
import { ownRun } from './kanban-whose.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */

/** The requests whose form asks something of a machine of the viewer's. @type {ReadonlySet<Ask>} */
export const ASKS_MACHINE = new Set(/** @type {const} */ ([
  'claim', 'stop', 'resume', 'bring-in-base', 'publish', 'retarget', 'go-on-from', 'ask-review', 'go-back',
]));

/** The requests that only the steps of a run show. @type {ReadonlySet<Ask>} */
export const OF_STEPS = new Set(/** @type {const} */ (['tell', 'untell', 'remark', 'ask-review', 'go-back']));

/**
 * The request that one press sends after another, once that one is made: a run hears of a review, or that it
 * is to go back, only when it goes on.
 * @type {Readonly<Partial<Record<Ask, 'resume'>>>}
 */
export const THEN = Object.freeze({ 'ask-review': 'resume', 'go-back': 'resume' });

/**
 * Whether a filled form means the request that can follow it, for those that do not always: a run at work
 * goes back by itself.
 * @type {Readonly<Partial<Record<Ask, (filled: import('./kanban-filled.js').Filled) => boolean>>>}
 */
const IS_MEANT = Object.freeze({ 'go-back': (filled) => filled.text(FIELDS.goesOn) !== '' });

/**
 * What is sent right after a filled form, once that is made; `undefined` when nothing is.
 * @param {Ask} ask
 * @param {import('./kanban-filled.js').Filled} filled
 */
export const followedBy = (ask, filled) => (IS_MEANT[ask]?.(filled) === false ? undefined : THEN[ask]);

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
  publish: (card) => ownRun(card)?.run ?? '',
  retarget: (card) => ownRun(card)?.run ?? '',
  'go-on-from': (card) => ownRun(card)?.run ?? '',
  'ask-review': (card) => ownRun(card)?.run ?? '',
});

/**
 * The item whose words the form of a request shows, by the item it is about and what was picked.
 * @type {Readonly<Partial<Record<Ask, (id: number | null, pick: string) => number | null>>>}
 */
export const READ_FOR = Object.freeze({
  claim: (id) => id,
  new: (_, pick) => copyPicked(pick),
});
