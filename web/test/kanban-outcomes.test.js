import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { refusalText, saidOf as said, similarIn } from '../src/kanban-outcomes.js';

const SUBJECT = { id: 7, label: 'widgets#7' };

/**
 * What the board says once a change is made.
 * @param {import('../src/kanban-requests.js').Ask} ask
 * @param {import('../src/kanban-requests.js').Subject} subject
 * @param {unknown} body
 * @param {import('../src/kanban-filled.js').Entries} [entries]
 */
const saidOf = (ask, subject, body, entries = []) => said(ask, subject, body, filledWith(entries), (id) => `widgets#${id}`);

test('a creation refused for similar items names them, and another refusal names none', () => {
  assert.deepEqual(similarIn({ similar: [{ id: 4, title: 'Export the orders', status: 'open' }] }), [{ id: 4, title: 'Export the orders' }]);
  assert.deepEqual(similarIn({}), []);
});

test('a change of stage that moved nothing says that somebody was faster', () => {
  assert.equal(saidOf('to-qa', SUBJECT, { from: 'claimed', to: 'ready_for_qa' }), 'widgets#7 is in QA.');
  assert.match(saidOf('to-qa', SUBJECT, { from: 'done', to: 'done' }), /Nothing changed/);
});

test('a move in the queue says which item it goes past, unless it was there already', () => {
  /** @param {string} place @param {boolean} [moved] */
  const said = (place, moved = true) => saidOf('reorder', SUBJECT, { moved }, [['place', place]]);
  assert.equal(said('after:9'), 'widgets#7 is now after widgets#9 in the queue.');
  assert.equal(said('top'), 'widgets#7 moved in the queue.');
  assert.equal(said('after:9', false), 'widgets#7 was there already.');
});

test('a creation that found the item says that it created nothing', () => {
  const item = { id: 9, title: 'Export orders' };
  assert.equal(saidOf('new', SUBJECT, { item, created: true }), '“Export orders” is created.');
  assert.match(saidOf('new', SUBJECT, { item, created: false }), /was there already/);
});

test('a subtask that was there already is said not to be part of the item it was asked for', () => {
  const asked = /** @type {const} */ ([['parent', '40']]);
  const item = { id: 9, title: 'Round the tax' };
  assert.equal(saidOf('new', SUBJECT, { item, parent: 40, created: true }, asked), '“Round the tax” is created as part of widgets#40.');
  assert.equal(saidOf('new', SUBJECT, { item, parent: 40, created: false }, asked), '“Round the tax” was there already, so nothing was created.');
  for (const parent of [null, 12]) {
    assert.equal(
      saidOf('new', SUBJECT, { item, parent, created: false }, asked),
      '“Round the tax” was there already, so nothing was created, and it is not part of widgets#40.',
    );
  }
});

test('the labels that an item found has not are named, and none that it has', () => {
  const item = { id: 9, title: 'Round the tax' };
  const found = (/** @type {readonly string[]} */ labels) => saidOf('new', SUBJECT, { item, labels, created: false }, [['label', 'bug'], ['label', 'ui']]);
  assert.equal(found(['bug', 'docs', 'ui']), '“Round the tax” was there already, so nothing was created.');
  assert.equal(found(['bug']), '“Round the tax” was there already, so nothing was created. It did not get the label ui.');
  assert.equal(found([]), '“Round the tax” was there already, so nothing was created. It did not get the labels bug and ui.');
});

test('a link of the same work names the item that was closed; one that closed none says how it stands', () => {
  const link = (/** @type {number | null} */ dropped, existing = false) => saidOf('link', SUBJECT, { dropped, existing }, [['item', '9'], ['kind', 'same']]);
  assert.equal(link(9), 'widgets#9 is closed: it is the same work as widgets#7.');
  assert.equal(link(7), 'widgets#7 is closed: it is the same work as widgets#9.');
  assert.equal(link(null), 'widgets#7 and widgets#9 are linked.');
  assert.equal(link(null, true), 'widgets#7 and widgets#9 were linked so already.');
});

