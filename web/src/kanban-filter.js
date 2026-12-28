// @ts-check
/**
 * Which cards the board shows, and the address that says so: the filters live in the address's
 * query, so a filtered board can be reloaded, shared and gone back to.
 */

import { labelNamed } from './kanban-labels.js';
import { COLUMNS_VIEW, layoutOf } from './kanban-list.js';
import { needsViewer } from './kanban-next-steps.js';
import { BOARD, pathOf, spotAt } from './kanban-paths.js';
import { personOf } from './kanban-whose.js';

/**
 * What narrows the board; an empty text narrows nothing.
 * @typedef {object} Filter
 * @property {string} who `me` for the viewer's cards, `needs` for those that wait for the viewer, or the
 *   handles of members with a comma between them, among which `nobody` stands for those nobody holds
 * @property {string} area `repository:area`
 * @property {string} label names of labels with a comma between them, among which `none` stands for the
 *   cards without any
 * @property {string} pri priorities, `0` to `4`, with a comma between them
 * @property {string} q words of a title, a number, an area, a person or a label
 */

/** @type {readonly (keyof Filter)[]} */
const FIELDS = ['who', 'area', 'label', 'pri', 'q'];

/** @type {Readonly<Filter>} */
export const NO_FILTER = Object.freeze({ who: '', area: '', label: '', pri: '', q: '' });

/** @type {readonly (keyof import('./kanban-list.js').Layout)[]} */
const LAYOUT_FIELDS = ['view', 'group', 'sort', 'way'];

/** The priorities there are, the soonest first. */
export const PRIORITIES = Object.freeze(['0', '1', '2', '3', '4']);

/**
 * What an address of the board shows: the filters, how the cards lie, and the window that is open.
 * @typedef {{ filter: Filter, layout: import('./kanban-list.js').Layout, spot: import('./kanban-paths.js').Spot | null }} Place
 */

/**
 * Whether a priority is one of those a filter names.
 * @param {string} pri
 * @param {string} one
 * @returns {boolean}
 */
export const isAmong = (pri, one) => pri.split(',').includes(one);

/** The names in a list of an address. @param {string} text @returns {readonly string[]} */
const split = (text) => (text === '' ? [] : text.split(','));

/**
 * A list of names as an address says it: each once and in their order, and the one that stands for having
 * none last.
 * @param {readonly string[]} names
 * @param {string} none
 * @returns {string}
 */
function joined(names, none) {
  const once = [...new Set(names.map((one) => one.trim()))].filter((one) => one !== '');
  return [...once.filter((one) => one !== none).sort(), ...once.filter((one) => one === none)].join(',');
}

/**
 * The names of a list once one of them was pressed: it joins the others, or leaves them.
 * @param {readonly string[]} names
 * @param {string} name
 * @returns {readonly string[]}
 */
const turned = (names, name) => (names.includes(name) ? names.filter((one) => one !== name) : [...names, name]);

/** What names no member, and stands alone: the viewer's cards, and those that wait for the viewer. */
const ALONE = Object.freeze(['me', 'needs']);

/** What stands among the members for the cards that nobody holds. */
export const NOBODY = 'nobody';

/** The members a filter names, `nobody` among them. @param {string} who @returns {readonly string[]} */
export const namesIn = (who) => (ALONE.includes(who) ? [] : split(who));

/**
 * Whose cards a filter shows, as an address says it: each member once and by name, and `nobody` last.
 * @param {string} text
 * @returns {string}
 */
const whoOf = (text) => (ALONE.includes(text) ? text : joined(split(text).filter((one) => !ALONE.includes(one.trim())), NOBODY));

/**
 * Whose cards a filter shows once a member was pressed: they join the others, or leave them.
 * @param {string} who
 * @param {string} name a member's handle, or `nobody`
 * @returns {string}
 */
export const personPressed = (who, name) => joined(turned(namesIn(who), name), NOBODY);

/** What stands among the labels for the cards without any; no label can be called that. */
export const UNLABELLED = 'none';

/** The labels a filter names, `none` among them. @param {string} label @returns {readonly string[]} */
export const labelsIn = (label) => split(label);

