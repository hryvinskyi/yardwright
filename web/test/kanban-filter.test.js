import assert from 'node:assert/strict';
import { test } from 'node:test';

import { NO_FILTER, addressOf, filtered, placeOf } from '../src/kanban-filter.js';
import { billing, bob, card, claim, held } from './kanban-sample.js';

const ORIGIN = 'https://yw.example.com';

test('an address opens the board as it was left: the filters and the open item', () => {
  const place = { filter: { who: 'bob', area: 'api:billing', pri: '1', q: 'round & sum' }, item: 12 };
  assert.deepEqual(placeOf(`${ORIGIN}${addressOf(place)}`), place);
  assert.equal(addressOf({ filter: NO_FILTER, item: null }), '/ui/kanban');
});

test('an address that names no item opens the board alone', () => {
  for (const path of ['/ui/kanban', '/ui/kanban/items/', '/ui/kanban/items/0', '/ui/kanban/items/seven', '/ui/items/7']) {
    assert.equal(placeOf(`${ORIGIN}${path}`).item, null, path);
  }
});

const free = card({ id: 1, title: 'Export orders', priority: 1, areas: [billing] });
const own = card({ id: 2, title: 'Refund twice', column: 'needs_you', claim: claim(), reasons: [held(true)] });
const other = card({ id: 3, title: 'Search invoices', column: 'working', claim: claim({ holder: bob, mine: false }) });
const past = card({ id: 4, title: 'Old work', column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } });

/** @type {[string, Partial<import('../src/kanban-filter.js').Filter>, number[]][]} */
const NARROWED = [
  ['nothing', {}, [1, 2, 3, 4]],
  ['the viewer', { who: 'me' }, [2]],
  ['what needs the viewer', { who: 'needs' }, [2]],
  ['a member, whose completed work is theirs too', { who: 'bob' }, [3, 4]],
  ['an area', { area: 'api:billing' }, [1]],
  ['a priority', { pri: '1' }, [1]],
  ['words of a title, in any case', { q: ' INVOICES ' }, [3]],
  ['a number', { q: '#2' }, [2]],
  ['a person', { q: 'bob' }, [3, 4]],
  ['words of an area', { q: 'billing' }, [1]],
  ['two filters at once', { who: 'bob', q: 'old' }, [4]],
];

for (const [by, filter, ids] of NARROWED) {
  test(`the board narrows by ${by}`, () => {
    const seen = filtered([free, own, other, past], { ...NO_FILTER, ...filter });
    assert.deepEqual(seen.map((one) => one.id), ids);
  });
}
