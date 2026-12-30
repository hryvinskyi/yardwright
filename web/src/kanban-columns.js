// @ts-check
/**
 * The columns of the board: which there are, and the place in the queue that a card dropped inside
 * Ready is put at. Pure.
 */

import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */

/**
 * A column of the board. A shelf lies folded under the columns.
 * @typedef {{ id: ColumnId, name: string, none: string, shelf: boolean }} Column
 */

/** @type {readonly Column[]} */
export const COLUMNS = Object.freeze([
  { id: 'ready', name: tr('Ready'), none: tr('Nothing can start now.'), shelf: false },
  { id: 'working', name: tr('Working'), none: tr('Nobody is working.'), shelf: false },
  { id: 'checks', name: tr('Checks'), none: tr('No checks are running.'), shelf: false },
  { id: 'review', name: tr('Review'), none: tr('Nothing is in review.'), shelf: false },
  { id: 'needs_you', name: tr('Needs you'), none: tr('Nothing in work waits for a person.'), shelf: false },
  { id: 'qa', name: 'QA', none: tr('Nothing waits for QA.'), shelf: false },
  { id: 'waiting', name: tr('Waiting'), none: tr('Nothing is held back.'), shelf: true },
  { id: 'history', name: tr('History'), none: tr('Nothing was completed lately.'), shelf: true },
]);

/**
 * @param {ColumnId} column
 * @returns {string}
 */
export const columnName = (column) => COLUMNS.find((one) => one.id === column)?.name ?? column;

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
