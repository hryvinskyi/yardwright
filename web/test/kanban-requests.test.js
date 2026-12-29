import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { changeOf } from '../src/kanban-requests.js';

const FIELDS = {
  title: 'Round the totals', summary: 'To the cent.', priority: 2, severity: null, module: 'billing', environment: null, workType: null,
};
const SUBJECT = { id: 7, label: 'widgets#7', fields: FIELDS };

/** @type {[string, import('../src/kanban-requests.js').Ask, [string, string][], import('../src/kanban-requests.js').Change][]} */
const SENT = [
  [
    'a new item sends the fields that were filled',
    'new',
    [['title', ' Export orders '], ['summary', ''], ['priority', '1'], ['severity', ''], ['module', 'billing'], ['publish', 'yes']],
    { makes: true, method: 'POST', path: '/items', body: { title: 'Export orders', summary: '', priority: 1, module: 'billing', publish: true } },
  ],
  ['a claim takes every area ticked', 'claim', [['who', 'me'], ['area', 'api:billing'], ['area', 'web:cart']], { method: 'POST', path: '/items/7/claim', body: { areas: ['api:billing', 'web:cart'] } }],
  [
    'a hold waits for a person',
    'hold',
    [['until', 'needs_person'], ['text', 'Which rate?']],
    { makes: true, method: 'POST', path: '/items/7/holds', body: { until: { kind: 'needs_person' }, text: 'Which rate?' } },
  ],
  [
    'a hold waits for another item',
    'hold',
    [['until', 'until_item'], ['item', '9'], ['reaches', 'deployed:staging'], ['text', 'Its table']],
    { makes: true, method: 'POST', path: '/items/7/holds', body: { until: { kind: 'until_item', item: 9, reaches: 'deployed:staging' }, text: 'Its table' } },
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
  [
    'a subtask is created as part of its item',
    'new',
    [['pick', 'part-of:40'], ['parent', '40'], ['title', 'Round the tax'], ['summary', ''], ['priority', '2']],
    { makes: true, method: 'POST', path: '/items', body: { title: 'Round the tax', summary: '', priority: 2, parent: 40 } },
  ],
  ['an item becomes part of another', 'part-of', [['item', '40'], ['reason', 'One release']], { method: 'PATCH', path: '/items/7', body: { parent: 40, reason: 'One release' } }],
  ['an item is taken out of what it is part of', 'apart', [['parent', '40'], ['reason', 'On its own']], { method: 'PATCH', path: '/items/7', body: { parent: null, only_from_parent: 40, reason: 'On its own' } }],
  ['an item waits for another', 'wait', [['item', '9']], { method: 'POST', path: '/items/7/dependencies', body: { blocked_by: 9 } }],
  ['an item stops waiting for another', 'wait-no-more', [['item', '9']], { method: 'DELETE', path: '/items/7/dependencies?blocked_by=9' }],
  ['an item is linked to another', 'link', [['item', '9'], ['kind', 'follow_up']], { method: 'POST', path: '/items/7/links', body: { to: 9, kind: 'follow_up' } }],
  [
    'a link is taken back from the item it was recorded on, whichever window it is asked in',
    'unlink',
    [['from', '9'], ['to', '7'], ['kind', 'sibling'], ['reason', 'Not & never']],
    { method: 'DELETE', path: '/items/9/links?to=7&kind=sibling&reason=Not+%26+never' },
  ],
  ['a pull request is recorded by its name', 'record-pr', [['pr', 'acme/widgets#73']], { method: 'POST', path: '/items/7/review', body: { pr: 'acme/widgets#73' } }],
  [
    'a pull request is recorded by its link, and may be one of several',
    'record-pr',
    [['pr', 'https://github.com/acme/widgets/pull/73/files'], ['more', 'yes']],
    { method: 'POST', path: '/items/7/review', body: { pr: 'acme/widgets#73', more: true } },
  ],
  [
    'a link of another host names its pull request too',
    'record-pr',
    [['pr', 'https://git.example.com/acme/tools/widgets/-/merge_requests/73']],
    { method: 'POST', path: '/items/7/review', body: { pr: 'acme/tools/widgets#73' } },
  ],
  ['a pull request recorded by mistake is taken back', 'drop-pr', [['pr', 'acme/widgets#73']], { method: 'POST', path: '/items/7/review/drop', body: { pr: 'acme/widgets#73' } }],
  [
    'a message goes to the holder about the item',
    'write',
    [['to', 'bob'], ['subject', '#7 Round the totals'], ['body', 'Half up?']],
    { makes: true, method: 'POST', path: '/threads', body: { item: 7, to: 'bob', subject: '#7 Round the totals', body: 'Half up?' } },
  ],
  [
    'a comment is changed from the text the change was begun with',
    'edit-note',
    [['note', '3'], ['text', 'Half even.'], ['only_from', 'Half up.']],
    { method: 'PATCH', path: '/items/7/notes/3', body: { text: 'Half even.', only_from: 'Half up.' } },
  ],
  ['a comment is deleted', 'delete-note', [['note', '3']], { method: 'DELETE', path: '/items/7/notes/3' }],
  ['a reaction is given', 'react', [['note', '3'], ['reaction', 'agree'], ['given', 'yes']], { method: 'PUT', path: '/items/7/notes/3/reactions/agree' }],
  ['a reaction is taken back', 'react', [['note', '3'], ['reaction', 'agree']], { method: 'DELETE', path: '/items/7/notes/3/reactions/agree' }],
  ['a label is put on an item', 'label', [['label', 'bug'], ['given', 'yes']], { method: 'PATCH', path: '/items/7', body: { add_labels: ['bug'], reason: 'Added the label bug' } }],
  ['a label is taken off an item', 'label', [['label', 'bug'], ['given', '']], { method: 'PATCH', path: '/items/7', body: { remove_labels: ['bug'], reason: 'Took the label bug off' } }],
  ['a label is kept for the project', 'make-label', [['name', 'team/ui']], { method: 'PUT', path: '/labels', body: { name: 'team/ui' } }],
  ['an item is followed', 'follow', [], { method: 'PUT', path: '/items/7/follow' }],
  ['an item is followed no longer', 'unfollow', [], { method: 'DELETE', path: '/items/7/follow' }],
  ['a comment stays in yw unless it is posted on the issue', 'note', [['text', 'See the log']], { makes: true, method: 'POST', path: '/items/7/notes', body: { text: 'See the log' } }],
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
    body: { summary: 'To the cent, always.', only_from_summary: 'To the cent.', module: null, reason: 'Clearer' },
  });
});

