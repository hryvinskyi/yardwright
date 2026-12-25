// @ts-check
/**
 * How the work on a card stands: what holds it back and which of that a person may lift, whether
 * somebody can claim it, whether a run works on it, stands still, can be stopped or left it to people.
 * Pure.
 */

import { ownRun } from './kanban-cards.js';
import { plain } from './kanban-references.js';
import { canGoOn, canStop, isAtWork, isWithPeople, waitsForPerson } from './kanban-runs.js';

/** @typedef {import('./kanban-cards.js').Card} Card */

/**
 * The holds of a card a person may lift: all but the question of a run at work on it.
 * @param {Card} card
 * @returns {readonly import('./kanban-references.js').Hold[]}
 */
const liftable = (card) =>
  card.reasons.flatMap((reason) => (reason.kind === 'hold' && !reason.question ? [reason.hold] : []));

/**
 * The first hold of a card that a person has to decide about.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Hold | null}
 */
export const decision = (card) => liftable(card).find((hold) => hold.needsPerson) ?? null;

/**
 * The hold that keeps a card where it is, which is the one lifting means when nobody picked another:
 * in Needs you the one a person decides about, elsewhere the first.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Hold | null}
 */
export const holdToLift = (card) => (card.column === 'needs_you' ? decision(card) : liftable(card)[0]) ?? null;

/**
 * Whether a run works on a card. One its machine told of is at work until it is over, or until its
 * work went silent: its machine is gone then, unless the run waits for a person, which may take long.
 * Of another run only its claim is known, or the question it waits under.
 * @param {Card} card
 * @returns {boolean}
 */
export const underRun = ({ run, claim, reasons }) => (run === null
  ? claim?.byRun === true || reasons.some((reason) => reason.kind === 'hold' && reason.question)
  : isAtWork(run.standing) && (claim?.silent !== true || waitsForPerson(run.standing)));

/**
 * Whether the run on a card did its part, so the work is people's now.
 * @param {Card} card
 * @returns {boolean}
 */
export const handedOver = ({ run, column }) => (run === null ? column === 'review' : isWithPeople(run.standing));

/**
 * Whether a run of the viewer's on a card stands still until they have it go on.
 * @param {Card} card
 * @returns {boolean}
 */
export function standsStill(card) {
  const run = ownRun(card);
  return run !== null && canGoOn(run, card.claim?.silent === true);
}

/**
 * Whether a run of the viewer's on a card can be stopped now.
 * @param {Card} card
 * @returns {boolean}
 */
export const stoppable = (card) => canStop(ownRun(card)?.standing ?? OVER);

/** Where a run stands that nothing more happens in. @type {import('./kanban-runs.js').Standing} */
const OVER = { state: 'stopped', heldUp: false, round: 1, checks: null };

/**
 * The page of the claim on a card, where its conversation is and, once it went silent, the way to
 * take it over.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Link}
 */
export const claimPage = (card) => ({ href: `/ui/claims/${card.id}`, outside: false });

/**
 * What each kind of reason says, after the words "It".
 * @type {{ [K in import('./kanban-cards.js').Reason['kind']]:
 *   (reason: Extract<import('./kanban-cards.js').Reason, { kind: K }>) => string }}
 */
const SAYS = {
  hold: ({ hold, question }) => {
    if (question) {
      return 'waits until its run has the answer to a question';
    }
    const { label, item, needsPerson } = hold;
    const wait = needsPerson
      ? 'for a decision'
      : `${label.charAt(0).toLowerCase()}${label.slice(1)}${item === null ? '' : ` (${item.label})`}`;
    return `waits ${wait}: ${plain(hold.text)}`;
  },
  item: ({ ticket }) => `waits for ${ticket.label}`,
  area: ({ area, holder, handsOver }) => `needs ${area.label}, which ${holder.handle} holds${handsOver ? ' for clean-up' : ''}`,
};

/**
 * What a reason says, after the word "It".
 * @template {import('./kanban-cards.js').Reason['kind']} K
 * @param {Extract<import('./kanban-cards.js').Reason, { kind: K }>} reason
 * @returns {string}
 */
export const reasonText = (reason) => {
  /** @type {(reason: Extract<import('./kanban-cards.js').Reason, { kind: K }>) => string} */
  const says = SAYS[/** @type {K} */ (reason.kind)];
  return says(reason);
};

/**
 * Whether an item nobody holds can be claimed: it is ready, or it only waits for areas that a claim
 * may wait for itself.
 * @param {Card} card
 * @returns {boolean}
 */
export const claimable = ({ column, reasons }) => column === 'ready'
  || (reasons.length > 0 && reasons.every((reason) => reason.kind === 'area' && reason.handsOver));
