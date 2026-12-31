// @ts-check
/**
 * What moving a card to a column means. A column shows how far the work got, so a move is either a
 * request the server knows — claim, hold, lift, release, another stage, another place in the queue,
 * having a run go on — or a refusal that says why and, where there is one, the way on. Nothing here
 * changes a card: the server answers the request, and the board is read again.
 */

import {
  claimPage, claimable, decision, handedOver, holdToLift, reasonText, runToAsk, standsStill, stoppable, underRun, waitsWithAnswer,
} from './kanban-card-work.js';
import { columnName } from './kanban-columns.js';
import { isWithPeople } from './kanban-runs.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */

/**
 * A request a person can make about a card, by name.
 * @typedef {'claim' | 'hold' | 'lift' | 'release' | 'reorder' | 'to-qa' | 'from-qa' | 'to-work' | 'drop'
 *   | 'stop' | 'resume' | 'bring-in-base' | 'publish' | 'retarget' | 'go-on-from' | 'record-pr' | 'write'} Request
 */

/**
 * The way on after a refusal: a request, with what is picked for it, or a page of this service or of
 * the tracker.
 * @typedef {{ label: string, request: Request, pick?: string }
 *   | { label: string, link: import('./kanban-references.js').Link }} WayOn
 */

/**
 * @typedef {{ ok: true, request: Request, label: string } | { ok: false, why: string, next: WayOn | null }} Plan
 */

/**
 * @param {Request} request
 * @param {string} label
 * @returns {Plan}
 */
const allow = (request, label) => ({ ok: true, request, label });

/**
 * @param {string} why
 * @param {WayOn | null} [next]
 * @returns {Plan}
 */
const refuse = (why, next = null) => ({ ok: false, why, next });

/** @type {{ label: string, request: Request }} */
const CLAIM_IT = { label: tr('Claim it…'), request: 'claim' };

/** @type {{ label: string, request: Request }} */
export const STOP_IT = { label: tr('Stop the run…'), request: 'stop' };

/** @type {{ label: string, request: Request }} */
export const GO_ON = { label: tr('Have it go on…'), request: 'resume' };

/** @type {{ label: string, request: Request }} */
export const DROP_IT = { label: tr('Drop it…'), request: 'drop' };

/** @type {{ label: string, request: Request }} */
export const LIFT_IT = { label: tr('Lift the hold…'), request: 'lift' };

/** @type {{ label: string, request: Request }} */
const RECORD_PR = { label: tr('Record a pull request…'), request: 'record-pr' };

/**
 * The way on with an item nobody holds: claiming it, or stopping the viewer's run that is being made
 * ready for it, which claims it itself.
 * @param {Card} card
 * @returns {WayOn | null}
 */
function wayIn(card) {
  if (runToAsk(card) !== null) {
    return stoppable(card) ? STOP_IT : null;
  }
  return claimable(card) ? CLAIM_IT : null;
}

/**
 * Why a card cannot start now, with the way on from its first reason. When that is a hold, the one named
 * is the one that lifting means, which another hold can stand before.
 * @param {Card} card
 * @returns {Plan}
 */
function notYet(card) {
  const [first] = card.reasons;
  if (first === undefined) {
    return refuse(tr('It cannot be claimed now.'));
  }
  if (claimable(card)) {
    return refuse(tr('It {why}. Claim it, and the claim waits for the area.', { why: reasonText(first) }), CLAIM_IT);
  }
  if (first.kind !== 'hold') {
    return refuse(tr('It {why}.', { why: reasonText(first) }), { label: tr('Open {label}', { label: first.ticket.label }), link: first.ticket.main });
  }
  const hold = holdToLift(card);
  return hold === null
    ? refuse(tr('It {why}.', { why: reasonText(first) }))
    : refuse(tr('It {why}.', { why: reasonText({ kind: 'hold', hold, question: false }) }), LIFT_IT);
}

/**
 * A column a person's request may lead to. Checks is none: it holds what the checks judge now.
 * @typedef {Exclude<ColumnId, 'checks'>} Goal
 */

/**
 * Where an item nobody holds may go.
 * @type {{ [C in Goal]: (card: Card) => Plan }}
 */
const OPEN = {
  ready: (card) => (card.reasons[0]?.kind === 'hold' ? allow(LIFT_IT.request, LIFT_IT.label) : notYet(card)),
  waiting: () => allow('hold', tr('Hold it…')),
  working: (card) => {
    if (runToAsk(card) !== null) {
      return refuse(tr('A run of yours is being prepared for this item, and claims it by itself.'), wayIn(card));
    }
    return claimable(card) ? allow(CLAIM_IT.request, CLAIM_IT.label) : notYet(card);
  },
  review: (card) => refuse(tr('Nobody has claimed this item, so there is no pull request to review.'), wayIn(card)),
  needs_you: () => refuse(tr('yw puts a card here when work somebody claimed waits for a person.')),
  qa: (card) => refuse(tr('QA checks finished work, and nobody has claimed this item.'), wayIn(card)),
  history: () => refuse(
    tr('Only a merge, a completion or a drop ends work, and yw never merges for you.'),
    DROP_IT,
  ),
};

/**
 * Where an item may go that waits with what its run answered. It is worked on again once the hold of
 * that run is lifted, and there is no pull request and no finished work of it to move on.
 * @type {{ [C in Goal]: (card: Card) => Plan }}
 */
const ANSWERED = {
  ...OPEN,
  working: () => refuse(tr('Its run answered. Lift the hold to have the item worked on again.'), LIFT_IT),
  review: () => refuse(tr('Its run gave an answer and opened no pull request, so there is none to review.'), LIFT_IT),
  qa: () => refuse(tr('QA checks finished work, and the run on this item only gave an answer.'), LIFT_IT),
};

