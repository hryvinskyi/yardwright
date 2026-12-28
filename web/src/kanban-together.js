// @ts-check
/**
 * What can be done with several cards at once: which of them each action is done with, why another is
 * left out, the change it makes to each item, and its words. An action does to every card what the
 * request of the same name does to one. Claiming is none of them: a claim names the areas of its item,
 * and a run starts from what a person read in it. Pure.
 */

import { holdToLift, liftable, reasonText, underQuestion } from './kanban-card-work.js';
import { alsoFilledWith } from './kanban-filled.js';
import { planMove } from './kanban-moves.js';
import { plain } from './kanban-references.js';
import { changeOf } from './kanban-requests.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').Choices} Choices */
/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-requests.js').Change} Change */
/** A card that an action is not done with, and why. @typedef {{ card: Card, why: string }} LeftOut */
/** @typedef {'priority' | 'label' | 'hold' | 'lift' | 'release' | 'to-qa' | 'from-qa' | 'drop'} ActId */

/**
 * @typedef {object} Act
 * @property {ActId} id
 * @property {string} label the words on its button above the cards
 * @property {(items: string) => string} title of its form, given how many items it is done to
 * @property {string} send the words on the button of its form
 * @property {boolean} [ends] whether it ends the items
 * @property {(choices: Choices) => boolean} [isThere] whether the project has something to choose for it
 * @property {(card: Card) => string} [picks] what of a card it is about: settled as its form opens, so
 *   that it is done to what the person read; `''` when there is none
 * @property {(card: Card, pick: string) => string | null} leaves why a card is left out; `null` when it is not
 * @property {(card: Card, filled: Filled) => string | null} [already] what is said of a card that is as the
 *   form asks for before it is sent; `null` of one that is not
 * @property {(card: Card, pick: string) => string} [tells] what its form says of a card it is done with
 * @property {(card: Card, filled: Filled, pick: string) => Change | null} change what it asks of the server for a card
 * @property {(count: number, filled: Filled) => string} said what the board says once it is done
 */

/** @param {Card} card @returns {import('./kanban-requests.js').Subject} */
const subjectOf = ({ id, ticket }) => ({ id, label: ticket.label });

/**
 * The change a request of one card makes.
 * @param {Exclude<ActId, 'priority' | 'label'>} ask
 * @returns {Act['change']}
 */
const asFor = (ask) => (card, filled) => changeOf(ask, subjectOf(card), filled, []);

/**
 * What became of so many items.
 * @param {string} one after "1 item"
 * @param {string} many after "2 items"
 * @returns {(count: number) => string}
 */
const items = (one, many) => (count) => (count === 1 ? `1 item ${one}.` : `${count} items ${many}.`);

/**
 * Why a card cannot be held back or dropped: somebody holds it, and lets it go first.
 * @param {Card} card
 * @returns {string | null}
 */
function whyHeld({ claim }) {
  if (claim === null) {
    return null;
  }
  return claim.mine ? 'You hold it. Release it first.' : `${claim.holder.handle} holds it.`;
}

/**
 * The hold of a card that was picked, while it stands.
 * @param {Card} card
 * @param {string} pick
 */
const holdPicked = (card, pick) => liftable(card).find(({ id }) => String(id) === pick);

/**
 * Why the hold picked of a card is not lifted. The question of a run is answered, never lifted, and what
 * holds up the work of another member is theirs to decide.
 * @param {Card} card
 * @param {string} pick
 * @returns {string | null}
 */
function whyNotLifted(card, pick) {
  const { claim, reasons: [first] } = card;
  if (claim !== null && !claim.mine) {
    return `${claim.holder.handle} holds it.`;
  }
  if (pick !== '') {
    return holdPicked(card, pick) === undefined ? 'That hold is gone already.' : null;
  }
  if (underQuestion(card)) {
    return 'A run asked a question there. Answer it.';
  }
  return first === undefined ? 'Nothing holds it back.' : `It ${reasonText(first)}.`;
}

/**
 * What a hold that is lifted waits for, and that the other holds of its item stay.
 * @param {Card} card
 * @param {string} pick
 * @returns {string}
 */
function ofHold(card, pick) {
  const hold = holdPicked(card, pick);
  const others = liftable(card).length - 1;
  const stay = others < 1 ? '' : others === 1 ? ' (one more hold stays)' : ` (${others} more holds stay)`;
  return hold === undefined ? '' : `${hold.label}: ${plain(hold.text)}${stay}`;
}

/** Why the viewer cannot release a card. @param {Card} card @returns {string | null} */
function whyNotReleased(card) {
  if (card.claim === null) {
    return 'Nobody holds it.';
  }
  const plan = planMove(card, 'ready');
  return plan.ok ? null : plan.why;
}

/** Why a card is not handed to QA. @param {Card} card @returns {string | null} */
function whyNotForQa(card) {
  if (card.column === 'qa') {
    return 'QA has it already.';
  }
  const plan = planMove(card, 'qa');
  return plan.ok ? null : plan.why;
}