test('what was taken back already is said to be gone', () => {
  assert.equal(saidOf('unlink', SUBJECT, { removed: true }), 'The link is taken back.');
  assert.equal(saidOf('unlink', SUBJECT, { removed: false }), 'The link was gone already.');
  const out = (/** @type {readonly unknown[]} */ changes) => saidOf('apart', SUBJECT, { item: { id: 7 }, changes }, [['parent', '40']]);
  assert.equal(out([{ field: 'parent', before: '#40', after: null }]), 'widgets#7 is taken out.');
  assert.equal(out([]), 'widgets#7 was not part of widgets#40 any more.');
  assert.equal(saidOf('wait-no-more', SUBJECT, { changed: true }, [['item', '9']]), 'widgets#7 does not wait for widgets#9 any more.');
  assert.equal(saidOf('wait-no-more', SUBJECT, { changed: false }, [['item', '9']]), 'widgets#7 did not wait for widgets#9 any more.');
});

test('a session that got a name is said to have it, and one whose name went to go by its number', () => {
  /** @param {string} name */
  const named = (name) => saidOf('name-session', SUBJECT, {}, [['session', '2'], ['name', name]]);
  assert.equal(named('Another try'), 'The session is called “Another try” now.');
  assert.equal(named(''), 'The session goes by its number again.');
});

test('a claim says which areas it waits for, and it and a creation say that an issue is open for the item', () => {
  const pending = [{ area: 'api:billing', holder: 'bob', asked: true }, { area: 'api:search', holder: 'bob', asked: false }];
  assert.equal(saidOf('claim', SUBJECT, { pending: [] }), 'You hold widgets#7.');
  assert.equal(saidOf('claim', SUBJECT, { pending }), 'You hold widgets#7. It waits for api:billing and api:search from bob.');
  assert.match(saidOf('claim', SUBJECT, { pending: [], issue: { ref: 'gh:acme/widgets#42', number: 42 } }), /Its issue is gh:acme\/widgets#42\.$/);
  assert.match(saidOf('new', SUBJECT, { item: { id: 9, title: 'Export' }, created: true, issue: 'pending' }), /Its issue in the tracker is being opened\.$/);
});

test('a refusal about another member names them; one the board does not know reads as the server words it', () => {
  const refusal = (/** @type {string} */ code, details = {}) => refusalText({ code, message: 'As the server says.', details });
  assert.equal(refusal('area_held', { area: 'api:billing', holder: 'bob' }), 'bob holds api:billing. Leave it out, or ask them to give it up.');
  assert.equal(
    refusal('area_held', { area: 'api:billing', holder: 'bob', waiting: true }),
    'As the server says.',
    'bob only waits for the area, so asking them to give it up helps nobody',
  );
  assert.equal(refusal('held', { holder: 'bob' }), 'bob claimed it a moment ago.');
  assert.equal(
    refusal('held', { holder: 'bob', issue: { ref: 'gh:acme/widgets#42', number: 42 } }),
    'bob claimed it a moment ago. Its issue is gh:acme/widgets#42.',
    'the issue was opened before the claim was refused',
  );
  assert.equal(refusal('dependency_cycle', { issue: { ref: 'gh:acme/widgets#42', number: 42 } }), 'As the server says.');
  assert.match(refusal('run_words_not_understood'), /^The yw that runs this has not said that it can do what you ask for\. Wait until its agent works, update yw there, or/);
  assert.match(refusal('too_many_sessions'), /^This run has had 100 sessions, the most it can have/);
  assert.equal(refusal('run_session_unknown'), 'This run does not have this session any more, so it got no name.');
  assert.equal(refusal('invalid_request', { field: 'session_names' }), 'A name is one line of 80 characters at most, with no invisible ones.');
  assert.equal(refusal('invalid_request', { field: 'name' }), 'As the server says.');
  assert.equal(refusal('toString'), 'As the server says.');
});
