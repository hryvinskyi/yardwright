// @ts-check
/**
 * Which cards the board shows, and the address that says so: the filters live in the address's
 * query, so a filtered board can be reloaded, shared and gone back to.
 */

import { needsViewer } from './kanban-moves.js';

/**
 * What narrows the board; an empty text narrows nothing.
 * @typedef {object} Filter
 * @property {string} who `me` for the viewer's cards, `needs` for those that wait for the viewer, or
 *   a member's handle
 * @property {string} area `repository:area`
 * @property {string} pri a priority, `0` to `4`
 * @property {string} q words of a title, a number, an area or a person
 */

/** @type {readonly (keyof Filter)[]} */
const FIELDS = ['who', 'area', 'pri', 'q'];

/** @type {Readonly<Filter>} */
export const NO_FILTER = Object.freeze({ who: '', area: '', pri: '', q: '' });

/** The board's own path. */
const BOARD = '/ui/kanban';

/** The path of an item's window, before its id. */
const ITEMS = `${BOARD}/items/`;

/**
 * The item whose window a path opens; `null` for any other path.
 * @param {string} path
 * @returns {number | null}
 */
export function itemAt(path) {
  const named = path.startsWith(ITEMS) ? Number(path.slice(ITEMS.length)) : Number.NaN;
  return Number.isSafeInteger(named) && named > 0 ? named : null;
}

/**
 * What an address of the board shows: the filters, and the item whose window is open.
 * @typedef {{ filter: Filter, item: number | null }} Place
 */

/**
 * @param {string} href an absolute address
 * @returns {Place}
 */
export function placeOf(href) {
  const { pathname, searchParams } = new URL(href);
  const value = (/** @type {keyof Filter} */ field) => searchParams.get(field) ?? '';
  return {
    filter: { who: value('who'), area: value('area'), pri: value('pri'), q: value('q') },
    item: itemAt(pathname),
  };
}

/**
 * The address of a place, from the root of this service.
 * @param {Place} place
 * @returns {string}
 */
export function addressOf({ filter, item }) {
  const query = new URLSearchParams(FIELDS.flatMap((field) => (filter[field] === '' ? [] : [[field, filter[field]]])));
  const path = item === null ? BOARD : `${ITEMS}${item}`;
  return query.size === 0 ? path : `${path}?${query}`;
}

/**
 * Whether a filter narrows anything.
 * @param {Filter} filter
 * @returns {boolean}
 */
export const narrows = (filter) => FIELDS.some((field) => filter[field].trim() !== '');

/**
 * Whether a card belongs to whom the filter names.
 * @param {import('./kanban-cards.js').Card} card
 * @param {string} who
 * @returns {boolean}
 */
function belongsTo(card, who) {
  if (who === 'needs') {
    return needsViewer(card);
  }
  return who === 'me' ? card.claim?.mine === true : (card.claim?.holder ?? card.done?.by)?.handle === who;
}

/**
 * The cards a filter lets through, in their order.
 * @param {readonly import('./kanban-cards.js').Card[]} cards
 * @param {Filter} filter
 * @returns {readonly import('./kanban-cards.js').Card[]}
 */
export function filtered(cards, filter) {
  const words = filter.q.trim().toLowerCase();
  const person = (/** @type {import('./kanban-cards.js').Card} */ card) =>
    card.claim?.holder.handle ?? card.done?.by.handle ?? '';
  return cards.filter((card) =>
    (filter.who === '' || belongsTo(card, filter.who))
    && (filter.area === '' || card.areas.some((area) => area.full === filter.area))
    && (filter.pri === '' || String(card.priority) === filter.pri)
    && (words === '' || [`#${card.id}`, card.ticket.label, card.title, person(card), ...card.areas.map((area) => area.full)]
      .some((text) => text.toLowerCase().includes(words))));
}
