// @ts-check
/**
 * What the page itself says in an entry of a session: of a call that was refused, whether it can be
 * allowed, of a review, what it came to or why to nothing, and of a text, that a part of it is missing.
 * Pure.
 */

import { sizeText } from './amount-text.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-references.js').Link} Link */
/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */
/** @typedef {import('./kanban-steps.js').Refusal} Refusal */

/** What is said where a part of a text is missing. @param {number} bytes */
export const cutText = (bytes) => `… ${tr('{size} left out', { size: sizeText(bytes) })} …`;

/** @param {string} text @param {Link | null} [link] */
const piece = (text, link = null) => ({ text, link });

/**
 * What is said of each refusal, given where the commands of the run's machine are changed.
 * @type {Readonly<Record<Refusal, (commands: Link | null) => LinkedText>>}
 */
const REFUSALS = Object.freeze({
  can_allow: (commands) => (commands === null
    ? [piece(tr('Nobody can allow one action while the agent works. Once this run is over, add the command to “commands” in the run settings on this machine, and later runs may use it.'))]
    : trWith('Nobody can allow one action while the agent works. Once this run is over, add the command in {commands} of this machine, and later runs may use it.', {
      commands: piece(tr('“Commands…”'), commands),
    }).map((one) => (typeof one === 'object' ? one : piece(one ?? '')))),
  never: () => [piece(tr('No setting allows this.'))],
  unknown: () => [],
});

/**
 * What the person who runs an agent can do about a call that was refused; nothing where nobody knows why it was.
 * @param {Refusal} refused
 * @param {Link | null} commands where the commands of the run's machine are changed; `null` when that takes
 *   its files
 * @returns {LinkedText}
 */
export const refusalWords = (refused, commands) => REFUSALS[refused](commands);

/** @type {Readonly<Record<import('./kanban-steps.js').ReviewDecision, string>>} */
const DECIDED = Object.freeze({ approve: tr('Approved'), revise: tr('Asked for changes') });

/**
 * What a review came to, and how many of its findings are missing; `null` when none is.
 * @param {import('./kanban-steps.js').Review} review
 * @returns {{ decided: string, missing: string | null }}
 */
export function reviewWords({ decision, findings, leftOut }) {
  const foundNothing = decision === 'approve' && findings.length === 0 && leftOut === 0;
  return {
    decided: foundNothing ? tr('Approved. It found nothing to change.') : DECIDED[decision],
    missing: leftOut === 0 ? null : trCount('1 more is not kept here.', '{count} more are not kept here.', leftOut),
  };
}

/** What a review is called that the person asked for. */
export const REQUESTED = tr('Review you asked for');

/**
 * What a review is called, and what else is to be said of it at once.
 * @param {import('./kanban-steps.js').Review['onRequest']} onRequest
 * @returns {{ name: string, more: string | null }}
 */
export const reviewTitle = (onRequest) => (onRequest === null
  ? { name: tr('Review'), more: null }
  : { name: REQUESTED, more: onRequest.unshown ? tr('It covers work that the pull request does not show yet.') : null });

/** @type {Readonly<Record<import('./kanban-steps.js').WhyNotReviewed, string>>} */
const UNDECIDED = Object.freeze({
  stopped: tr('It was stopped before it decided anything.'),
  limit: tr('It reached a limit before it decided anything.'),
  work_changed: tr('The reviewer changed the work, so what it says does not count.'),
  failed: tr('It could not be done.'),
});

/** Why a review decided nothing. @param {import('./kanban-steps.js').WhyNotReviewed} why @returns {string} */
export const noReviewWords = (why) => UNDECIDED[why];
