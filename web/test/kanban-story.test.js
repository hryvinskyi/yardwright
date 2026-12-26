import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newestStory, pullState, story, tells } from '../src/kanban-story.js';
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

/** @param {Partial<{ [K in keyof typeof ANSWER]: unknown }>} [over] */
const told = (over = {}) => story({ ...ANSWER, ...over }, '$.story');

/** @typedef {import('../src/kanban-story.js').Part} Part */

/** @type {Part} */
const WHY = { name: 'Why', kind: 'lead', texts: ['Cents get lost.'] };
/** @type {Part} */
const CHANGES = { name: 'What changed', kind: 'list', texts: ANSWER.changes };

/** @type {[string, Parameters<typeof told>[0], ReturnType<typeof tells>][]} */
const PARTS = [
  ['everything', {}, [WHY, CHANGES, { name: 'Checked', kind: 'line', texts: ['tests, lint'] }]],
  ['only why', { changes: [], checks: [] }, [WHY]],
  ['only what changed', { why: null, checks: [] }, [CHANGES]],
  ['more checks than it names', { why: null, changes: [], more_checks: 2 }, [{ name: 'Checked', kind: 'line', texts: ['tests, lint and 2 more'] }]],
];

for (const [what, over, parts] of PARTS) {
  test(`a story that says ${what} has a part for that and no empty one`, () => {
    assert.deepEqual(tells(told(over)), parts);
  });
}

test('the story of an item is the newest one its reader is told, and there is none when no run has one', () => {
  const [newer, older] = [told({ title: 'Round once' }), told({ title: 'Round each line' })];
  /** @param {(import('../src/kanban-story.js').Story | null)[]} stories from the run started last */
  const titleOf = (...stories) => newestStory(stories.map((one) => itemRun({ story: one })))?.title ?? null;
  assert.equal(titleOf(null, newer, older), 'Round once');
  assert.equal(titleOf(null, null), null);
});

test('the pull request of a story stands as the item says of the one with the same full name', () => {
  /** @param {string} title @param {string} state */
  const listed = (title, state) => ({ pr: named('widgets#7', title), state, deployedTo: [], conflicts: false });
  const elsewhere = listed('bob/widgets#7', 'closed');
  assert.equal(pullState(told(), [elsewhere, listed('acme/widgets#7', 'merged')]), 'merged');
  assert.equal(pullState(told(), [elsewhere]), null);
});