/** @type {readonly Act[]} */
const ACTS = Object.freeze([
  {
    id: 'priority',
    label: 'Priority…',
    title: (them) => `Change the priority of ${them}`,
    send: 'Change',
    leaves: () => null,
    already: ({ priority }, filled) => (String(priority) === filled.text('priority') ? `It is P${priority} already.` : null),
    change: ({ id }, filled) => ({
      method: 'PATCH',
      path: `/items/${id}`,
      body: { priority: Number(filled.text('priority')), reason: filled.text('reason') },
    }),
    said: (count, filled) => items(`is P${filled.text('priority')} now`, `are P${filled.text('priority')} now`)(count),
  },
  {
    id: 'label',
    label: 'Label…',
    title: (them) => `Add a label to ${them}`,
    send: 'Add',
    isThere: ({ labels }) => labels.length > 0,
    leaves: () => null,
    already: ({ labels }, filled) => (labels.some(({ name }) => name === filled.text('label')) ? `It has ${filled.text('label')} already.` : null),
    change: ({ id }, filled) => ({
      method: 'PATCH',
      path: `/items/${id}`,
      body: { add_labels: [filled.text('label')], reason: filled.text('reason') },
    }),
    said: (count, filled) => items(`has ${filled.text('label')} now`, `have ${filled.text('label')} now`)(count),
  },
  {
    id: 'hold',
    label: 'Hold…',
    title: (them) => `Hold ${them}`,
    send: 'Hold',
    leaves: whyHeld,
    change: asFor('hold'),
    said: items('is held back', 'are held back'),
  },
  {
    id: 'lift',
    label: 'Lift the hold…',
    title: (them) => `Lift the hold of ${them}`,
    send: 'Lift the hold',
    picks: (card) => String(holdToLift(card)?.id ?? ''),
    leaves: whyNotLifted,
    tells: ofHold,
    change: (card, filled, pick) => asFor('lift')(card, alsoFilledWith(filled, [['hold', pick]]), ''),
    said: (count) => (count === 1 ? '1 hold is lifted.' : `${count} holds are lifted.`),
  },
  {
    id: 'release',
    label: 'Release…',
    title: (them) => `Release ${them}`,
    send: 'Release',
    leaves: whyNotReleased,
    change: asFor('release'),
    said: items('is free', 'are free'),
  },
  {
    id: 'to-qa',
    label: 'Hand to QA…',
    title: (them) => `Hand ${them} to QA`,
    send: 'Hand over',
    leaves: whyNotForQa,
    change: asFor('to-qa'),
    said: items('is in QA', 'are in QA'),
  },
  {
    id: 'from-qa',
    label: 'Take back from QA…',
    title: (them) => `Take ${them} back from QA`,
    send: 'Take back',
    leaves: ({ column }) => (column === 'qa' ? null : 'It is not in QA.'),
    change: asFor('from-qa'),
    said: items('is in Working again', 'are in Working again'),
  },
  {
    id: 'drop',
    label: 'Drop…',
    title: (them) => `Drop ${them}`,
    send: 'Drop',
    ends: true,
    leaves: whyHeld,
    change: asFor('drop'),
    said: items('is dropped', 'are dropped'),
  },
]);

/**
 * @param {ActId} id
 * @returns {Act}
 */
export function actOf(id) {
  const act = ACTS.find((one) => one.id === id);
  if (act === undefined) {
    throw new Error(`no action is named ${id}`);
  }
  return act;
}

/** What an action is about, by the item of each card. @typedef {ReadonlyMap<number, string>} Picks */

/**
 * What an action is about of each card, as the cards are now.
 * @param {Act} act
 * @param {readonly Card[]} cards
 * @returns {Picks}
 */
export const picksOf = ({ picks }, cards) => new Map(picks === undefined ? [] : cards.map((card) => [card.id, picks(card)]));

/**
 * The cards an action is done with, and those it leaves out with the reason.
 * @param {Act} act
 * @param {readonly Card[]} cards
 * @param {Picks} [picks] what it is about of each card, when that was settled before
 * @returns {{ takes: readonly Card[], leaves: readonly LeftOut[] }}
 */
export function sorted(act, cards, picks = picksOf(act, cards)) {
  const judged = cards.map((card) => ({ card, why: act.leaves(card, picks.get(card.id) ?? '') }));
  return {
    takes: judged.flatMap(({ card, why }) => (why === null ? [card] : [])),
    leaves: judged.flatMap(({ card, why }) => (why === null ? [] : [{ card, why }])),
  };
}

/**
 * The actions that can be done with at least one of the marked cards, each with how many it is done with.
 * @param {Marked} state
 * @returns {readonly { act: Act, count: number }[]}
 */
export function offered(state) {
  const cards = markedCards(state);
  return ACTS
    .filter(({ isThere }) => state.board !== null && isThere?.(state.board.choices) !== false)
    .map((act) => ({ act, count: sorted(act, cards).takes.length }))
    .filter(({ count }) => count > 0);
}

/** A board and which of its cards are marked. @typedef {Pick<import('./kanban-store.js').KanbanState, 'board' | 'marks'>} Marked */

/**
 * The cards of a board that are marked, in the order of the board.
 * @param {Marked} state
 * @returns {readonly Card[]}
 */
export const markedCards = ({ board, marks }) => (board?.cards ?? []).filter(({ id }) => marks.ids.has(id));
