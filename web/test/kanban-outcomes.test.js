import assert from 'node:assert/strict';
import { test } from 'node:test';

import { refusalText, saidOf, similarIn } from '../src/kanban-outcomes.js';

const SUBJECT = { id: 7, label: 'widgets#7' };

test('a creation refused for similar items names them, and another refusal names none', () => {
  assert.deepEqual(similarIn({ similar: [{ id: 4, title: 'Export the orders', status: 'open' }] }), [{ id: 4, title: 'Export the orders' }]);
  assert.deepEqual(similarIn({}), []);
});

test('a change of stage that moved nothing says that somebody was faster', () => {
  assert.equal(saidOf('to-qa', SUBJECT, { from: 'claimed', to: 'ready_for_qa' }), 'widgets#7 is in QA.');
  assert.match(saidOf('to-qa', SUBJECT, { from: 'done', to: 'done' }), /Nothing changed/);
});

test('a creation that found the item says that it created nothing', () => {
  const item = { id: 9, title: 'Export orders' };
  assert.equal(saidOf('new', SUBJECT, { item, created: true }), '“Export orders” is created.');
  assert.match(saidOf('new', SUBJECT, { item, created: false }), /was there already/);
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
  assert.equal(refusal('toString'), 'As the server says.');
});
