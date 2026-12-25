import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isPartOf, parentNow, sameWork, waitingMeans } from '../src/kanban-relations.js';
import { bob, card, claim, item, ticket } from './kanban-sample.js';

/** @param {number} id @returns {import('../src/kanban-item.js').Related} */
const related = (id) => ({ id, ticket: ticket(id), title: 'Refunds', state: 'Open', finished: false });

/** @param {number} id */
const under = (id) => ({ id, ticket: ticket(id), title: 'Refunds' });

/** What is on the screen while item 7 is asked to leave item 40. @type {[string, import('../src/kanban-relations.js').Seen, boolean][]} */
const SEEN = [
  ['its own window names that item', { id: 7, card: null, item: item({ id: 7, parent: related(40) }) }, true],
  ['its own window names another', { id: 7, card: card({ id: 7, parent: under(40) }), item: item({ id: 7, parent: related(50) }) }, false],
  ['the window of that item lists it', { id: 7, card: null, item: item({ id: 40, subtasks: [related(7)] }) }, true],
  ['the window of that item lists it no more', { id: 7, card: null, item: item({ id: 40 }) }, false],
  ['its card names that item', { id: 7, card: card({ id: 7, parent: under(40) }), item: null }, true],
  ['its card names none', { id: 7, card: card({ id: 7 }), item: null }, false],
  ['nothing shows it', { id: 7, card: null, item: null }, true],
];

for (const [what, seen, is] of SEEN) {
  test(`an item ${is ? 'may be taken' : 'is not taken'} out of another when ${what}`, () => {
    assert.equal(isPartOf(seen, '40'), is);
  });
}

test('what an item is part of is read from its window when the board does not show it', () => {
  assert.equal(parentNow({ id: 7, card: null, item: item({ id: 7, parent: related(40) }) })?.id, 40);
  assert.equal(parentNow({ id: 7, card: card({ id: 7, parent: under(40) }), item: item({ id: 9 }) })?.id, 40);
});

test('the same work closes the item written down last, unless somebody holds it', () => {
  const older = card({ id: 43, title: 'Round the totals' });
  const newer = (/** @type {Partial<import('../src/kanban-cards.js').Card>} */ over) => card({ id: 44, title: 'Round them', ...over });
  const same = (/** @type {Partial<import('../src/kanban-cards.js').Card>} */ over) => sameWork([older, newer(over)], 43, 44);

  assert.match(same({}).words, /^This closes #44 Round them\./);
  assert.equal(same({}).stops, null);
  assert.match(same({ claim: claim({ holder: bob, mine: false }) }).stops ?? '', /^bob holds it/);
  assert.match(same({ claim: claim() }).stops ?? '', /^You hold it/);
  assert.match(same({ done: { by: bob, at: new Date('2026-03-04T10:00:00Z') } }).words, /closes nothing/);
  assert.equal(sameWork([older], 43, 44).stops, null, 'the board cannot tell for an item it does not show');
});

test('the form says of an item that will wait where it stands now', () => {
  assert.match(waitingMeans(card({})), /^It leaves Ready until/);
  assert.match(waitingMeans(card({ column: 'waiting' })), /^It waits already/);
  assert.match(waitingMeans(card({ claim: claim() })), /^You hold it already/);
  assert.match(waitingMeans(card({ claim: claim({ holder: bob, mine: false }) })), /^Somebody holds it already/);
  assert.doesNotMatch(waitingMeans(null), /hold|leaves Ready/);
});
