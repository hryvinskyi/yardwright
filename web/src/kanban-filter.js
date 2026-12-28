// @ts-check
/**
 * Which cards the board shows, and the address that says so: the filters live in the address's
 * query, so a filtered board can be reloaded, shared and gone back to.
 */

import { COLUMNS_VIEW, layoutOf } from './kanban-list.js';
import { needsViewer } from './kanban-next-steps.js';
import { personOf } from './kanban-whose.js';

/**
 * What narrows the board; an empty text narrows nothing.
 * @typedef {object} Filter
 * @property {string} who `me` for the viewer's cards, `needs` for those that wait for the viewer, or the
 *   handles of members with a comma between them, among which `nobody` stands for those nobody holds
 * @property {string} area `repository:area`
 * @property {string} pri priorities, `0` to `4`, with a comma between them
 * @property {string} q words of a title, a number, an area or a person
 */

/** @type {readonly (keyof Filter)[]} */
const FIELDS = ['who', 'area', 'pri', 'q'];

/** @type {Readonly<Filter>} */
export const NO_FILTER = Object.freeze({ who: '', area: '', pri: '', q: '' });

/** @type {readonly (keyof import('./kanban-list.js').Layout)[]} */
const LAYOUT_FIELDS = ['view', 'group', 'sort', 'way'];

/** The priorities there are, the soonest first. */
export const PRIORITIES = Object.freeze(['0', '1', '2', '3', '4']);

/** The board's own path. */
const BOARD = '/ui/kanban';

/** The path of an item's window, before its id. */
const ITEMS = `${BOARD}/items/`;

/** What follows the id of an item in the path of a run of it, of a helper of that run, or of another view of the run and a part of that. */
const SESSION = /^([^/]+)(?:\/runs\/([^/]+)(?:\/agents\/([^/]+)|\/(changes|output)(?:\/([^/]+))?)?)?$/;

/**
 * What of a run the window of an item shows: the steps of its own agent or of a helper of it; what the
 * run changed, from one `file` of that on where it names one; or what its programs printed, the `output`
 * of that number where it names one.
 * @typedef {{ run: string, helper: string | null, shows?: 'changes' | 'output', file?: string, output?: number }} Session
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
 * What an address says of the views of a run beside its steps.
 * @type {Readonly<Record<string, (part: string | null) => Pick<Session, 'shows' | 'file' | 'output'>>>}
 */
const VIEWS = Object.freeze({
  changes: (file) => ({ shows: 'changes', ...(file === null ? {} : { file }) }),
  output: (part) => {
    const output = Number(part);
    return { shows: 'output', ...(Number.isSafeInteger(output) && output > 0 ? { output } : {}) };
  },
});

/**
 * What the window that a path opens shows; `null` for any other path.
 * @param {string} path
 * @returns {Spot | null}
 */
export function spotAt(path) {
  const [, id, runPart, helperPart, view, part] = (path.startsWith(ITEMS) ? SESSION.exec(path.slice(ITEMS.length)) : null) ?? [];
  const item = Number(id);
  if (!Number.isSafeInteger(item) || item <= 0) {
    return null;
  }
  const run = named(runPart);
  const shown = view === undefined ? {} : VIEWS[view]?.(named(part));
  return { item, session: run === null ? null : { run, helper: named(helperPart), ...shown } };
}

/**
 * The path of a window.
 * @param {Spot} spot
 * @returns {string}
 */
export function pathOf({ item, session }) {
  const own = session === null ? '' : `/runs/${encodeURIComponent(session.run)}`;
  const helper = session === null || session.helper === null ? '' : `/agents/${encodeURIComponent(session.helper)}`;
  const part = session?.file ?? session?.output;
  const view = session?.shows === undefined ? '' : `/${session.shows}${part === undefined ? '' : `/${encodeURIComponent(part)}`}`;
  return `${ITEMS}${item}${own}${helper}${view}`;
}

/**
 * What an address of the board shows: the filters, how the cards lie, and the window that is open.
 * @typedef {{ filter: Filter, layout: import('./kanban-list.js').Layout, spot: Spot | null }} Place
 */

/**
 * Whether a priority is one of those a filter names.
 * @param {string} pri
 * @param {string} one
 * @returns {boolean}
 */
export const isAmong = (pri, one) => pri.split(',').includes(one);

/** What names no member, and stands alone: the viewer's cards, and those that wait for the viewer. */
const ALONE = Object.freeze(['me', 'needs']);

/** What stands among the members for the cards that nobody holds. */
export const NOBODY = 'nobody';

/** The members a filter names, `nobody` among them. @param {string} who @returns {readonly string[]} */
export const namesIn = (who) => (who === '' || ALONE.includes(who) ? [] : who.split(','));

/**
 * Whose cards a filter shows, as an address says it: each member once and by name, and `nobody` last.
 * @param {string} text
 * @returns {string}
 */
function whoOf(text) {
  if (ALONE.includes(text)) {
    return text;
  }
  const names = [...new Set(text.split(',').map((one) => one.trim()))].filter((one) => one !== '' && !ALONE.includes(one));
  return [...names.filter((one) => one !== NOBODY).sort(), ...names.filter((one) => one === NOBODY)].join(',');
}

/**
 * Whose cards a filter shows once a member was pressed: they join the others, or leave them.
 * @param {string} who
 * @param {string} name a member's handle, or `nobody`
 * @returns {string}
 */
export function personPressed(who, name) {
  const names = namesIn(who);
  return whoOf((names.includes(name) ? names.filter((one) => one !== name) : [...names, name]).join(','));
}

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
    filter: { who: whoOf(value('who')), area: value('area'), pri: priorities((one) => isAmong(value('pri'), one)), q: value('q') },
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
    && (filter.pri === '' || isAmong(filter.pri, String(card.priority)))
    && (words === '' || [`#${card.id}`, card.ticket.label, card.title, personOf(card)?.handle ?? '', ...card.areas.map((area) => area.full)]
      .some((text) => text.toLowerCase().includes(words))));
}
