// @ts-check
/**
 * What moving a card to a column means. A column shows how far the work got, so a move is either a
 * request the server knows — claim, hold, lift, release, another stage, another place in the queue,
 * having a run go on — or a refusal that says why and, where there is one, the way on. Nothing here changes a card: the
 * server answers the request, and the board is read again.
 */

import { ownRun } from './kanban-cards.js';
import { plain } from './kanban-references.js';
import { canGoOn, canStop, isAtWork, isHeldUp, isWithPeople, waitsForPerson } from './kanban-runs.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */

/**
 * A request a person can make about a card, by name.
 * @typedef {'claim' | 'hold' | 'lift' | 'release' | 'reorder' | 'to-qa' | 'from-qa' | 'to-work' | 'drop'
 *   | 'stop' | 'resume'} Request
 */

/**
 * The way on after a refusal: a request, or a page of this service or of the tracker.
 * @typedef {{ label: string, request: Request } | { label: string, link: import('./kanban-references.js').Link }} WayOn
 */

/**
 * @typedef {{ ok: true, request: Request, label: string } | { ok: false, why: string, next: WayOn | null }} Plan
 */

/**
 * A column of the board. A shelf lies folded under the columns.
 * @typedef {{ id: ColumnId, name: string, none: string, shelf: boolean }} Column
 */

/** @type {readonly Column[]} */
export const COLUMNS = Object.freeze([
  { id: 'ready', name: 'Ready', none: 'Nothing can start now.', shelf: false },
  { id: 'working', name: 'Working', none: 'Nobody is working.', shelf: false },
  { id: 'checks', name: 'Checks', none: 'No checks are running.', shelf: false },
  { id: 'review', name: 'Review', none: 'Nothing is in review.', shelf: false },
  { id: 'needs_you', name: 'Needs you', none: 'Nothing waits for a person.', shelf: false },
  { id: 'qa', name: 'QA', none: 'Nothing waits for QA.', shelf: false },
  { id: 'waiting', name: 'Waiting', none: 'Nothing is held back.', shelf: true },
  { id: 'history', name: 'History', none: 'Nothing was completed lately.', shelf: true },
]);

/**
 * @param {ColumnId} column
 * @returns {string}
 */
export const columnName = (column) => COLUMNS.find((one) => one.id === column)?.name ?? column;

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
const decision = (card) => liftable(card).find((hold) => hold.needsPerson) ?? null;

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
const underRun = ({ run, claim, reasons }) => (run === null
  ? claim?.byRun === true || reasons.some((reason) => reason.kind === 'hold' && reason.question)
  : isAtWork(run.standing) && (claim?.silent !== true || waitsForPerson(run.standing)));

/**
 * Whether the run on a card did its part, so the work is people's now.
 * @param {Card} card
 * @returns {boolean}
 */
const handedOver = ({ run, column }) => (run === null ? column === 'review' : isWithPeople(run.standing));

/** @type {{ label: string, request: Request }} */
const CLAIM_IT = { label: 'Claim it…', request: 'claim' };

/** @type {{ label: string, request: Request }} */
const STOP_IT = { label: 'Stop the run…', request: 'stop' };

/** @type {{ label: string, request: Request }} */
const GO_ON = { label: 'Have it go on…', request: 'resume' };

/**
 * Whether a run of the viewer's on a card stands still until they have it go on.
 * @param {Card} card
 * @returns {boolean}
 */
function standsStill(card) {
  const run = ownRun(card);
  return run !== null && canGoOn(run, card.claim?.silent === true);
}

/**
 * Whether a run of the viewer's on a card can be stopped now.
 * @param {Card} card
 * @returns {boolean}
 */
const stoppable = (card) => canStop(ownRun(card)?.standing ?? OVER);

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
const claimable = ({ column, reasons }) => column === 'ready'
  || (reasons.length > 0 && reasons.every((reason) => reason.kind === 'area' && reason.handsOver));

/**
 * The way on with an item nobody holds: claiming it, or stopping the viewer's run that is being made
 * ready for it, which claims it itself.
 * @param {Card} card
 * @returns {WayOn | null}
 */
function wayIn(card) {
  if (ownRun(card) !== null) {
    return stoppable(card) ? STOP_IT : null;
  }
  return claimable(card) ? CLAIM_IT : null;
}