test('a changed description names the one it was begun from as that is stored, also when there was none; a change of another field names none', () => {
  const entries = filledWith([['title', FIELDS.title], ['summary', 'Half up.'], ['priority', '2'], ['module', 'billing']]);
  for (const summaryBegunFrom of ['\uFEFFTo the cent.', '']) {
    assert.equal(changeOf('edit', { ...SUBJECT, summaryBegunFrom }, entries, [])?.body?.only_from_summary, summaryBegunFrom);
  }
  const renamed = filledWith([['title', 'Round them'], ['summary', FIELDS.summary], ['priority', '2'], ['module', 'billing'], ['reason', 'Shorter']]);
  assert.deepEqual(changeOf('edit', SUBJECT, renamed, [])?.body, { title: 'Round them', reason: 'Shorter' });
});

test('the description the form was opened with goes in place of the one its person read since', () => {
  const entries = filledWith([['title', FIELDS.title], ['summary', FIELDS.summary], ['priority', '2'], ['module', 'billing'], ['reason', 'As it was']]);
  assert.deepEqual(changeOf('edit', { ...SUBJECT, summaryBegunFrom: 'To ten cents.' }, entries, [])?.body, {
    summary: 'To the cent.', only_from_summary: 'To ten cents.', reason: 'As it was',
  });
});

test('what is gone since its form was opened is not asked to go again', () => {
  for (const ask of /** @type {const} */ (['lift', 'wait-no-more', 'unlink', 'apart', 'delete-note'])) {
    assert.equal(changeOf(ask, { id: 7, label: '#7' }, filledWith([['reason', 'Decided']]), []), null, ask);
  }
});

test('a creation is sent with how the item relates to each similar one', () => {
  const entries = filledWith([['title', 'Export'], ['priority', '2'], ['answer-4', 'sibling']]);
  const change = changeOf('new', { id: 0, label: '' }, entries, [{ id: 4, title: 'Export the orders' }]);
  assert.deepEqual(change?.body?.answers, [{ item: 4, kind: 'sibling' }]);
});
