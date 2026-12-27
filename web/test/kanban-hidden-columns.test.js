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

test('a hidden column shows while one of its cards is among those that need the viewer, or that a search finds', () => {
  const answer = shown([card({ id: 1, column: 'needs_you', question: true }), card({ id: 2, column: 'checks' })]);
  const board = answer.kind === 'ok' ? answer.value : null;
  assert.ok(board);
  const names = (/** @type {Partial<import('../src/kanban-filter.js').Filter>} */ filter) => shownColumns({
    board,
    filter: { ...NO_FILTER, ...filter },
    hidden: new Set(['needs_you', 'checks']),
  }).map(({ id }) => id);
  const others = ['ready', 'working', 'review', 'qa', 'waiting', 'history'];
  assert.deepEqual(names({ pri: '0,1,2,3,4' }), others);
  assert.deepEqual(names({ who: 'needs' }), ['ready', 'working', 'review', 'needs_you', 'qa', 'waiting', 'history']);
  assert.deepEqual(names({ q: '#2' }), ['ready', 'working', 'checks', 'review', 'qa', 'waiting', 'history']);
});
