// @ts-check
/**
 * The keys of the board: arrows or `h` `j` `k` `l` go from card to card, or from row to row, `m` opens the places the
 * card can go to, `n` starts a new item, `Escape` takes a refusal away. They do nothing while
 * something is typed or lies over the board.
 */

import { drawnLinks, focusedLink, itemOf, rowOf } from './kanban-focus.js';
import { WALK_KEYS, walkTo } from './kanban-walk.js';
import { keyName, keySign } from './key-name.js';
import { isTaken } from './key-taken.js';

/**
 * What the keys act on.
 * @typedef {object} KeyBoard
 * @property {HTMLElement} root
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {boolean} writable
 * @property {(menu: import('./kanban-card-parts.js').OpenMenu) => void} openMenu
 */

/**
 * What a key does; it answers whether it used the key, so that the browser leaves it alone.
 * @typedef {(board: KeyBoard) => boolean} KeyAction
 */

/**
 * Going to the card a key leads to.
 * @param {string} key
 * @returns {KeyAction}
 */
const walk = (key) => ({ root }) => {
  const columns = Array.from(root.querySelectorAll('[data-column], [data-rows]'), (column) => drawnLinks(column));
  const to = walkTo(columns, focusedLink(), key);
  to?.focus();
  return to !== null;
};

/**
 * Keys that do one thing, with what the list of the keys says of it.
 * @typedef {{ keys: readonly string[], words: string, changes?: boolean, act: (key: string) => KeyAction }} BoardKey
 */

/** @type {readonly BoardKey[]} */
const BOARD_KEYS = Object.freeze([
  { keys: WALK_KEYS, words: 'Go from card to card', act: walk },
  {
    keys: ['m'],
    words: 'Show where the card can go',
    changes: true,
    act: () => ({ openMenu }) => {
      const link = focusedLink();
      const button = link?.closest('.card, .row')?.querySelector('.card__more');
      if (link === null || !(button instanceof HTMLElement)) {
        return false;
      }
      openMenu({ id: itemOf(link), row: rowOf(link), kind: 'moves', button });
      return true;
    },
  },
  {
    keys: ['n'],
    words: 'Start a new item',
    changes: true,
    act: () => ({ kanban }) => {
      kanban.ask('new', null);
      return true;
    },
  },
  {
    keys: ['Escape'],
    words: 'Close what is open over the board',
    act: () => ({ kanban }) => {
      kanban.settle();
      return false;
    },
  },
]);

/** The keys that work now. @param {boolean} writable */
const working = (writable) => BOARD_KEYS.filter(({ changes = false }) => writable || !changes);

/**
 * What the list of the keys says of the board's.
 * @param {boolean} writable
 * @returns {import('./key-help-view.js').KeyGroup}
 */
export const boardKeyGroup = (writable) => ({
  title: 'On the board',
  rows: working(writable).map(({ keys, words }) => ({ keys: keys.map(keySign), words })),
});

/**
 * @param {KeyBoard} board
 * @returns {(event: KeyboardEvent) => void}
 */
export const boardKeys = (board) => (event) => {
  const key = keyName(event);
  const inRail = event.target instanceof Element && event.target.closest('.rail') !== null;
  if (inRail || isTaken(event, document)) {
    return;
  }
  if (working(board.writable).find(({ keys }) => keys.includes(key))?.act(key)(board) === true) {
    event.preventDefault();
  }
};
