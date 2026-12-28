import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { copyOf, copyPick, copyPicked, parentPicked, partOfPick } from '../src/kanban-new-item.js';
import { changeOf } from '../src/kanban-requests.js';
import { bug, item, ticket, ui } from './kanban-sample.js';

test('a copy asks for the same item again: its words, how it is sorted, its labels and what it is part of', () => {
  const fields = {
    title: 'Round the totals', summary: 'Half up, on each line', priority: 0, severity: 'high', module: 'Billing', environment: null, workType: 'bug',
  };
  const parent = { id: 40, ticket: ticket(40), title: 'Rework the checkout', state: 'Open', finished: false };
  const bodyOf = (/** @type {Partial<import('../src/kanban-item.js').Item>} */ over) =>
    changeOf('new', { id: 0, label: '' }, filledWith(copyOf(item({ fields, ...over }))), [])?.body;

  const same = { title: 'Round the totals', summary: 'Half up, on each line', priority: 0, severity: 'high', module: 'Billing', work_type: 'bug' };
  assert.deepEqual(bodyOf({ labels: [bug, ui], parent }), { ...same, labels: ['bug', 'ui'], parent: 40 });
  assert.deepEqual(bodyOf({ parent: null }), same);
});

test('what a new item is started from is one thing at a time', () => {
  assert.deepEqual([parentPicked(partOfPick(40)), copyPicked(partOfPick(40))], ['40', null]);
  assert.deepEqual([parentPicked(copyPick(42)), copyPicked(copyPick(42))], ['', 42]);
  assert.deepEqual([parentPicked(''), copyPicked('')], ['', null]);
});
