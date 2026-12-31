import assert from 'node:assert/strict';
import { test } from 'node:test';

import { NO_FILTER, addressOf, filtered, labelPressed, personPressed, placeOf, pressed } from '../src/kanban-filter.js';
import { COLUMNS_VIEW } from '../src/kanban-list.js';
import { spotAt } from '../src/kanban-paths.js';
import { billing, bob, bug, card, claim, held, ui } from './kanban-sample.js';

const ORIGIN = 'https://yw.example.com';

test('an address opens the board as it was left: the filters, the layout and the open window', () => {
  const filter = { who: 'alice,bob,nobody', area: 'api:billing', label: 'needs design,team/ui,none', pri: '0,1', q: 'round & sum' };
  /** @type {import('../src/kanban-list.js').Layout} */
  const layout = { view: 'list', group: 'area', sort: 'newest', way: 'back' };
  const run = 'r-0123456789ab';
  /** @type {(import('../src/kanban-paths.js').RunPart | null)[]} */
  const parts = [null, { run, helper: null }, { run, helper: 'toolu/1 é' }, { run, session: 2, helper: null }, { run, session: 2, helper: 'toolu/1 é' }, { run, helper: null, shows: 'changes' }, { run, helper: null, shows: 'changes', file: 'src/a b#1?.rs' }, { run, helper: null, shows: 'output' }, { run, helper: null, shows: 'output', output: 12 }];
  for (const part of parts) {
    const place = { filter, layout, spot: { item: 12, part } };
    assert.deepEqual(placeOf(`${ORIGIN}${addressOf(place)}`), place);
  }
  assert.equal(addressOf({ filter: NO_FILTER, layout: COLUMNS_VIEW, spot: null }), '/ui/kanban');
});

test('a word of an address that means nothing here is left out, and the rest is read', () => {
  const { filter, layout } = placeOf(`${ORIGIN}/ui/kanban?view=wall&group=person&sort=luck&pri=3,9,1,1&label=none,UI,,bug,ui`);
  assert.deepEqual(layout, { view: 'board', group: 'person', sort: 'queue', way: '' });
  assert.equal(filter.pri, '1,3');
  assert.equal(filter.label, 'bug,ui,none', 'a label is known by its small letters');
});

test('an output that no program can have is as none named', () => {
  const part = { run: 'r-1', helper: null, shows: 'output' };
  for (const number of ['0', 'last', '1.5', '%']) {
    assert.deepEqual(spotAt(`/ui/kanban/items/7/runs/r-1/output/${number}`), { item: 7, part }, number);
  }
});

/** @type {[string, string, string][]} */
const WHOSE = [
  ['stand by name, each once, and nobody last', 'nobody,bob, alice,,bob', 'alice,bob,nobody'],
  ['stand without what means something only alone', 'me,bob,needs', 'bob'],
  ['leave the viewer\'s cards as they are', 'me', 'me'],
  ['leave what needs the viewer as it is', 'needs', 'needs'],
];

for (const [how, who, read] of WHOSE) {
  test(`the people of an address ${how}`, () => {
    assert.equal(placeOf(`${ORIGIN}/ui/kanban?who=${encodeURIComponent(who)}`).filter.who, read);
  });
}

test('a pressed person joins those chosen or leaves them, and takes the place of the viewer\'s cards', () => {
  assert.equal(personPressed('', 'bob'), 'bob');
  assert.equal(personPressed('bob,nobody', 'alice'), 'alice,bob,nobody');
  assert.equal(personPressed('alice,nobody', 'alice'), 'nobody');
  assert.equal(personPressed('bob', 'bob'), '');
  assert.equal(personPressed('me', 'bob'), 'bob');
  assert.equal(personPressed('needs', 'nobody'), 'nobody');
});

test('a pressed label joins those chosen or leaves them, and what has none stands last', () => {
  assert.equal(labelPressed('', 'none'), 'none');
  assert.equal(labelPressed('none', 'ui'), 'ui,none');
  assert.equal(labelPressed('ui,none', 'bug'), 'bug,ui,none');
  assert.equal(labelPressed('bug,ui,none', 'ui'), 'bug,none');
});

test('the queue is not read from its end', () => {
  assert.equal(placeOf(`${ORIGIN}/ui/kanban?way=back`).layout.way, '');
  assert.equal(placeOf(`${ORIGIN}/ui/kanban?sort=title&way=up`).layout.way, '');
});

test('a pressed priority joins the ones chosen, and leaves them when it is pressed again', () => {
  assert.equal(pressed('', '1'), '1');
  assert.equal(pressed('1', '0'), '0,1');
  assert.equal(pressed('0,1', '0'), '1');
  assert.equal(pressed('1', '1'), '');
});

test('an address that names no item, or a session no run can have, opens the board alone', () => {
  for (const path of ['/ui/kanban', '/ui/kanban/items/', '/ui/kanban/items/0', '/ui/kanban/items/seven', '/ui/kanban/items/7/runs/', '/ui/items/7', '/ui/kanban/items/7/runs/r-1/sessions/0', '/ui/kanban/items/7/runs/r-1/sessions/two']) {
    assert.equal(spotAt(path), null, path);
  }
});

const free = card({ id: 1, title: 'Export orders', labels: [bug, ui], priority: 1, areas: [billing] });
const own = card({ id: 2, title: 'Refund twice', priority: 3, column: 'needs_you', claim: claim(), reasons: [held(true)] });
const other = card({ id: 3, title: 'Search invoices', labels: [ui], column: 'working', claim: claim({ holder: bob, mine: false }) });
const past = card({ id: 4, title: 'Old work', column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } });

/** @type {[string, Partial<import('../src/kanban-filter.js').Filter>, number[]][]} */
const NARROWED = [
  ['nothing', {}, [1, 2, 3, 4]],
  ['the viewer', { who: 'me' }, [2]],
  ['what needs the viewer', { who: 'needs' }, [2]],
  ['a member, whose completed work is theirs too', { who: 'bob' }, [3, 4]],
  ['an area', { area: 'api:billing' }, [1]],
  ['a label', { label: 'bug' }, [1]],
  ['several labels, any of them', { label: 'bug,ui' }, [1, 3]],
  ['no label', { label: 'none' }, [2, 4]],
  ['a label or none', { label: 'bug,none' }, [1, 2, 4]],
  ['a label the project has no more', { label: 'gone' }, []],
  ['a priority', { pri: '1' }, [1]],
  ['several priorities, any of them', { pri: '1,3' }, [1, 2]],
  ['several people, any of them', { who: 'alice,bob' }, [2, 3, 4]],
  ['a member and nobody', { who: 'bob,nobody' }, [1, 3, 4]],
  ['a person nobody knows', { who: 'zoe' }, []],
  ['nobody, whom completed work is not of', { who: 'nobody' }, [1]],
  ['words of a title, in any case', { q: ' INVOICES ' }, [3]],
  ['a number', { q: '#2' }, [2]],
  ['a person', { q: 'bob' }, [3, 4]],
  ['words of an area', { q: 'billing' }, [1]],
  ['words of a label', { q: 'bu' }, [1]],
  ['two filters at once', { who: 'bob', q: 'old' }, [4]],
];

for (const [by, filter, ids] of NARROWED) {
  test(`the board narrows by ${by}`, () => {
    const seen = filtered([free, own, other, past], { ...NO_FILTER, ...filter });
    assert.deepEqual(seen.map((one) => one.id), ids);
  });
}