/**
 * Where the viewer's own claim goes when they take it back to work. A claim in review is never silent,
 * so silent work is in work already, and stands elsewhere only because its run was last there.
 * @param {Card} card
 * @returns {Plan}
 */
function backToWork({ column, claim, run }) {
  if (column === 'needs_you') {
    return allow(LIFT_IT.request, LIFT_IT.label);
  }
  return claim?.silent === true && run !== null
    ? refuse(
      tr('Its run went silent, and the card stands where the run last was.'),
      { label: tr('Release it…'), request: 'release' },
    )
    : allow('to-work', tr('Take it back to work…'));
}

/**
 * Where the viewer's own claim may go.
 * @type {{ [C in Goal]: (card: Card) => Plan }}
 */
const OWN = {
  ready: () => allow('release', tr('Release it…')),
  waiting: (card) => refuse(
    tr('You hold {label}. Release it first, then put it on hold.', { label: card.ticket.label }),
    { label: tr('Release it…'), request: 'release' },
  ),
  working: backToWork,
  review: () => allow(RECORD_PR.request, RECORD_PR.label),
  needs_you: () => refuse(tr('yw puts a card here when the work waits for a person.')),
  qa: () => allow('to-qa', tr('Hand it to QA…')),
  history: () => refuse(tr('Only a merge, a completion or a drop ends work, and yw never merges for you.')),
};

/**
 * Where another member's claim may go.
 * @param {Card} card
 * @param {import('./kanban-cards.js').Claim} claim
 * @param {Goal} to
 * @returns {Plan}
 */
function ofAnother(card, claim, to) {
  if (to === 'qa') {
    return allow('to-qa', tr('Hand it to QA…'));
  }
  const { handle } = claim.holder;
  const why = claim.silent
    ? tr('{handle} holds {label}, but its work went silent.', { handle, label: card.ticket.label })
    : tr('{handle} holds {label}. Ask {handle} to release it.', { handle, label: card.ticket.label });
  return refuse(why, { label: tr('See the claim'), link: claimPage(card) });
}

/**
 * Why the viewer's own run is not moved by hand, and the way on. A run of which only its claim is
 * known has no key to ask its machine by, so it is stopped by a command there.
 * @param {Card} card
 * @returns {Plan}
 */
function byItself(card) {
  if (card.run === null) {
    return refuse(tr('A run is at work on this item and moves it by itself. Stop it on its machine first: {command}.', { command: 'yw run stop <run>' }));
  }
  if (isWithPeople(card.run.standing)) {
    return refuse(
      tr('Its run left its pull request to you, and the card moves once that is merged or closed.'),
      { label: tr('Hand it to QA…'), request: 'to-qa' },
    );
  }
  if (standsStill(card)) {
    return refuse(tr('Its run stands still, and the card stays with it until it goes on or is stopped.'), stoppable(card) ? STOP_IT : GO_ON);
  }
  return stoppable(card)
    ? refuse(tr('A run is at work on this item and moves it by itself.'), STOP_IT)
    : refuse(tr('Its run opens the pull request now and cannot be stopped. The card moves by itself.'));
}

/**
 * Where a claim a run works under may go: its checks and its pull request move it, not a hand. Only
 * what a person set on it is a person's to lift.
 * @param {Card} card
 * @param {import('./kanban-cards.js').Claim} claim
 * @param {Goal} to
 * @returns {Plan}
 */
function ofRun(card, claim, to) {
  if (to === 'qa') {
    return handedOver(card)
      ? allow('to-qa', tr('Hand it to QA…'))
      : refuse(tr('QA checks finished work, and a run is still at work on this item.'));
  }
  if (claim.mine && to === 'working' && decision(card) !== null) {
    return allow(LIFT_IT.request, LIFT_IT.label);
  }
  return claim.mine ? byItself(card) : ofAnother(card, claim, to);
}

/**
 * What work in QA may do: it only goes back to work, and any member may take it back.
 * @param {Goal} to
 * @returns {Plan}
 */
function ofQa(to) {
  return to === 'working'
    ? allow('from-qa', tr('Take it back from QA…'))
    : refuse(tr('QA has this work. From here it goes back to Working.'), { label: tr('Take it back…'), request: 'from-qa' });
}

/**
 * What putting `card` into the column `to` asks for, or why it cannot be put there.
 * @param {Card} card
 * @param {ColumnId} to
 * @returns {Plan}
 */
export function planMove(card, to) {
  if (card.column === to) {
    return to === 'ready'
      ? allow('reorder', tr('Move it in the queue…'))
      : refuse(tr('Only Ready has an order you can change. {column} has the order of the work.', { column: columnName(to) }));
  }
  if (to === 'checks') {
    return refuse(tr('Checks are results: a card stands here while the checks of its run are at work, and nobody puts it here by hand.'));
  }
  if (card.done !== null) {
    return refuse(tr('Completed work does not come back. Create a new item that follows it up.'));
  }
  if (card.claim === null) {
    return (waitsWithAnswer(card) ? ANSWERED : OPEN)[to](card);
  }
  if (card.column === 'qa') {
    return ofQa(to);
  }
  if (card.question) {
    return refuse(tr('A run waits for your answer on this item.'), {
      label: tr('Answer it'),
      link: { href: '/ui/questions', outside: false },
    });
  }
  if (to === 'working' && decision(card) === null && standsStill(card)) {
    return allow(GO_ON.request, GO_ON.label);
  }
  if (underRun(card)) {
    return ofRun(card, card.claim, to);
  }
  return card.claim.mine ? OWN[to](card) : ofAnother(card, card.claim, to);
}
