// @ts-check
/**
 * The keys of the board: arrows or `h` `j` `k` `l` go from card to card, `m` opens the places the
 * card can go to, `n` starts a new item, `Escape` takes a refusal away. They do nothing while
 * something is typed or lies over the board.
 */

import { cardLink, focusedCard, isDrawn } from './kanban-focus.js';
import { WALK_KEYS, walkTo } from './kanban-walk.js';

/**
 * What the keys act on.
 * @typedef {object} KeyBoard
 * @property {HTMLElement} root
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {boolean} writable
 * @property {(menu: import('./kanban-columns-view.js').OpenMenu) => void} openMenu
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
  const columns = Array.from(root.querySelectorAll('[data-column]'), (column) =>
    Array.from(column.querySelectorAll('[data-card]'))
      .filter((link) => link instanceof HTMLElement && isDrawn(link))
      .map((link) => Number(link.getAttribute('data-card'))));
  const to = walkTo(columns, focusedCard(), key);
  const link = to === null ? null : cardLink(root, to);
  link?.focus();
  return link !== null;
};

/** @type {Readonly<Record<string, KeyAction>>} */
const KEYS = Object.freeze({
  ...Object.fromEntries(WALK_KEYS.map((key) => [key, walk(key)])),
  Escape: ({ kanban }) => {
    kanban.settle();
    return false;
  },
  n: ({ kanban, writable }) => {
    if (writable) {
      kanban.ask('new', null);
    }
    return writable;
  },
  m: ({ root, writable, openMenu }) => {
    const id = focusedCard();
    const button = id === null ? null : cardLink(root, id)?.closest('.card')?.querySelector('.card__more');
    if (!writable || id === null || !(button instanceof HTMLElement)) {
      return false;
    }
    openMenu({ id, kind: 'moves', button });
    return true;
  },
});

/**
 * Whether a key is meant for something else than the board: a shortcut of the browser, a field, or
 * what lies over the board.
 * @param {KeyboardEvent} event
 * @returns {boolean}
 */
const isTaken = (event) => event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey
  || document.querySelector('dialog[open], .menu') !== null
  || (event.target instanceof Element && event.target.closest('input, textarea, select, .rail') !== null);

/**
 * @param {KeyBoard} board
 * @returns {(event: KeyboardEvent) => void}
 */
export const boardKeys = (board) => (event) => {
  const action = Object.hasOwn(KEYS, event.key) && !isTaken(event) ? KEYS[event.key] : undefined;
  if (action?.(board) === true) {
    event.preventDefault();
  }
};