/**
 * The labels of a filter once one of them was pressed: it joins the others, or leaves them.
 * @param {string} label
 * @param {string} name a label's, or `none`
 * @returns {string}
 */
export const labelPressed = (label, name) => joined(turned(labelsIn(label), name), UNLABELLED);

/** The priorities that pass, as a filter names them. @param {(one: string) => boolean} pass */
const priorities = (pass) => PRIORITIES.filter(pass).join(',');

/**
 * @param {string} href an absolute address
 * @returns {Place}
 */
export function placeOf(href) {
  const { pathname, searchParams } = new URL(href);
  const value = (/** @type {keyof Filter} */ field) => searchParams.get(field) ?? '';
  return {
    filter: {
      who: whoOf(value('who')),
      area: value('area'),
      label: joined(split(value('label')).map(labelNamed), UNLABELLED),
      pri: priorities((one) => isAmong(value('pri'), one)),
      q: value('q'),
    },
    layout: layoutOf((field) => searchParams.get(field) ?? ''),
    spot: spotAt(pathname),
  };
}

/** Whether an address of the board asks for the form of a new item. @param {string} href */
export const asksForNew = (href) => new URL(href).searchParams.get('new') === '1';

/**
 * The address of a place, from the root of this service.
 * @param {Place} place
 * @returns {string}
 */
export function addressOf({ filter, layout, spot }) {
  const query = new URLSearchParams([
    ...LAYOUT_FIELDS.flatMap((field) => (layout[field] === COLUMNS_VIEW[field] ? [] : [[field, layout[field]]])),
    ...FIELDS.flatMap((field) => (filter[field] === '' ? [] : [[field, filter[field]]])),
  ]);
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
 * The priorities of a filter once one of them was pressed: it joins them, or leaves them.
 * @param {string} pri
 * @param {string} pressed
 * @returns {string}
 */
export const pressed = (pri, pressed) => priorities((one) => isAmong(pri, one) !== (one === pressed));

/**
 * What the words mean that stand alone.
 * @type {Readonly<Record<string, (card: import('./kanban-cards.js').Card) => boolean>>}
 */
const WHOSE = Object.freeze({
  me: (card) => card.claim?.mine === true,
  needs: needsViewer,
});

/**
 * Whether a card belongs to whom the filter names.
 * @param {import('./kanban-cards.js').Card} card
 * @param {string} who
 * @returns {boolean}
 */
function belongsTo(card, who) {
  const whose = Object.hasOwn(WHOSE, who) ? WHOSE[who] : undefined;
  return whose === undefined ? namesIn(who).includes(personOf(card)?.handle ?? NOBODY) : whose(card);
}

/**
 * Whether a card has one of the labels the filter names, or none where the filter names that.
 * @param {import('./kanban-cards.js').Card} card
 * @param {string} label
 * @returns {boolean}
 */
function isLabelled({ labels }, label) {
  const names = labelsIn(label);
  return labels.length === 0 ? names.includes(UNLABELLED) : labels.some(({ name }) => names.includes(name));
}

/** What a person can find a card by. @param {import('./kanban-cards.js').Card} card @returns {readonly string[]} */
const wordsOf = (card) => [
  `#${card.id}`,
  card.ticket.label,
  card.title,
  personOf(card)?.handle ?? '',
  ...card.areas.map((area) => area.full),
  ...card.labels.map(({ name }) => name),
];

/**
 * The cards a filter lets through, in their order.
 * @param {readonly import('./kanban-cards.js').Card[]} cards
 * @param {Filter} filter
 * @returns {readonly import('./kanban-cards.js').Card[]}
 */
export function filtered(cards, filter) {
  const words = filter.q.trim().toLowerCase();
  return cards.filter((card) =>
    (filter.who === '' || belongsTo(card, filter.who))
    && (filter.area === '' || card.areas.some((area) => area.full === filter.area))
    && (filter.label === '' || isLabelled(card, filter.label))
    && (filter.pri === '' || isAmong(filter.pri, String(card.priority)))
    && (words === '' || wordsOf(card).some((text) => text.toLowerCase().includes(words))));
}
