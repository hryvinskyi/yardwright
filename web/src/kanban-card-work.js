// @ts-check
/**
 * How the work on a card stands: what holds it back and which of that a person may lift, whether
 * somebody can claim it, whether a run works on it, stands still, can be stopped or left it to people,
 * and the words for that. Pure.
 */

import { pullNamed } from './kanban-pull-names.js';
import { isMeant } from './kanban-pulls.js';
import { qaHold } from './kanban-qa.js';
import { plain } from './kanban-references.js';
import {
  IN_QA, SILENT, UNDECIDED, UNTOLD, canGoOn, canStop, isAtWork, isWithPeople, runLabel, stateLabel, waitsForPerson,
} from './kanban-runs.js';
import { ownRun } from './kanban-whose.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').Reason} Reason */

/**
 * The holds of a card a person may lift: all but the question of a run at work on it.
 * @param {Card} card
 * @returns {readonly import('./kanban-references.js').Hold[]}
 */
export const liftable = (card) =>
  card.reasons.flatMap((reason) => (reason.kind === 'hold' && !reason.question ? [reason.hold] : []));

/**
 * The hold of a card that a person has to decide about: the one its last check left, or the first.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Hold | null}
 */
export const decision = (card) => qaHold(card) ?? liftable(card).find((hold) => hold.needsPerson) ?? null;

/**
 * The hold that keeps a card where it is, which is the one lifting means when nobody picked another:
 * in Needs you the one a person decides about, elsewhere the one its last check left, or the first.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Hold | null}
 */
export const holdToLift = (card) => (card.column === 'needs_you' ? decision(card) : qaHold(card) ?? liftable(card)[0]) ?? null;

/** Whether a run is being made ready for the item of a card, which it claims by itself. @param {Card} card */
const isMadeReady = ({ claim, done, run }) => claim === null && done === null && run?.standing.state === 'preparing';

/**
 * Whether the last check of the work on a card left it to a person: the hold it left still stands, and
 * no run is being made ready for the item, which such a hold does not keep from its work.
 * @param {Card} card
 * @returns {boolean}
 */
export const isLeftToPerson = (card) => qaHold(card) !== null && !isMadeReady(card);

/**
 * Whether a card waits under the question of a run, answered or not: the run takes its question back
 * once it read the answer.
 * @param {Card} card
 * @returns {boolean}
 */
export const underQuestion = ({ reasons }) => reasons.some((reason) => reason.kind === 'hold' && reason.question);

/**
 * Whether a run works on a card. One its machine told of is at work until it is over, or until its
 * work went silent: its machine is gone then, unless the run waits for a person, which may take long.
 * Of another run only its claim is known, or the question it waits under.
 * @param {Card} card
 * @returns {boolean}
 */
export function underRun(card) {
  const { run, claim } = card;
  return run === null
    ? claim?.byRun === true || underQuestion(card)
    : isAtWork(run.standing) && (claim?.silent !== true || waitsForPerson(run.standing));
}

/** Whether the viewer claimed the item of a card by hand. @param {Pick<Card, 'claim'>} card */
const isHeldByHand = ({ claim }) => claim?.mine === true && !claim.byRun;

/**
 * Whether the viewer has a pull request in review under a claim that they made themselves.
 * @param {Card} card
 * @param {import('./kanban-pull-names.js').PullName} meant
 * @returns {boolean}
 */
export const hasInReview = (card, meant) => isHeldByHand(card) && card.column === 'review'
  && card.pulls.some((pull) => pull.state === 'open' && isMeant(pull, meant));

/**
 * Whether a start was to go on in the pull request that the viewer has in review, with no run at work on it: that
 * is the one start which a claim made by hand leaves possible.
 * @param {Card} card
 * @param {import('./kanban-control.js').Order} order
 * @returns {boolean}
 */
export function wasForReview(card, { asked }) {
  const from = asked?.from ?? null;
  const named = from?.kind === 'pull' && from.way === 'go_on' ? pullNamed(from.pr) : null;
  return named !== null && hasInReview(card, named) && !underRun(card);
}

/** Whether a card has a run, at work or over. @param {Card} card */
export const hasRun = (card) => card.run !== null || underRun(card);

/**
 * Whether the run on a card did its part, so the work is people's now.
 * @param {Card} card
 * @returns {boolean}
 */
export const handedOver = ({ run, column }) => (run === null ? column === 'review' : isWithPeople(run.standing));

/**
 * Whether an item nobody holds waits for a person with what its run answered: the run is over, and left
 * the item held until somebody lifts its hold.
 * @param {Card} card
 * @returns {boolean}
 */
export const waitsWithAnswer = ({ claim, run }) => claim === null && run?.standing.state === 'answered';

/** Whether the viewer runs the work on a card. @param {Card} card */
export const isMine = ({ claim, run }) => claim?.mine ?? run?.runner?.mine ?? false;

/**
 * What the run on a card waits for its person with: a question, or the pull request it left to people.
 * Of a run that told nothing of itself the card alone says it.
 * @param {Card} card
 * @returns {'waiting_for_answer' | 'waiting_for_person' | null}
 */
function ownWait(card) {
  const { run } = card;
  if (run !== null && !isAtWork(run.standing)) {
    return null;
  }
  const state = run?.standing.state;
  if (state === 'waiting_for_answer' || state === 'waiting_for_person') {
    return state;
  }
  if (underQuestion(card)) {
    return 'waiting_for_answer';
  }
  return handedOver(card) ? 'waiting_for_person' : null;
}

