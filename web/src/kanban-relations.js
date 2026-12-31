// @ts-check
/**
 * How an item stands to others, read from what the page shows of it: its own window, the window of the
 * other item, or its card. A window is read again on every change, and it shows an item that has no
 * card, so it goes first. Pure.
 */

import { closedAsSame, offered } from './kanban-find-item.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-item.js').Item} Item */

/**
 * What the page shows while a form about an item is open.
 * @typedef {object} Seen
 * @property {number | null} id the item the form is about; none for a new one
 * @property {Card | null} card its card
 * @property {Item | null} item the item whose window is open, which may be another
 */

/**
 * The item that another is part of now; `null` when it is part of none, or nothing shows it.
 * @param {Seen} seen
 * @returns {import('./kanban-cards.js').ParentTag | null}
 */
export const parentNow = ({ id, card, item }) => (item !== null && item.id === id ? item.parent : card?.parent ?? null);

/**
 * Whether an item is part of `parent` still, as far as the page shows: one that nothing shows may be.
 * @param {Seen} seen
 * @param {string} parent
 * @returns {boolean}
 */
export function isPartOf(seen, parent) {
  const { id, card, item } = seen;
  if (item !== null && item.id !== id && String(item.id) === parent) {
    return item.subtasks.some((one) => one.id === id);
  }
  return (card === null && item?.id !== id) || String(parentNow(seen)?.id) === parent;
}

/**
 * What becomes of two items that are the same work, in words, and why they cannot be called so now.
 * @param {readonly Card[]} cards
 * @param {number | null} id the item the form is about
 * @param {number | null} named the other one
 * @returns {{ words: string, stops: string | null }}
 */
export function sameWork(cards, id, named) {
  const closed = id === null || named === null ? null : closedAsSame(cards, id, named);
  if (closed === null) {
    return { words: tr('This closes the one of the two that was written down last.'), stops: null };
  }
  const name = offered(closed);
  if (closed.done !== null) {
    return { words: tr('{name} is completed already, so this closes nothing. It cannot be taken back.', { name }), stops: null };
  }
  const { claim } = closed;
  return {
    words: tr('This closes {name}. What waits for it and its subtasks go to the other item, and it cannot be taken back.', { name }),
    stops: claim === null ? null : claim.mine
      ? tr('You hold it now. It can be closed once it is released.')
      : tr('{handle} holds it now. It can be closed once it is released.', { handle: claim.holder.handle }),
  };
}

/**
 * What it means for an item that it waits for another.
 * @param {Card | null} card
 * @returns {string}
 */
export function waitingMeans(card) {
  const shown = tr('Both windows show that it waits.');
  if (card === null) {
    return shown;
  }
  const { claim } = card;
  if (claim === null) {
    const wait = card.column === 'ready'
      ? tr('It leaves Ready until the other item is done.')
      : tr('It waits already. The other item is one more thing to wait for.');
    return `${wait} ${shown}`;
  }
  return `${claim.mine ? tr('You hold it already, so it stays with you.') : tr('Somebody holds it already, so it stays with them.')} ${shown}`;
}
