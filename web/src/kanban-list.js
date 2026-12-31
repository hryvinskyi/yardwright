// @ts-check
/**
 * How the cards lie on the page: in columns, or as a list whose rows stand in groups, and in which
 * order. Pure: the groups and orders there are, and the rows of each group.
 */

import { COLUMNS, columnName } from './kanban-columns.js';
import { personOf } from './kanban-whose.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {'column' | 'area' | 'person' | 'priority' | 'parent'} GroupBy */
/** @typedef {'queue' | 'priority' | 'changed' | 'newest' | 'title'} Order */

/**
 * @typedef {object} Layout
 * @property {'board' | 'list'} view
 * @property {GroupBy} group what the rows of a list stand under
 * @property {Order} sort the order of the cards inside a column or a group
 * @property {'' | 'back'} way `back` for that order from its end; the queue has none
 */

/**
 * What cards stand under: what tells it from the others, its name, and the item it is when it is one.
 * @typedef {{ id: string, name: string, ticket: import('./kanban-references.js').Named | null }} Heading
 */

/**
 * The cards under one heading; `key` tells the group from every other, also of another grouping.
 * @typedef {Heading & { key: string, cards: readonly Card[] }} Group
 */

/** The board in columns, and how a list first stands. @type {Readonly<Layout>} */
export const COLUMNS_VIEW = Object.freeze({ view: 'board', group: 'column', sort: 'queue', way: '' });

/** @param {string} id @param {string} name @returns {Heading} */
const heading = (id, name) => ({ id, name, ticket: null });

/** What the cards stand under that have none of what the others are grouped by. @param {string} name */
const without = (name) => heading('', name);

/**
 * One way of grouping: the words a person picks it with, the headings a card stands under, and where
 * a heading comes among the others, those of one rank by their names.
 * @typedef {object} Grouping
 * @property {string} words
 * @property {(card: Card) => readonly Heading[]} of
 * @property {(id: string, me: string) => number} rank
 */

/** @type {Readonly<Record<GroupBy, Grouping>>} */
const GROUPINGS = Object.freeze({
  column: {
    words: tr('Group by column'),
    of: ({ column }) => [heading(column, columnName(column))],
    rank: (id) => COLUMNS.findIndex((column) => column.id === id),
  },
  area: {
    words: tr('Group by area'),
    of: ({ areas }) => (areas.length === 0 ? [without(tr('No area named'))] : areas.map(({ full }) => heading(full, full))),
    rank: () => 0,
  },
  person: {
    words: tr('Group by person'),
    of: (card) => {
      const person = personOf(card);
      return [person === null ? without(tr('Nobody')) : heading(person.handle, person.handle)];
    },
    rank: (id, me) => (id === me ? 0 : 1),
  },
  priority: {
    words: tr('Group by priority'),
    of: ({ priority }) => [heading(String(priority), tr('Priority {priority}', { priority }))],
    rank: Number,
  },
  parent: {
    words: tr('Group by parent'),
    of: ({ parent }) => [parent === null ? without(tr('Part of nothing')) : { id: String(parent.id), name: parent.title, ticket: parent.ticket }],
    rank: () => 0,
  },
});

/**
 * The open cards as the queue has them, whoever holds them, and then the finished ones as they came.
 * @param {Card} a
 * @param {Card} b
 * @returns {number}
 */
function byQueue(a, b) {
  if (a.done !== null || b.done !== null) {
    return Number(a.done !== null) - Number(b.done !== null);
  }
  return a.place - b.place;
}

/** @type {Readonly<Record<Order, { words: string, compare: (a: Card, b: Card) => number }>>} */
const ORDERS = Object.freeze({
  queue: { words: tr('Queue order'), compare: byQueue },
  priority: { words: tr('Priority first'), compare: (a, b) => a.priority - b.priority },
  changed: { words: tr('Last changed first'), compare: (a, b) => b.changed.getTime() - a.changed.getTime() || b.id - a.id },
  newest: { words: tr('Newest first'), compare: (a, b) => b.created.getTime() - a.created.getTime() || b.id - a.id },
  title: { words: tr('Title A to Z'), compare: (a, b) => a.title.localeCompare(b.title) },
});

/** @type {readonly GroupBy[]} */
export const GROUPS = Object.freeze(['column', 'area', 'person', 'priority', 'parent']);

/** @type {readonly Order[]} */
export const SORTS = Object.freeze(['queue', 'priority', 'changed', 'newest', 'title']);

/** The words a person picks a grouping with. @param {GroupBy} group */
export const groupWords = (group) => GROUPINGS[group].words;

/** The words a person picks an order with. @param {Order} sort */
export const sortWords = (sort) => ORDERS[sort].words;

/** Whether an order is that of the queue, which a person changes by hand. @param {Order} sort */
export const isTheQueues = (sort) => sort === 'queue';

/** @param {GroupBy} group @param {string} id of a heading */
const keyOf = (group, id) => `${group}-${id}`;

/** The groups that are folded until somebody opens them: what the board keeps on its shelves. */
export const FOLDED_AT_FIRST = Object.freeze(COLUMNS.filter((column) => column.shelf).map(({ id }) => keyOf('column', id)));

/**
 * The layout an address names; what it does not name, or names in no known word, is as at first.
 * @param {(field: keyof Layout) => string} value
 * @returns {Layout}
 */
export function layoutOf(value) {
  const sort = SORTS.find((one) => one === value('sort')) ?? COLUMNS_VIEW.sort;
  return {
    view: value('view') === 'list' ? 'list' : COLUMNS_VIEW.view,
    group: GROUPS.find((one) => one === value('group')) ?? COLUMNS_VIEW.group,
    sort,
    way: isTheQueues(sort) || value('way') !== 'back' ? '' : 'back',
  };
}

/**
 * How two cards stand to each other. Those that an order holds equal stay as they came, from its end too.
 * @param {Pick<Layout, 'sort' | 'way'>} layout
 * @returns {(a: Card, b: Card) => number}
 */
function comparing({ sort, way }) {
  const { compare } = ORDERS[sort];
  return way === 'back' ? (a, b) => -compare(a, b) : compare;
}

/**
 * The cards of the columns in the order asked for. In the order of the queue each column stands as the
 * server gave it, as only Ready is a queue.
 * @param {readonly Card[]} cards
 * @param {Pick<Layout, 'sort' | 'way'>} layout
 * @returns {readonly Card[]}
 */
export const ordered = (cards, layout) => (isTheQueues(layout.sort) ? cards : [...cards].sort(comparing(layout)));

/**
 * The groups of a list, none of them empty, each with its cards in the order asked for. A card
 * stands under every heading it has.
 * @param {readonly Card[]} cards
 * @param {Pick<Layout, 'group' | 'sort' | 'way'>} layout
 * @param {string} me the viewer's handle
 * @returns {readonly Group[]}
 */
export function grouped(cards, { group, ...order }, me) {
  const { of, rank } = GROUPINGS[group];
  /** @type {Map<string, Heading & { key: string, cards: Card[] }>} */
  const groups = new Map();
  for (const card of [...cards].sort(comparing(order))) {
    for (const under of of(card)) {
      const key = keyOf(group, under.id);
      const standing = groups.get(key);
      if (standing === undefined) {
        groups.set(key, { ...under, key, cards: [card] });
      } else {
        standing.cards.push(card);
      }
    }
  }
  const place = (/** @type {Heading} */ { id }) => (id === '' ? Number.MAX_SAFE_INTEGER : rank(id, me));
  return [...groups.values()].sort((a, b) => place(a) - place(b) || a.name.localeCompare(b.name));
}
