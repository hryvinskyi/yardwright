// @ts-check
/**
 * What holds when the board is drawn again and an element a person was at is drawn elsewhere, or is gone:
 * the focus stays with what it was about, and a menu closes with its button.
 */

import { focusedLink, itemOf } from './kanban-focus.js';
import { useLayoutEffect } from './preact.js';

/** @typedef {import('./kanban-card-parts.js').OpenMenu} OpenMenu */

/**
 * Closes a menu whose button left the page: its card was drawn again elsewhere or is gone.
 * @param {OpenMenu | null} menu
 * @param {(menu: null) => void} setMenu
 * @returns {void}
 */
export function useMenuOfButton(menu, setMenu) {
  useLayoutEffect(() => {
    if (menu !== null && !menu.button.isConnected) {
      setMenu(null);
    }
  });
}

/** Whether an element is in a form whose fields are locked while it is sent. @param {Element | null} at */
const isLocked = (at) => (at?.closest('form')?.querySelector('.lock:disabled') ?? null) !== null;

/** No item has this number: the focus that goes to it goes to the heading of the board. */
const NO_CARD = 0;

/**
 * Keeps the focus with the card that had it, also in its menu, when the card is drawn again elsewhere
 * or is gone; in the open window, when what had it there is gone; and on the first card still marked, when
 * the bar of the marked ones had it, or their form, and what it goes back to there is gone. A form of the
 * window that is being sent gives the focus back to its fields itself.
 * @param {number | null} opened the item of the open window
 * @param {number | null} marked the first card that is marked
 * @param {(id: number) => void} focusCard
 * @returns {void}
 */
export function useKeptFocus(opened, marked, focusCard) {
  const link = focusedLink();
  const ofMarked = document.activeElement?.closest('.mark-bar, [data-of-marked]') ? marked ?? NO_CARD : null;
  const inWindow = document.activeElement?.closest('.sheet') ? document.activeElement : null;
  const had = inWindow !== null ? opened : link === null ? ofMarked : itemOf(link);
  useLayoutEffect(() => {
    if (had !== null && document.activeElement === document.body && !isLocked(inWindow)) {
      focusCard(had);
    }
  });
}
