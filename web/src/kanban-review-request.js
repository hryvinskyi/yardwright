// @ts-check
/**
 * Asking for a review of a pull request that waits for its person: when that can be done, and what is
 * said where it cannot. The run hears one thing at a time, so a request takes the place that words to
 * its agent would have. Pure.
 */

import { isWithPeople } from './kanban-runs.js';
import { roomOfWords, roomToSay } from './kanban-words.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-filled.js').Filled} Filled */

/**
 * That a review can be asked for now, or why only later.
 * @typedef {{ kind: 'can' } | { kind: 'later', why: string }} ReviewAsk
 */

/** @type {ReviewAsk} */
const CAN = Object.freeze({ kind: 'can' });

/** @type {ReviewAsk} */
const LATER = Object.freeze({ kind: 'later', why: tr('You can ask for a review once the pull request waits for you.') });

/** @type {ReviewAsk} */
const AFTER_WORDS = Object.freeze({
  kind: 'later',
  why: tr('Only one thing can wait for the run. To ask for a review, have it go on with what you said first, or take that back.'),
});

/**
 * What is said of a review in each room, by whether the pull request waits for its person; nothing where
 * the run will not hear anything, or hears an answer first.
 * @type {Readonly<Record<import('./kanban-words.js').Room, (isWaiting: boolean) => ReviewAsk | null>>}
 */
const ASKS = Object.freeze({
  write: (isWaiting) => (isWaiting ? CAN : LATER),
  waits: () => LATER,
  taken: () => LATER,
  rests: (isWaiting) => (isWaiting ? AFTER_WORDS : LATER),
  held: () => null,
  asks: () => null,
  unheard: () => null,
  gone: () => null,
  over: () => null,
});

/**
 * Whether a review of a run can be asked for now; `null` when its yw cannot do that, when one is asked for
 * already, and when the run hears nothing more.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended' | 'wishes'>} run
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'taken' | 'forReviewer'> | null} words what waits for the run
 * @param {import('./kanban-whose.js').RunClaim} claim
 * @returns {ReviewAsk | null}
 */
export function reviewAskOf(run, words, claim) {
  if (run.wishes?.takes.includes('review') !== true || (words !== null && words.forReviewer !== null)) {
    return null;
  }
  const room = words === null ? roomToSay(run, claim) : roomOfWords(run, words, claim);
  return ASKS[room](isWithPeople(run.standing));
}

/** Why nothing is added to a request for a review: it would go to the reviewer, and not to the agent. */
export const REVIEW_WAITS = tr('Your request for a review waits. Send this to the agent once the reviewer has looked, or take the request back first.');

/** What the reviewer is asked to look at in a form that nobody changed. */
export const LOOK_AT = tr('Look for mistakes, missed cases and missing tests.');

/** What the reviewer is asked when the person wrote nothing: a request has some words. */
const LOOK_AT_ALL = 'Look at the whole pull request.';

/** The field of the form that holds the profile whose reviewer looks, empty for the usual one. */
export const REVIEWER = 'reviewer';

/**
 * What a request for a review holds. Where nobody could be chosen, it names nobody.
 * @param {Filled} filled
 * @returns {{ text: string, wish: { to: 'reviewer', agents?: { profile: string | null } } }}
 */
export function reviewSent(filled) {
  const [profile] = filled.all(REVIEWER);
  return {
    text: filled.text('text') || LOOK_AT_ALL,
    wish: { to: 'reviewer', ...(profile === undefined ? {} : { agents: { profile: profile || null } }) },
  };
}
