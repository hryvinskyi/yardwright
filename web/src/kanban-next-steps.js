// @ts-check
/**
 * What the viewer can do next with a card, whether it waits for them, and what they may ask one of
 * their machines to do with it. Pure.
 */

import {
  OVER, claimPage, claimable, decision, handedOver, hasInReview, isLeftToPerson, isMine, isWithoutRun, runToAsk, standsStill, stoppable, underRun,
  waitsWithAnswer,
} from './kanban-card-work.js';
import { GO_ON, LIFT_IT, STOP_IT, planMove } from './kanban-moves.js';
import { isHeldUp, isWithPeople } from './kanban-runs.js';
import { ownRun } from './kanban-whose.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-moves.js').WayOn} WayOn */

/**
 * Writing to whoever holds a card.
 * @param {import('./kanban-cards.js').Claim} claim
 * @returns {WayOn}
 */
const writeTo = ({ holder: { handle } }) => ({ label: `Write to ${handle}…`, request: 'write', pick: handle });

/**
 * Whether the card waits for the viewer: a run of theirs asks them, was held up, answered them or left
 * its pull request to them, or their own work needs a decision, wherever its card is when its last check
 * left one. A question they answered does not, though its run has yet to read the answer.
 * @param {Card} card
 * @returns {boolean}
 */
export const needsViewer = (card) => card.question
  || (isMine(card) && isLeftToPerson(card))
  || (card.column === 'needs_you' && isMine(card)
    && (decision(card) !== null || (card.run !== null && (isHeldUp(card.run.standing) || isWithPeople(card.run.standing)))));

/**
 * The columns a card's next step leads to, by the column it is in, the likeliest first.
 * @type {Readonly<Record<ColumnId, readonly ColumnId[]>>}
 */
const ONWARD = Object.freeze({
  ready: ['working'],
  waiting: ['ready'],
  working: ['review', 'qa', 'ready'],
  checks: [],
  review: ['qa'],
  needs_you: ['working'],
  qa: ['working'],
  history: [],
});

/** The columns of finished work, where no move lifts a hold. @type {ReadonlySet<ColumnId>} */
const CHECKED = new Set(/** @type {const} */ (['qa', 'history']));

/**
 * The columns the next step leads to of an item that waits with what its run answered: it is made ready
 * to be worked on again, or dropped.
 * @type {readonly ColumnId[]}
 */
const AFTER_ANSWER = ['ready', 'history'];

/**
 * What the viewer can do next with a card, the likeliest first: deciding what the check of finished work
 * left for a person, having a run go on that stands still, the moves they may make, or the way on where a
 * move is refused, and stopping their run last. With another member's work that is looking at their claim
 * and writing to them, and in QA taking it back too; what holds it up is theirs to decide.
 * @param {Card} card
 * @returns {readonly WayOn[]}
 */
export function nextSteps(card) {
  const theirs = card.claim?.mine === false ? card.claim : null;
  if (theirs !== null && card.column !== 'qa') {
    return [{ label: 'See the claim', link: claimPage(card) }, writeTo(theirs)];
  }
  const onward = new Set(waitsWithAnswer(card) ? AFTER_ANSWER : ONWARD[card.column]);
  if (underRun(card) && handedOver(card)) {
    onward.add('qa');
  }
  const moves = [...onward].flatMap((to) => {
    const plan = planMove(card, to);
    if (plan.ok) {
      return [{ label: plan.label, request: plan.request }];
    }
    return plan.next === null ? [] : [plan.next];
  });
  const steps = [
    ...(theirs === null && CHECKED.has(card.column) && isLeftToPerson(card) ? [LIFT_IT] : []),
    ...(standsStill(card) && decision(card) === null ? [GO_ON] : []),
    ...moves.filter(({ label }) => label !== STOP_IT.label),
    ...(stoppable(card) ? [STOP_IT] : []),
    ...(theirs === null ? [] : [writeTo(theirs)]),
  ];
  return steps.filter(({ label }, at) => steps.findIndex((step) => step.label === label) === at);
}

/**
 * Whether the viewer records the pull requests of a card: it is their own work, and no run records
 * them by itself.
 * @param {Card} card
 * @returns {boolean}
 */
export const recordsPulls = (card) => card.claim?.mine === true && card.column !== 'qa' && !underRun(card);

/** Whether the pull request of the viewer's run waits for them. @param {Card} card */
const waitsAtItsPull = (card) => isWithPeople(runToAsk(card)?.standing ?? OVER);

/**
 * Whether each thing a machine can be asked for is possible with a card.
 * @type {Readonly<Record<import('./kanban-control.js').OrderKind, (card: Card) => boolean>>}
 */
const POSSIBLE = Object.freeze({
  start: (card) => card.claim === null && ownRun(card) === null && claimable(card),
  stop: stoppable,
  resume: standsStill,
  bring_in_base: waitsAtItsPull,
  publish: waitsAtItsPull,
  retarget: waitsAtItsPull,
  go_on_from: waitsAtItsPull,
});

/**
 * Whether the viewer may ask a machine for this with a card now.
 * @param {Card} card
 * @param {import('./kanban-control.js').OrderKind} kind
 * @returns {boolean}
 */
export const mayAsk = (card, kind) => POSSIBLE[kind](card);

/**
 * Whether the viewer may ask for the same once more after it came to nothing. A start they may ask for under
 * their own claim too, since it may have been for the pull request which that claim has in review.
 * @param {Card} card
 * @param {import('./kanban-control.js').OrderKind} kind
 * @returns {boolean}
 */
export const mayAskAgain = (card, kind) => mayAsk(card, kind) || (kind === 'start' && isWithoutRun(card));

/**
 * Whether agents can be given a pull request of an item: the item is free for them, or the viewer has that very
 * one in review themselves, with no run on it. The run then takes the claim over.
 * @param {Card} card
 * @param {import('./kanban-pulls.js').Meant} meant the pull request
 * @returns {boolean}
 */
export const mayBeginIn = (card, meant) => mayAsk(card, 'start') || (hasInReview(card, meant) && !underRun(card));
