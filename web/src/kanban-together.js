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
import { tr, trCount } from './translate.js';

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
 * Why a card cannot be held back or dropped: somebody holds it, and lets it go first.
 * @param {Card} card
 * @returns {string | null}
 */
function whyHeld({ claim }) {
  if (claim === null) {
    return null;
  }
  return claim.mine ? tr('You hold it. Release it first.') : tr('{handle} holds it.', { handle: claim.holder.handle });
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
    return tr('{handle} holds it.', { handle: claim.holder.handle });
  }
  if (pick !== '') {
    return holdPicked(card, pick) === undefined ? tr('That hold is gone already.') : null;
  }
  if (underQuestion(card)) {
    return tr('A run asked a question there. Answer it.');
  }
  return first === undefined ? tr('Nothing holds it back.') : tr('It {why}.', { why: reasonText(first) });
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
  const stay = others < 1 ? '' : ` (${trCount('one more hold stays', '{count} more holds stay', others)})`;
  return hold === undefined ? '' : `${hold.label}: ${plain(hold.text)}${stay}`;
}

/** Why the viewer cannot release a card. @param {Card} card @returns {string | null} */
function whyNotReleased(card) {
  if (card.claim === null) {
    return tr('Nobody holds it.');
  }
  const plan = planMove(card, 'ready');
  return plan.ok ? null : plan.why;
}

/** Why a card is not handed to QA. @param {Card} card @returns {string | null} */
function whyNotForQa(card) {
  if (card.column === 'qa') {
    return tr('QA has it already.');
  }
  const plan = planMove(card, 'qa');
  return plan.ok ? null : plan.why;
}

/** @type {readonly Act[]} */
const ACTS = Object.freeze([
  {
    id: 'priority',
    label: tr('Priority…'),
    title: (them) => tr('Change the priority of {them}', { them }),
    send: tr('Change'),
    leaves: () => null,
    already: ({ priority }, filled) => (String(priority) === filled.text('priority') ? tr('It is P{priority} already.', { priority }) : null),
    change: ({ id }, filled) => ({
      method: 'PATCH',
      path: `/items/${id}`,
      body: { priority: Number(filled.text('priority')), reason: filled.text('reason') },
    }),
    said: (count, filled) => trCount('1 item is {priority} now.', '{count} items are {priority} now.', count, { priority: `P${filled.text('priority')}` }),
  },
  {
    id: 'label',
    label: tr('Label…'),
    title: (them) => tr('Add a label to {them}', { them }),
    send: tr('Add'),
    isThere: ({ labels }) => labels.length > 0,
    leaves: () => null,
    already: ({ labels }, filled) => (labels.some(({ name }) => name === filled.text('label')) ? tr('It has {label} already.', { label: filled.text('label') }) : null),
    change: ({ id }, filled) => ({
      method: 'PATCH',
      path: `/items/${id}`,
      body: { add_labels: [filled.text('label')], reason: filled.text('reason') },
    }),
    said: (count, filled) => trCount('1 item has {label} now.', '{count} items have {label} now.', count, { label: filled.text('label') }),
  },
  {
    id: 'hold',
    label: tr('Hold…'),
    title: (them) => tr('Hold {them}', { them }),
    send: tr('Hold'),
    leaves: whyHeld,
    change: asFor('hold'),
    said: (count) => trCount('1 item is held back.', '{count} items are held back.', count),
  },
  {
    id: 'lift',
    label: tr('Lift the hold…'),
    title: (them) => tr('Lift the hold of {them}', { them }),
    send: tr('Lift the hold'),
    picks: (card) => String(holdToLift(card)?.id ?? ''),
    leaves: whyNotLifted,
    tells: ofHold,
    change: (card, filled, pick) => asFor('lift')(card, alsoFilledWith(filled, [['hold', pick]]), ''),
    said: (count) => trCount('1 hold is lifted.', '{count} holds are lifted.', count),
  },
  {
    id: 'release',
    label: tr('Release…'),
    title: (them) => tr('Release {them}', { them }),
    send: tr('Release'),
    leaves: whyNotReleased,
    change: asFor('release'),
    said: (count) => trCount('1 item is free.', '{count} items are free.', count),
  },
  {
    id: 'to-qa',
    label: tr('Hand to QA…'),
    title: (them) => tr('Hand {them} to QA', { them }),
    send: tr('Hand over'),
    leaves: whyNotForQa,
    change: asFor('to-qa'),
    said: (count) => trCount('1 item is in QA.', '{count} items are in QA.', count),
  },
  {
    id: 'from-qa',
    label: tr('Take back from QA…'),
    title: (them) => tr('Take {them} back from QA', { them }),
    send: tr('Take back'),
    leaves: ({ column }) => (column === 'qa' ? null : tr('It is not in QA.')),
    change: asFor('from-qa'),
    said: (count) => trCount('1 item is in Working again.', '{count} items are in Working again.', count),
  },
  {
    id: 'drop',
    label: tr('Drop…'),
    title: (them) => tr('Drop {them}', { them }),
    send: tr('Drop'),
    ends: true,
    leaves: whyHeld,
    change: asFor('drop'),
    said: (count) => trCount('1 item is dropped.', '{count} items are dropped.', count),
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

/** A board and which of its cards are marked. @typedef {Pick<import('./kanban-state.js').KanbanState, 'board' | 'marks'>} Marked */

/**
 * The cards of a board that are marked, in the order of the board.
 * @param {Marked} state
 * @returns {readonly Card[]}
 */
export const markedCards = ({ board, marks }) => (board?.cards ?? []).filter(({ id }) => marks.ids.has(id));