/**
 * What the run on a card waits for its person with, or what they have to decide about its item: in
 * Needs you that comes first, whatever the run waits for itself, as its work gets no further. Its
 * question comes before it until it is answered, which is told of the viewer's own runs alone. In
 * another column the run goes on under such a hold, as one that is made ready for its item does.
 * @param {Card} card
 * @returns {ReturnType<typeof ownWait> | 'decision'}
 */
export function waitOn(card) {
  const wait = ownWait(card);
  const asks = wait === 'waiting_for_answer' && (card.question || !isMine(card));
  const isOver = card.run !== null && !isAtWork(card.run.standing);
  return asks || isOver || card.column !== 'needs_you' || decision(card) === null ? wait : 'decision';
}

/** Whether the run on a card stands still for no other cause than that nothing was heard of its work for long. @param {Card} card */
export function isSilent(card) {
  const { claim, run } = card;
  return claim?.silent === true && (run === null ? ownWait(card) === null : canGoOn(run, true) && !canGoOn(run, false));
}

/** Whether the run on a card goes on only once its person has it do so. @param {Card} card */
export const isStuck = (card) => isSilent(card) || (card.run !== null && canGoOn(card.run, false));

/**
 * How the work of the run on a card stands, in words that agree with where the card is. Its machine
 * told where the run stands; the item may have gone further since, to QA or under a hold that a person
 * decides about, and then the card says that: in QA what the check came to, once there is one of the
 * work as it stands. A run that is over says how it ended.
 * @param {Card} card one with a run
 * @returns {import('./kanban-runs.js').Label}
 */
export function workLabel(card) {
  const { column, run, qa } = card;
  const over = run !== null && !isAtWork(run.standing);
  if (column === 'qa' && !over) {
    return qa?.standing === 'current' ? qa.label : IN_QA;
  }
  const told = run === null ? null : runLabel(run.standing, run.tended);
  if (over || isStuck(card)) {
    return told ?? SILENT;
  }
  const wait = waitOn(card);
  if (wait === null) {
    return told ?? UNTOLD;
  }
  return wait === 'decision' ? UNDECIDED : stateLabel(wait);
}

/**
 * The run on a card that the viewer may ask something of: their own, while the claim it works under
 * stands, or while it is made ready to claim the item. The card of an item that nobody holds still names
 * the run that worked on it last, when a person has something of it to decide.
 * @param {Card} card
 * @returns {import('./kanban-cards.js').RunTag | null}
 */
export const runToAsk = (card) => (card.claim !== null || isMadeReady(card) ? ownRun(card) : null);

/**
 * Whether a run of the viewer's on a card stands still until they have it go on.
 * @param {Card} card
 * @returns {boolean}
 */
export function standsStill(card) {
  const run = runToAsk(card);
  return run !== null && canGoOn(run, card.claim?.silent === true);
}

/**
 * Whether a run of the viewer's on a card can be stopped now.
 * @param {Card} card
 * @returns {boolean}
 */
export const stoppable = (card) => canStop(runToAsk(card)?.standing ?? OVER);

/** Where a run stands that nothing more happens in. @type {import('./kanban-runs.js').Standing} */
export const OVER = { state: 'stopped', heldUp: false, round: 1, checks: null, place: null };

/**
 * The page of the claim on a card, where its conversation is and, once it went silent, the way to
 * take it over.
 * @param {Card} card
 * @returns {import('./kanban-references.js').Link}
 */
export const claimPage = (card) => ({ href: `/ui/claims/${card.id}`, outside: false });

/**
 * @template {Reason['kind']} K
 * @typedef {{ [P in K]: { kind: P } & Extract<Reason, { kind: P }> }[K]} ReasonOf
 */

/**
 * What each kind of reason says, after the words "It".
 * @type {{ [K in Reason['kind']]: (reason: ReasonOf<K>) => string }}
 */
const SAYS = {
  hold: ({ hold, question }) => {
    if (question) {
      return tr('waits until its run has the answer to a question');
    }
    const { label, item, needsPerson } = hold;
    const words = plain(hold.text);
    const until = `${label.charAt(0).toLowerCase()}${label.slice(1)}${item === null ? '' : ` (${item.label})`}`;
    return needsPerson ? tr('waits for a decision: {words}', { words }) : tr('waits {until}: {words}', { until, words });
  },
  item: ({ ticket }) => tr('waits for {label}', { label: ticket.label }),
  area: ({ area, holder, handsOver }) => (handsOver
    ? tr('needs {area}, which {handle} holds for clean-up', { area: area.label, handle: holder.handle })
    : tr('needs {area}, which {handle} holds', { area: area.label, handle: holder.handle })),
};

/**
 * What a reason says, after the word "It".
 * @template {Reason['kind']} K
 * @param {ReasonOf<K>} reason
 * @returns {string}
 */
export const reasonText = (reason) => SAYS[reason.kind](reason);

/**
 * Whether an item nobody holds can be claimed: it is ready, or it only waits for areas that a claim
 * may wait for itself.
 * @param {Card} card
 * @returns {boolean}
 */
export const claimable = ({ column, reasons }) => column === 'ready'
  || (reasons.length > 0 && reasons.every((reason) => reason.kind === 'area' && reason.handsOver));
