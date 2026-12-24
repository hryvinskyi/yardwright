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

/** What follows the id of an item in the path of a run of it, or of a helper of that run. */
const SESSION = /^([^/]+)(?:\/runs\/([^/]+)(?:\/agents\/([^/]+))?)?$/;

/**
 * Whose steps the window of an item shows: a run's own agent, or a helper of it.
 * @typedef {{ run: string, helper: string | null }} Session
 */

/**
 * What the window of an item shows: the item itself, or what a run of it did.
 * @typedef {{ item: number, session: Session | null }} Spot
 */

/** @param {string | undefined} part of a path @returns {string | null} */
function named(part) {
  try {
    return part === undefined ? null : decodeURIComponent(part);
  } catch {
    return null;
  }
}

/**
 * What the window that a path opens shows; `null` for any other path.
 * @param {string} path
 * @returns {Spot | null}
 */
export function spotAt(path) {
  const [, id, runPart, helperPart] = (path.startsWith(ITEMS) ? SESSION.exec(path.slice(ITEMS.length)) : null) ?? [];
  const item = Number(id);
  if (!Number.isSafeInteger(item) || item <= 0) {
    return null;
  }
  const run = named(runPart);
  return { item, session: run === null ? null : { run, helper: named(helperPart) } };
}

/**
 * The path of a window.
 * @param {Spot} spot
 * @returns {string}
 */
export function pathOf({ item, session }) {
  const own = session === null ? '' : `/runs/${encodeURIComponent(session.run)}`;
  const helper = session === null || session.helper === null ? '' : `/agents/${encodeURIComponent(session.helper)}`;
  return `${ITEMS}${item}${own}${helper}`;
}

/**
 * What an address of the board shows: the filters, and the window that is open.
 * @typedef {{ filter: Filter, spot: Spot | null }} Place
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
    spot: spotAt(pathname),
  };
}

/**
 * The address of a place, from the root of this service.
 * @param {Place} place
 * @returns {string}
 */
export function addressOf({ filter, spot }) {
  const query = new URLSearchParams(FIELDS.flatMap((field) => (filter[field] === '' ? [] : [[field, filter[field]]])));
  const path = spot === null ? BOARD : pathOf(spot);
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
