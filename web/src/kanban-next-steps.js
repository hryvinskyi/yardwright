// @ts-check
/**
 * What the viewer can do next with a card, whether it waits for them, and what they may ask one of
 * their machines to do with it. Pure.
 */

import {
  OVER, claimPage, claimable, decision, handedOver, isMine, standsStill, stoppable, underRun, waitsWithAnswer,
} from './kanban-card-work.js';
import { ownRun } from './kanban-cards.js';
import { GO_ON, STOP_IT, planMove } from './kanban-moves.js';
import { isHeldUp, isWithPeople } from './kanban-runs.js';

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
 * its pull request to them, or their own work needs a decision. A question they answered does not, though its
 * run has yet to read the answer.
 * @param {Card} card
 * @returns {boolean}
 */
export const needsViewer = (card) => card.question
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

/**
 * The columns the next step leads to of an item that waits with what its run answered: it is made ready
 * to be worked on again, or dropped.
 * @type {readonly ColumnId[]}
 */
const AFTER_ANSWER = ['ready', 'history'];

/**
 * What the viewer can do next with a card, the likeliest first: having a run go on that stands still,
 * the moves they may make, or the way on where a move is refused, and stopping their run last. With
 * another member's work that is looking at their claim and writing to them.
 * @param {Card} card
 * @returns {readonly WayOn[]}
 */
export function nextSteps(card) {
  if (card.claim !== null && !card.claim.mine && card.column !== 'qa') {
    return [{ label: 'See the claim', link: claimPage(card) }, writeTo(card.claim)];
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
    ...(standsStill(card) && decision(card) === null ? [GO_ON] : []),
    ...moves.filter(({ label }) => label !== STOP_IT.label),
    ...(stoppable(card) ? [STOP_IT] : []),
    ...(card.claim === null || card.claim.mine ? [] : [writeTo(card.claim)]),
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

/**
 * Whether each thing a machine can be asked for is possible with a card.
 * @type {Readonly<Record<import('./kanban-control.js').OrderKind, (card: Card) => boolean>>}
 */
const POSSIBLE = Object.freeze({
  start: (card) => card.claim === null && card.done === null && ownRun(card) === null && claimable(card),
  stop: stoppable,
  resume: standsStill,
  bring_in_base: (card) => isWithPeople(ownRun(card)?.standing ?? OVER),
});

/**
 * Whether the viewer may ask a machine for this with a card now.
 * @param {Card} card
 * @param {import('./kanban-control.js').OrderKind} kind
 * @returns {boolean}
 */
export const mayAsk = (card, kind) => POSSIBLE[kind](card);
