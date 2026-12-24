// @ts-check
/**
 * The focus on the board: which card has it, and giving it to a card. A card has it when its title
 * or its menu button does.
 */

/**
 * The link of a card, which stands for the card.
 * @param {HTMLElement} root the board
 * @param {number} id
 * @returns {HTMLElement | null}
 */
export function cardLink(root, id) {
  const link = root.querySelector(`[data-card="${id}"]`);
  return link instanceof HTMLElement ? link : null;
}

/** @returns {number | null} the card that has the focus */
export function focusedCard() {
  const link = document.activeElement?.closest('.card')?.querySelector('[data-card]');
  return link === undefined || link === null ? null : Number(link.getAttribute('data-card'));
}

/**
 * Whether an element is drawn; a card of a folded shelf, or of a column a phone does not show, is
 * not.
 * @param {HTMLElement} element
 * @returns {boolean}
 */
export const isDrawn = (element) => element.offsetParent !== null;

/**
 * Gives the focus to a card, or to the board's heading when the card is not shown. While the window
 * of an item is open the focus stays inside it, on its title when what had it is gone.
 * @param {HTMLElement} root the board
 * @param {number} id
 * @param {HTMLElement | null} heading
 * @returns {void}
 */
export function giveFocus(root, id, heading) {
  const sheet = root.querySelector('.sheet');
  if (sheet !== null) {
    if (!sheet.contains(document.activeElement)) {
      sheet.querySelector('h2')?.focus();
    }
    return;
  }
  const link = cardLink(root, id);
  (link !== null && isDrawn(link) ? link : heading)?.focus();
}
