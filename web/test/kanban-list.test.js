import assert from 'node:assert/strict';
import { test } from 'node:test';

import { COLUMNS_VIEW, FOLDED_AT_FIRST, grouped, ordered } from '../src/kanban-list.js';
import { billing, bob, card, claim, ticket } from './kanban-sample.js';

const search = { label: 'search', full: 'api:search', href: '/ui/areas/api:search' };
const refunds = { id: 40, ticket: ticket(40), title: 'Refunds' };
const exports = { id: 41, ticket: ticket(41), title: 'Exports' };

const both = card({ id: 1, place: 1, title: 'Round each line', priority: 3, areas: [search, billing], parent: refunds, created: new Date('2026-03-01T08:00:00Z') });
const bobs = card({ id: 2, place: 3, title: 'export the totals', priority: 1, column: 'working', claim: claim({ holder: bob, mine: false }), areas: [billing], created: new Date('2026-03-03T08:00:00Z') });
const own = card({ id: 3, place: 2, title: 'Print a packing slip', priority: 1, column: 'waiting', claim: claim(), parent: exports, created: new Date('2026-03-02T08:00:00Z') });
const past = card({ id: 4, place: 0, title: 'Count the returns', priority: 0, column: 'history', done: { by: bob, at: new Date('2026-03-04T10:00:00Z') }, created: new Date('2026-03-04T08:00:00Z') });
const CARDS = [past, both, bobs, own];

/** @param {Partial<import('../src/kanban-list.js').Layout>} layout */
const list = (layout) => grouped(CARDS, { ...COLUMNS_VIEW, ...layout }, 'alice');

/** @type {[import('../src/kanban-list.js').GroupBy, string, [string, number[]][]][]} */
const GROUPS = [
  ['column', 'as the board has them', [['Ready', [1]], ['Working', [2]], ['Waiting', [3]], ['History', [4]]]],
  ['area', 'by name, a card in each of its areas, those of none last', [['api:billing', [1, 2]], ['api:search', [1]], ['No area named', [3, 4]]]],
  ['person', 'the viewer first, what nobody holds last', [['alice', [3]], ['bob', [2, 4]], ['Nobody', [1]]]],
  ['priority', 'the soonest first', [['Priority 0', [4]], ['Priority 1', [3, 2]], ['Priority 3', [1]]]],
  ['parent', 'by title, those that are part of nothing last', [['Exports', [3]], ['Refunds', [1]], ['Part of nothing', [2, 4]]]],
];

for (const [group, how, expected] of GROUPS) {
  test(`the rows stand by ${group}: ${how}`, () => {
    assert.deepEqual(list({ group }).map(({ name, cards }) => [name, cards.map((one) => one.id)]), expected);
  });
}

test('the rows of a group stand as the queue has them, whoever holds them, and the finished last, unless another order is asked for', () => {
  /** @type {[import('../src/kanban-list.js').Order, number[]][]} */
  const orders = [
    ['queue', [2, 4]],
    ['newest', [4, 2]],
    ['title', [4, 2]],
  ];
  for (const [sort, ids] of orders) {
    assert.deepEqual(list({ group: 'person', sort })[1]?.cards.map((one) => one.id), ids, sort);
  }
  assert.deepEqual(list({ group: 'area', sort: 'priority' })[0]?.cards.map((one) => one.id), [2, 1], 'priority');
});

test('the cards of a column stand as they came for the queue, and else in the order asked for, from its end too', () => {
  const [first, second, same] = [
    card({ id: 11, title: 'Beta', changed: new Date('2026-03-05T10:00:00Z') }),
    card({ id: 12, title: 'Alpha', changed: new Date('2026-03-05T11:00:00Z') }),
    card({ id: 13, title: 'Gamma', changed: new Date('2026-03-05T10:00:00Z') }),
  ];
  const cards = [first, second, same];
  const ids = (/** @type {Pick<import('../src/kanban-list.js').Layout, 'sort' | 'way'>} */ layout) => ordered(cards, layout).map(({ id }) => id);
  assert.deepEqual(ids({ sort: 'queue', way: '' }), [11, 12, 13]);
  assert.deepEqual(ids({ sort: 'changed', way: '' }), [12, 13, 11]);
  assert.deepEqual(ids({ sort: 'changed', way: 'back' }), [11, 13, 12]);
  assert.deepEqual(ids({ sort: 'title', way: 'back' }), [13, 11, 12]);
});

test('an order from its end turns the rows of a group, and not the groups', () => {
  assert.deepEqual(
    list({ group: 'priority', sort: 'newest', way: 'back' }).map(({ name, cards }) => [name, cards.map((one) => one.id)]),
    [['Priority 0', [4]], ['Priority 1', [3, 2]], ['Priority 3', [1]]],
  );
});

test('what the board keeps on its shelves is folded at first', () => {
  const folded = list({}).filter(({ key }) => FOLDED_AT_FIRST.includes(key)).map(({ name }) => name);
  assert.deepEqual(folded, ['Waiting', 'History']);
});
