// @ts-check
/**
 * The columns a person keeps off the board in this browser. It is how the board looks to them and no
 * rule of the project: a list still has every card, and what waits for the viewer, or is searched for,
 * still shows.
 */

import { COLUMNS } from './kanban-columns.js';
import { filtered } from './kanban-filter.js';
import { keptText } from './kept-choice.js';

/** @typedef {ReadonlySet<import('./kanban-cards.js').ColumnId>} Hidden */

/**
 * @typedef {object} HiddenColumns
 * @property {() => Hidden} hidden
 * @property {(hidden: Hidden) => boolean} hide keeps the choice; answers whether the browser could
 * @property {(listener: () => void) => () => void} subscribe tells when it was chosen, in another tab too
 */

/**
 * What a kept text names of the columns there are; with none left to show, none is hidden.
 * @param {string | null} text
 * @returns {Hidden}
 */
function named(text) {
  const names = new Set(text?.split(' '));
  const hidden = COLUMNS.map(({ id }) => id).filter((id) => names.has(id));
  return new Set(hidden.length === COLUMNS.length ? [] : hidden);
}

/** @param {Window} win @returns {HiddenColumns} */
export function hiddenColumns(win) {
  const { read, keep, subscribe } = keptText(win, 'yw.hidden-columns');
  return {
    hidden: () => named(read()),
    hide: (hidden) => keep([...hidden].join(' ')),
    subscribe,
  };
}

/**
 * The columns the board shows. While it shows only what needs the viewer, or what a search finds, a hidden
 * one shows as long as one of its cards does: whoever looks for those finds them.
 * @param {{
 *   board: Pick<import('./kanban-cards.js').Board, 'cards'>,
 *   filter: import('./kanban-filter.js').Filter,
 *   hidden: Hidden,
 * }} state
 * @returns {readonly import('./kanban-columns.js').Column[]}
 */
export function shownColumns({ board, filter, hidden }) {
  const isLookedFor = filter.who === 'needs' || filter.q.trim() !== '';
  const found = new Set(isLookedFor ? filtered(board.cards, filter).map(({ column }) => column) : []);
  return COLUMNS.filter(({ id }) => !hidden.has(id) || found.has(id));
}