/**
 * Why a card cannot start now, with the way on from its first reason.
 * @param {Card} card
 * @returns {Plan}
 */
function notYet(card) {
  const [first] = card.reasons;
  if (first === undefined) {
    return refuse('It cannot be claimed now.');
  }
  if (claimable(card)) {
    return refuse(`It ${reasonText(first)}. Claim it, and the claim waits for the area.`, CLAIM_IT);
  }
  const next = first.kind === 'hold'
    ? { label: 'Lift the hold…', request: /** @type {const} */ ('lift') }
    : { label: `Open ${first.ticket.label}`, link: first.ticket.main };
  return refuse(`It ${reasonText(first)}.`, next);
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
  ready: (card) => (card.reasons[0]?.kind === 'hold' ? allow('lift', 'Lift the hold…') : notYet(card)),
  waiting: () => allow('hold', 'Hold it…'),
  working: (card) => {
    if (ownRun(card) !== null) {
      return refuse('A run of yours is being prepared for this item, and claims it by itself.', wayIn(card));
    }
    return claimable(card) ? allow(CLAIM_IT.request, CLAIM_IT.label) : notYet(card);
  },
  review: (card) => refuse('Nobody has claimed this item, so there is no pull request to review.', wayIn(card)),
  needs_you: () => refuse('yw puts a card here when work somebody claimed waits for a person.'),
  qa: (card) => refuse('QA checks finished work, and nobody has claimed this item.', wayIn(card)),
  history: () => refuse(
    'Only a merge, a completion or a drop ends work, and yw never merges for you.',
    { label: 'Drop it…', request: 'drop' },
  ),
};

/**
 * Where the viewer's own claim goes when they take it back to work. A claim in review is never silent,
 * so silent work is in work already, and stands elsewhere only because its run was last there.
 * @param {Card} card
 * @returns {Plan}
 */
function backToWork({ column, claim, run }) {
  if (column === 'needs_you') {
    return allow('lift', 'Lift the hold…');
  }
  return claim?.silent === true && run !== null
    ? refuse(
      'Its run went silent, and the card stands where the run last was.',
      { label: 'Release it…', request: 'release' },
    )
    : allow('to-work', 'Take it back to work…');
}

/**
 * Where the viewer's own claim may go.
 * @type {{ [C in Goal]: (card: Card) => Plan }}
 */
const OWN = {
  ready: () => allow('release', 'Release it…'),
  waiting: (card) => refuse(
    `You hold ${card.ticket.label}. Release it first, then put it on hold.`,
    { label: 'Release it…', request: 'release' },
  ),
  working: backToWork,
  review: () => refuse('A card reaches review when its pull request is recorded: yw claim review <item> --pr <owner>/<repo>#<number>.'),
  needs_you: () => refuse('yw puts a card here when the work waits for a person.'),
  qa: () => allow('to-qa', 'Hand it to QA…'),
  history: () => refuse('Only a merge, a completion or a drop ends work, and yw never merges for you.'),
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
    return allow('to-qa', 'Hand it to QA…');
  }
  const { handle } = claim.holder;
  const why = claim.silent
    ? `${handle} holds ${card.ticket.label}, but its work went silent.`
    : `${handle} holds ${card.ticket.label}. Ask ${handle} to release it.`;
  return refuse(why, { label: 'See the claim', link: claimPage(card) });
}

/**
 * Why the viewer's own run is not moved by hand, and the way on. A run of which only its claim is
 * known has no key to ask its machine by, so it is stopped by a command there.
 * @param {Card} card
 * @returns {Plan}
 */
