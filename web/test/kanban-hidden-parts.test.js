// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { NO_FILTER } from '../src/kanban-filter.js';
import { hiddenHere, hiddenParts, withoutHidden } from '../src/kanban-hidden-parts.js';
import { card, ticket } from './kanban-sample.js';

const parent = { id: 40, ticket: ticket(40), title: 'Refunds' };
const alone = card({ id: 1 });
const part = card({ id: 2, parent });
const asks = card({ id: 3, parent, column: 'needs_you', question: true });

/** @param {Partial<import('../src/kanban-filter.js').Filter>} filter @param {import('../src/kanban-hidden-parts.js').Part[]} parts */
const seen = (filter, parts) => withoutHidden([alone, part, asks], { ...NO_FILTER, ...filter }, new Set(parts)).map(({ id }) => id);

test('a hidden subtask still shows while it waits for the viewer, and while a person looks for something', () => {
  assert.deepEqual(seen({}, ['runs']), [1, 2, 3]);
  assert.deepEqual(seen({}, ['subtasks']), [1, 3]);
  assert.deepEqual(seen({ pri: '0,1' }, ['subtasks']), [1, 3]);
  assert.deepEqual(seen({ q: 'round' }, ['subtasks']), [1, 2, 3]);
  assert.deepEqual(seen({ q: '  ' }, ['subtasks']), [1, 3]);
});

test('a word kept for the cards that hides nothing of them is left out', () => {
  const win = /** @type {Window} */ (/** @type {unknown} */ (Object.assign(new EventTarget(), {
    localStorage: { getItem: () => 'runs titles' },
  })));
  assert.deepEqual([...hiddenParts(win).hidden()], ['runs']);
});

test('an empty column counts the subtasks it leaves out', () => {
  assert.equal(hiddenHere(1), '1 subtask is hidden here.');
  assert.equal(hiddenHere(2), '2 subtasks are hidden here.');
});
