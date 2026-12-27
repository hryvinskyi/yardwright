// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { COLUMNS } from '../src/kanban-columns.js';
import { NO_FILTER } from '../src/kanban-filter.js';
import { hiddenColumns, shownColumns } from '../src/kanban-hidden-columns.js';
import { shown } from './kanban-harness.js';
import { card } from './kanban-sample.js';

/** A window that keeps this for the board. @param {string} kept @returns {Window} */
const keeping = (kept) => /** @type {Window} */ (/** @type {unknown} */ (Object.assign(new EventTarget(), {
  localStorage: { getItem: () => kept },
})));

/** @param {string} kept */
const hiddenIn = (kept) => [...hiddenColumns(keeping(kept)).hidden()];

test('a column that is none of the board is not hidden, and all of them hidden are none', () => {
  assert.deepEqual(hiddenIn('checks somewhere qa'), ['checks', 'qa']);
  assert.deepEqual(hiddenIn(COLUMNS.map(({ id }) => id).join(' ')), []);
});

test('a hidden column shows while the board shows what needs the viewer and one of its cards does', () => {
  const answer = shown([card({ id: 1, column: 'needs_you', question: true }), card({ id: 2, column: 'checks' })]);
  const board = answer.kind === 'ok' ? answer.value : null;
  assert.ok(board);
  const names = (/** @type {string} */ who) => shownColumns({
    board,
    filter: { ...NO_FILTER, who },
    hidden: new Set(['needs_you', 'checks']),
  }).map(({ id }) => id);
  assert.deepEqual(names(''), ['ready', 'working', 'review', 'qa', 'waiting', 'history']);
  assert.deepEqual(names('needs'), ['ready', 'working', 'review', 'needs_you', 'qa', 'waiting', 'history']);
});
