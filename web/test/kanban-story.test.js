import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newestTold, picturesOf, pullState, sidesOf, story, tells } from '../src/kanban-story.js';
import { ContractError } from '../src/shape.js';
import { itemRun, named } from './kanban-sample.js';

/** A story as the server answers it. */
const ANSWER = {
  title: 'Round the bill',
  why: 'Cents get lost.',
  changes: ['The sum is exact.', 'The export agrees.'],
  checks: ['tests', 'lint'],
  more_checks: 0,
  shared: true,
  pull: { label: 'widgets#7', title: 'acme/widgets#7', main: { href: 'https://github.com/acme/widgets/pull/7', outside: true }, out: null },
};

/** @param {Partial<{ [K in keyof typeof ANSWER | 'views' | 'no_views']: unknown }>} [over] */
const told = (over = {}) => story({ ...ANSWER, ...over }, '$.story');

/** @typedef {import('../src/kanban-story.js').Part} Part */

/** @type {Part} */
const WHY = { part: 'why', kind: 'lead', holds: ['Cents get lost.'] };
/** @type {Part} */
const CHANGES = { part: 'changes', kind: 'list', holds: ANSWER.changes };

/** A picture as the server answers it. @param {string} name @param {Record<string, unknown>} [over] */
const shot = (name, over = {}) => ({ address: `/ui/runs/r-1/pictures/${name}`, width: 1280, height: 3600, commit: 'abc1234', ...over });
/** The same without what it shows. @param {string} missing */
const lacking = (missing) => shot('', { address: undefined, missing });

const CART = { name: 'cart', caption: 'The total', before: shot('old'), after: shot('new') };

/** @type {[string, Parameters<typeof told>[0], ReturnType<typeof tells>][]} */
const PARTS = [
  ['everything', { views: [CART] }, [WHY, CHANGES, { part: 'looks', kind: 'views', holds: told({ views: [CART] }).views }, { part: 'checks', kind: 'line', holds: ['tests, lint'] }]],
  ['only why', { changes: [], checks: [] }, [WHY]],
  ['only what changed', { why: null, checks: [] }, [CHANGES]],
  ['why nothing looks different', { why: null, changes: [], checks: [], no_views: 'Only a log line changed.' }, [{ part: 'looks', kind: 'line', holds: ['Only a log line changed.'] }]],
  ['more checks than it names', { why: null, changes: [], more_checks: 2 }, [{ part: 'checks', kind: 'line', holds: ['tests, lint and 2 more'] }]],
];

for (const [what, over, parts] of PARTS) {
  test(`a story that says ${what} has a part for that and no empty one`, () => {
    assert.deepEqual(tells(told(over)), parts);
  });
}

/** What stands in place of the picture on each side of a view, by its title. @param {Partial<{ [K in keyof typeof CART]: unknown }>} over */
const words = (over) => told({ views: [{ ...CART, ...over }] }).views.flatMap(sidesOf).map(({ title, shows }) => [title, 'instead' in shows ? shows.instead : null]);

for (const [mark, instead] of [
  ['awaited', 'It has not come from the machine yet'],
  ['no_room', 'The server had no room for it'],
  ['old', 'It is no longer kept'],
]) {
  test(`a picture the server marks ${mark} has words in its place`, () => {
    assert.deepEqual(words({ before: lacking(mark ?? '') }), [['Before', instead], ['After', null]]);
  });
}

test('a view that is new has no side before, and one nobody could show after says why', () => {
  assert.deepEqual(words({ before: null, after: { reason: 'The command ended with 1' } }), [['After', 'The command ended with 1']]);
});

test('a mark nobody knows is refused where it stands', () => {
  assert.throws(
    () => words({ after: lacking('lost') }),
    (error) => error instanceof ContractError && error.path === '$.story.views[0].after.missing',
  );
});

test('the pictures of a story are those that are there, view by view, each under a name that tells which it is', () => {
  const list = { name: 'list', caption: 'The orders', before: lacking('old'), after: shot('list') };
  const { views } = told({ views: [CART, { ...CART, name: 'bill', after: { reason: 'It failed' }, before: null }, list] });
  assert.deepEqual(picturesOf(views).map(({ key, name, shows }) => [key, name, shows.address]), [
    ['cart-before', 'Before: The total', '/ui/runs/r-1/pictures/old'],
    ['cart-after', 'After: The total', '/ui/runs/r-1/pictures/new'],
    ['list-after', 'After: The orders', '/ui/runs/r-1/pictures/list'],
  ]);
});

test('the story of an item is the newest one its reader is told, and there is none when no run has one', () => {
  const [newer, older] = [told({ title: 'Round once' }), told({ title: 'Round each line' })];
  /** @param {(import('../src/kanban-story.js').Story | null)[]} stories from the run started last */
  const titleOf = (...stories) => newestTold(stories.map((one) => itemRun({ story: one })))?.story.title ?? null;
  assert.equal(titleOf(null, newer, older), 'Round once');
  assert.equal(titleOf(null, null), null);
});

test('the pull request of a story stands as the item says of the one with the same full name', () => {
  /** @param {string} title @param {import('../src/kanban-pulls.js').Pull['state']} state */
  const listed = (title, state) => ({ pr: named('widgets#7', title), state, deployedTo: [], conflicts: false });
  const elsewhere = listed('bob/widgets#7', 'closed');
  assert.equal(pullState(told(), [elsewhere, listed('acme/widgets#7', 'merged')]), 'merged');
  assert.equal(pullState(told(), [elsewhere]), null);
});
