import assert from 'node:assert/strict';
import { test } from 'node:test';

import { adminsText, heldLines, mailText, releasedLines, stakeLines } from '../src/project-words.js';

/** @type {import('../src/project-gateway.js').Holdings} */
const NOTHING_HELD = { items: 0, slots: [], worktrees: 0, runsAtWork: 0, savedTexts: 0, invitations: 0 };

/** @type {import('../src/project-gateway.js').Removed} */
const NOTHING_LEFT = { items: [], slots: { held: [], waited: [], offered: [] }, worktrees: 0, tokens: 0, sessions: 0, invitations: 0 };

test('before a member is removed each thing they hold is named with what becomes of it', () => {
  assert.deepEqual(heldLines({ items: 2, slots: ['staging'], worktrees: 1, runsAtWork: 3, savedTexts: 4, invitations: 1 }), [
    '2 items they hold become free.',
    'They leave the slot staging.',
    '1 worktree they hold is given back.',
    '3 runs of theirs stop at their next request.',
    '4 texts they saved are deleted.',
    '1 invitation they made is withdrawn.',
  ]);
});

test('somebody who holds nothing is said to hold nothing', () => {
  assert.deepEqual(heldLines(NOTHING_HELD), ['They hold nothing now.']);
});

test('after a member is removed what they left is named, item by item', () => {
  assert.deepEqual(releasedLines({
    items: [{ id: 4, label: 'gh:acme/widgets#1', title: 'Round the totals' }, { id: 7, label: '#7', title: 'Search invoices' }],
    slots: { held: ['staging', 'demo'], waited: ['build'], offered: ['docs'] },
    worktrees: 2,
    tokens: 1,
    sessions: 2,
    invitations: 1,
  }), [
    'Free now: gh:acme/widgets#1 Round the totals.',
    'Free now: #7 Search invoices.',
    'They left the slots staging and demo.',
    'They wait no more for the slots build and docs.',
    '2 worktrees are given back.',
    '1 invitation they made is withdrawn.',
    '1 token and 2 browser sessions ended.',
  ]);
});

test('somebody who left nothing is said to have held nothing', () => {
  assert.deepEqual(releasedLines(NOTHING_LEFT), ['They held nothing.']);
});

test('those who cannot change the project are told whom to ask, by name', () => {
  const since = new Date('2026-03-02T09:00:00Z');
  /** @param {string} name @param {string} handle @param {'admin' | 'member'} role */
  const person = (name, handle, role) => ({ name, handle, role, login: null, since });
  assert.equal(adminsText([person('Alice', 'alice', 'admin'), person('Bob', 'bob', 'member')]), 'Alice (alice)');
  assert.equal(
    adminsText([person('Alice', 'alice', 'admin'), person('carol', 'carol', 'admin'), person('Dave', 'dave', 'admin')]),
    'Alice (alice), carol or Dave (dave)',
  );
});

for (const [mail, says] of /** @type {const} */ ([
  ['sent', 'The mail was sent to dave@example.com.'],
  ['unknown_address', 'The mail to dave@example.com was not sent: nobody takes mail there. Give them the link yourself.'],
  ['refused', 'The mail to dave@example.com was not sent: the mail server refused it. Give them the link yourself.'],
  ['unavailable', 'The mail to dave@example.com was not sent: the mail server did not answer. Give them the link yourself.'],
])) {
  test(`an invitation says what became of its mail: ${mail}`, () => {
    assert.equal(mailText(mail, 'dave@example.com'), says);
  });
}

test('whoever deletes a project is told what goes with it, and what does not happen until then', () => {
  assert.deepEqual(stakeLines({ people: 2, items: 1, runsAtWork: 0, unsentWrites: 0, days: 7 }), [
    '2 people lose it, and their tokens for it stop working.',
    '1 item goes, with all that was written and done for it.',
  ]);
  assert.deepEqual(stakeLines({ people: 1, items: 0, runsAtWork: 1, unsentWrites: 3, days: 7 }), [
    'You lose it, and your tokens for it stop working.',
    '1 run is at work. Stop it first, or it stops by itself and what it did stays on its machine.',
    '3 changes wait to be written to your tracker. They wait until somebody keeps the project.',
  ]);
});
