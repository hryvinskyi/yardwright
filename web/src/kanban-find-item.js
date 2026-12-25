// @ts-check
/**
 * Which item a person means by what they typed or picked: a card of the board, or any item of the
 * project by its number. Pure.
 */

/** @typedef {import('./kanban-cards.js').Card} Card */

/** How a card is offered in a list to pick from. @param {Card} card @returns {string} */
export const offered = ({ ticket, title }) => `${ticket.label} ${title}`;

/**
 * The short name of an item, as the board shows it; its number when the board does not show it.
 * @param {readonly Card[]} cards
 * @param {string} id
 * @returns {string}
 */
export const nameIn = (cards, id) => cards.find((one) => String(one.id) === id)?.ticket.label ?? `#${id}`;

/** The names a card goes by: its short one, its full one, and that without the tracker's sign. @param {Card} card */
const namesOf = ({ ticket: { label, title } }) => [label, title, title.replace(/^\w+:/, '')];

/**
 * The id of the item that is meant; `null` when nothing says which. A number alone is the number of an
 * item, whatever a ticket elsewhere is numbered.
 * @param {readonly Card[]} cards
 * @param {string} typed
 * @returns {number | null}
 */
export function itemMeant(cards, typed) {
  const name = typed.trim();
  const number = Number(/^#?([1-9]\d*)$/.exec(name)?.[1]);
  if (Number.isSafeInteger(number)) {
    return number;
  }
  return cards.find((one) => offered(one) === name || namesOf(one).includes(name))?.id ?? null;
}

/**
 * Which of two items yw closes when they are the same work: the one written down last; `null` when
 * the board does not show both.
 * @param {readonly Card[]} cards
 * @param {number} one
 * @param {number} other
 * @returns {Card | null}
 */
export function closedAsSame(cards, one, other) {
  const [a, b] = [one, other].map((id) => cards.find((card) => card.id === id));
  if (a === undefined || b === undefined) {
    return null;
  }
  return (a.created.getTime() - b.created.getTime() || a.id - b.id) > 0 ? a : b;
}
