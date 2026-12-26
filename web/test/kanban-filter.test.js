import assert from 'node:assert/strict';
import { test } from 'node:test';

import { NO_FILTER, addressOf, filtered, placeOf, pressed, spotAt } from '../src/kanban-filter.js';
import { COLUMNS_VIEW } from '../src/kanban-list.js';
import { billing, bob, card, claim, held } from './kanban-sample.js';

const ORIGIN = 'https://yw.example.com';

test('an address opens the board as it was left: the filters, the layout and the open window', () => {
  const filter = { who: 'bob', area: 'api:billing', pri: '0,1', q: 'round & sum' };
  /** @type {import('../src/kanban-list.js').Layout} */
  const layout = { view: 'list', group: 'area', sort: 'newest' };
  const run = 'r-0123456789ab';
  /** @type {(import('../src/kanban-filter.js').Session | null)[]} */
  const sessions = [null, { run, helper: null }, { run, helper: 'toolu/1 é' }, { run, helper: null, shows: 'changes' }, { run, helper: null, shows: 'changes', file: 'src/a b#1?.rs' }, { run, helper: null, shows: 'output' }, { run, helper: null, shows: 'output', output: 12 }];
  for (const session of sessions) {
    const place = { filter, layout, spot: { item: 12, session } };
    assert.deepEqual(placeOf(`${ORIGIN}${addressOf(place)}`), place);
  }
  assert.equal(addressOf({ filter: NO_FILTER, layout: COLUMNS_VIEW, spot: null }), '/ui/kanban');
});

test('a word of an address that means nothing here is left out, and the rest is read', () => {
  const { filter, layout } = placeOf(`${ORIGIN}/ui/kanban?view=wall&group=person&sort=luck&pri=3,9,1,1`);
  assert.deepEqual(layout, { view: 'board', group: 'person', sort: 'queue' });
  assert.equal(filter.pri, '1,3');
});

test('an output that no program can have is as none named', () => {
  const session = { run: 'r-1', helper: null, shows: 'output' };
  for (const part of ['0', 'last', '1.5', '%']) {
    assert.deepEqual(spotAt(`/ui/kanban/items/7/runs/r-1/output/${part}`), { item: 7, session }, part);
  }
});

test('a pressed priority joins the ones chosen, and leaves them when it is pressed again', () => {
  assert.equal(pressed('', '1'), '1');
  assert.equal(pressed('1', '0'), '0,1');
  assert.equal(pressed('0,1', '0'), '1');
  assert.equal(pressed('1', '1'), '');
});

test('an address that names no item opens the board alone', () => {
  for (const path of ['/ui/kanban', '/ui/kanban/items/', '/ui/kanban/items/0', '/ui/kanban/items/seven', '/ui/kanban/items/7/runs/', '/ui/items/7']) {
    assert.equal(spotAt(path), null, path);
  }
});

const free = card({ id: 1, title: 'Export orders', priority: 1, areas: [billing] });
const own = card({ id: 2, title: 'Refund twice', priority: 3, column: 'needs_you', claim: claim(), reasons: [held(true)] });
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
  ['several priorities, any of them', { pri: '1,3' }, [1, 2]],
  ['nobody, whom completed work is not of', { who: 'nobody' }, [1]],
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