function byItself(card) {
  if (card.run === null) {
    return refuse('A run is at work on this item and moves it by itself. Stop it on its machine first: yw run stop <run>.');
  }
  if (isWithPeople(card.run.standing)) {
    return refuse(
      'Its run left its pull request to you, and the card moves once that is merged or closed.',
      { label: 'Hand it to QA…', request: 'to-qa' },
    );
  }
  if (standsStill(card)) {
    return refuse('Its run stands still, and the card stays with it until it goes on or is stopped.', stoppable(card) ? STOP_IT : GO_ON);
  }
  return stoppable(card)
    ? refuse('A run is at work on this item and moves it by itself.', STOP_IT)
    : refuse('Its run opens the pull request now and cannot be stopped. The card moves by itself.');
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
      ? allow('to-qa', 'Hand it to QA…')
      : refuse('QA checks finished work, and a run is still at work on this item.');
  }
  if (claim.mine && to === 'working' && decision(card) !== null) {
    return allow('lift', 'Lift the hold…');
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
    ? allow('from-qa', 'Take it back from QA…')
    : refuse('QA has this work. From here it goes back to Working.', { label: 'Take it back…', request: 'from-qa' });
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
      ? allow('reorder', 'Move it in the queue…')
      : refuse(`Only Ready has an order you can change. ${columnName(to)} has the order of the work.`);
  }
  if (to === 'checks') {
    return refuse('Checks are results: a card stands here while the checks of its run are at work, and nobody puts it here by hand.');
  }
  if (card.done !== null) {
    return refuse('Completed work does not come back. Create a new item that follows it up.');
  }
  if (card.claim === null) {
    return OPEN[to](card);
  }
  if (card.column === 'qa') {
    return ofQa(to);
  }
  if (card.question) {
    return refuse('A run waits for your answer on this item.', {
      label: 'Answer it',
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

/**
 * Whether the card waits for the viewer: a run of theirs asks them, was held up or left its pull
 * request to them, or their own work needs a decision. A question they answered does not, though its
 * run has yet to read the answer.
 * @param {Card} card
 * @returns {boolean}
 */
export const needsViewer = (card) => card.question
  || (card.column === 'needs_you' && card.claim?.mine === true
    && (decision(card) !== null || (card.run !== null && (isHeldUp(card.run.standing) || isWithPeople(card.run.standing)))));

/**
 * The columns a card's next step leads to, by the column it is in, the likeliest first.
 * @type {Readonly<Record<ColumnId, readonly ColumnId[]>>}
 */
const ONWARD = Object.freeze({
  ready: ['working'],
  waiting: ['ready'],
  working: ['qa', 'ready'],
  checks: [],
  review: ['qa'],
  needs_you: ['working'],
  qa: ['working'],
  history: [],
});

/**
 * What the viewer can do next with a card, the likeliest first: having a run go on that stands still,
 * the moves they may make, or the way on where a move is refused, and stopping their run last. With
 * another member's work that is only looking at their claim.
 * @param {Card} card
 * @returns {readonly WayOn[]}
 */
export function nextSteps(card) {
  if (card.claim !== null && !card.claim.mine && card.column !== 'qa') {
    return [{ label: 'See the claim', link: claimPage(card) }];
  }
  const onward = new Set(ONWARD[card.column]);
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
  ];
  return steps.filter(({ label }, at) => steps.findIndex((step) => step.label === label) === at);
}

/**
 * Whether each thing a machine can be asked for is possible with a card.
 * @type {Readonly<Record<import('./kanban-control.js').OrderKind, (card: Card) => boolean>>}
 */
const POSSIBLE = Object.freeze({
  start: (card) => card.claim === null && card.done === null && ownRun(card) === null && claimable(card),
  stop: stoppable,
  resume: standsStill,
});

/**
 * Whether the viewer may ask a machine for this with a card now.
 * @param {Card} card
 * @param {import('./kanban-control.js').OrderKind} kind
 * @returns {boolean}
 */
export const mayAsk = (card, kind) => POSSIBLE[kind](card);

/**
 * Where in the queue a card dropped inside Ready goes, as its form names the place: before the card
 * it was dropped above. A column may leave cards out, so below the last one it shows is before the
 * card that follows that one in the whole queue; `end` when none does, and `top` when no other card
 * is ready.
 * @param {readonly Card[]} cards every card of the board
 * @param {number} dragged
 * @param {{ above: number | null, shown: readonly number[] }} drop the card it was dropped above, and
 *   the cards the column shows
 * @returns {string}
 */
export function queuePlace(cards, dragged, { above, shown }) {
  if (above !== null) {
    return `before:${above}`;
  }
  const queue = cards.filter((card) => card.column === 'ready').map((card) => card.id);
  const last = shown.filter((id) => id !== dragged).at(-1) ?? dragged;
  const next = queue.slice(queue.indexOf(last) + 1).find((id) => id !== dragged);
  if (next !== undefined) {
    return `before:${next}`;
  }
  return queue.some((id) => id !== dragged) ? 'end' : 'top';
}
