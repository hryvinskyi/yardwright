import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { changeOf } from '../src/kanban-requests.js';

const FIELDS = {
  title: 'Round the totals', summary: 'To the cent.', priority: 2, severity: null, module: 'billing', environment: null, workType: null,
};
const SUBJECT = { id: 7, label: 'widgets#7', fields: FIELDS };

/** @type {[string, import('../src/kanban-requests.js').Ask, [string, string][], import('../src/kanban-gateway.js').Change][]} */
const SENT = [
  [
    'a new item sends the fields that were filled',
    'new',
    [['title', ' Export orders '], ['summary', ''], ['priority', '1'], ['severity', ''], ['module', 'billing'], ['publish', 'yes']],
    { method: 'POST', path: '/items', body: { title: 'Export orders', summary: '', priority: 1, module: 'billing', publish: true } },
  ],
  ['a claim takes every area ticked', 'claim', [['who', 'me'], ['area', 'api:billing'], ['area', 'web:cart']], { method: 'POST', path: '/items/7/claim', body: { areas: ['api:billing', 'web:cart'] } }],
  [
    'a hold waits for a person',
    'hold',
    [['until', 'needs_person'], ['text', 'Which rate?']],
    { method: 'POST', path: '/items/7/holds', body: { until: { kind: 'needs_person' }, text: 'Which rate?' } },
  ],
  [
    'a hold waits for another item',
    'hold',
    [['until', 'until_item'], ['item', '9'], ['reaches', 'deployed:staging'], ['text', 'Its table']],
    { method: 'POST', path: '/items/7/holds', body: { until: { kind: 'until_item', item: 9, reaches: 'deployed:staging' }, text: 'Its table' } },
  ],
  ['an item that waits until another is done depends on it, and a text would be kept nowhere', 'hold', [['until', 'until_item'], ['item', '9'], ['reaches', 'done']], { method: 'POST', path: '/items/7/dependencies', body: { blocked_by: 9 } }],
  ['a hold is lifted for a reason', 'lift', [['hold', '3'], ['reason', 'Asked & told']], { method: 'DELETE', path: '/items/7/holds/3?reason=Asked+%26+told' }],
  ['a claim is released', 'release', [], { method: 'POST', path: '/items/7/release', body: {} }],
  ['a card goes first', 'reorder', [['place', 'top'], ['reason', 'Urgent']], { method: 'POST', path: '/items/7/move', body: { top: true, reason: 'Urgent' } }],
  ['a card goes before another', 'reorder', [['place', 'before:12'], ['reason', 'Urgent']], { method: 'POST', path: '/items/7/move', body: { before: 12, reason: 'Urgent' } }],
  ['work goes to QA from work or review', 'to-qa', [['reason', 'Done']], { method: 'POST', path: '/items/7/stage', body: { stage: 'ready_for_qa', reason: 'Done', only_from: ['claimed', 'in_review'] } }],
  ['work comes back from QA alone', 'from-qa', [['reason', 'Fails']], { method: 'POST', path: '/items/7/stage', body: { stage: 'claimed', reason: 'Fails', only_from: ['ready_for_qa'] } }],
  ['work comes back from review alone', 'to-work', [['reason', 'More']], { method: 'POST', path: '/items/7/stage', body: { stage: 'claimed', reason: 'More', only_from: ['in_review'] } }],
  ['an item is dropped for a reason', 'drop', [['reason', 'Not needed']], { method: 'POST', path: '/items/7/drop', body: { reason: 'Not needed' } }],
  ['a comment stays in yw unless it is posted on the issue', 'note', [['text', 'See the log']], { method: 'POST', path: '/items/7/notes', body: { text: 'See the log' } }],
];

for (const [name, ask, entries, change] of SENT) {
  test(name, () => {
    assert.deepEqual(changeOf(ask, SUBJECT, filledWith(entries), []), change);
  });
}

test('an edit sends only what the person changed, and clears a field they emptied', () => {
  /** @type {[string, string][]} */
  const same = [
    ['title', FIELDS.title], ['summary', FIELDS.summary], ['priority', '2'], ['module', 'billing'], ['reason', 'Clearer'],
  ];
  /** @type {[string, string][]} */
  const other = [['title', FIELDS.title], ['summary', 'To the cent, always.'], ['priority', '2'], ['module', ''], ['reason', 'Clearer']];

  assert.equal(changeOf('edit', SUBJECT, filledWith(same), []), null, 'a reason alone changes nothing');
  assert.deepEqual(changeOf('edit', SUBJECT, filledWith(other), []), {
    method: 'PATCH',
    path: '/items/7',
    body: { summary: 'To the cent, always.', module: null, reason: 'Clearer' },
  });
});

test('lifting a hold that is gone sends nothing', () => {
  assert.equal(changeOf('lift', { id: 7, label: '#7' }, filledWith([['reason', 'Decided']]), []), null);
});

test('a creation is sent with how the item relates to each similar one', () => {
  const entries = filledWith([['title', 'Export'], ['priority', '2'], ['answer-4', 'sibling']]);
  const change = changeOf('new', { id: 0, label: '' }, entries, [{ id: 4, title: 'Export the orders' }]);
  assert.deepEqual(change?.body?.answers, [{ item: 4, kind: 'sibling' }]);
});
