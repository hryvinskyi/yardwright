// @ts-check
/**
 * The focus on the board: which card has it, and giving it to a card. A card, or a row of the list,
 * has it when its title or its menu button does. An item may have several rows, one in each group it
 * stands in; the row's own key tells them apart.
 */

/**
 * The links that stand for the cards drawn in an element, in their order; a card of a folded shelf,
 * or of a column a phone does not show, is not drawn.
 * @param {Element} within
 * @param {string} [selector]
 * @returns {readonly HTMLElement[]}
 */
export const drawnLinks = (within, selector = '[data-card]') => Array.from(within.querySelectorAll(selector))
  .flatMap((link) => (link instanceof HTMLElement && link.offsetParent !== null ? [link] : []));

/** The item a link stands for. @param {HTMLElement} link @returns {number} */
export const itemOf = (link) => Number(link.getAttribute('data-card'));

/** The key of the row a link stands for; `''` for a card of a column. @param {HTMLElement} link @returns {string} */
export const rowOf = (link) => link.getAttribute('data-row') ?? '';

/** Where the card or the row of a link is drawn, as a mark names it. @param {HTMLElement} link @returns {import('./kanban-marks.js').Place} */
export const drawnAt = (link) => ({ key: rowOf(link) || String(itemOf(link)), id: itemOf(link) });

/** What cards, or rows, are drawn one after another: each column, or the whole list. */
export const RUNS = '[data-column], [data-rows]';

/** The places of the cards drawn in an element, in their order. @param {Element} within */
export const placesIn = (within) => drawnLinks(within).map(drawnAt);

/** The link of the card or the row that has the focus. @returns {HTMLElement | null} */
export function focusedLink() {
  const link = document.activeElement?.closest('.card, .row')?.querySelector('[data-card]');
  return link instanceof HTMLElement ? link : null;
}

/**
 * Gives the focus to a card: to the row named, or else to where the item is drawn now, or to the
 * board's heading when it is not. While the window of an item is open the focus stays inside it, on
 * its title when what had it is gone.
 * @param {HTMLElement} root the board
 * @param {{ id: number, row: string }} card
 * @param {HTMLElement | null} heading
 * @returns {void}
 */
export function giveFocus(root, { id, row }, heading) {
  const sheet = root.querySelector('.sheet');
  if (sheet !== null) {
    if (!sheet.contains(document.activeElement)) {
      sheet.querySelector('h2')?.focus();
    }
    return;
  }
  const links = drawnLinks(root, `[data-card="${id}"]`);
  const link = links.find((one) => rowOf(one) === row) ?? links[0];
  if (link === undefined) {
    heading?.focus({ preventScroll: true });
  } else {
    link.focus();
  }
}
