import assert from 'node:assert/strict';
import { test } from 'node:test';

import { closedAsSame, itemMeant, offered } from '../src/kanban-find-item.js';
import { card, ticket } from './kanban-sample.js';

const tracked = card({
  id: 12, title: 'Export orders', ticket: { ...ticket(12), label: 'widgets#43', title: 'gh:acme/widgets#43' }, created: new Date('2026-03-02T08:00:00Z'),
});
const plain = card({ id: 43, title: 'Round the totals', created: new Date('2026-03-01T08:00:00Z') });
const imported = card({ id: 50, title: 'Print a packing slip', ticket: { ...ticket(50), label: 'trello:43', title: 'trello:43' } });
const CARDS = [imported, tracked, plain];

/** @type {[string, string, number | null][]} */
const TYPED = [
  ['a card picked from the list', offered(tracked), 12],
  ['the short name of an issue', 'widgets#43', 12],
  ['the full name of an issue', ' acme/widgets#43 ', 12],
  ['the number of an item', '#43', 43],
  ['a number alone, also when a ticket elsewhere has it', '43', 43],
  ['the full name of a ticket that is a number', 'trello:43', 50],
  ['the number of an item the board does not show', '#7', 7],
  ['an issue the board does not show', 'widgets#99', null],
  ['a title alone', 'Export', null],
  ['no item at all', '#0', null],
  ['nothing', '', null],
];

for (const [what, typed, id] of TYPED) {
  test(`${what} ${id === null ? 'names no item' : 'names the item'}`, () => {
    assert.equal(itemMeant(CARDS, typed), id);
  });
}

test('of two items that are the same work the one written down last is closed, whichever is asked about', () => {
  assert.equal(closedAsSame(CARDS, 12, 43)?.id, 12);
  assert.equal(closedAsSame(CARDS, 43, 12)?.id, 12);
  assert.equal(closedAsSame(CARDS, 43, 7), null, 'the board cannot tell for an item it does not show');
  const twins = [card({ id: 1 }), card({ id: 2 })];
  assert.equal(closedAsSame(twins, 1, 2)?.id, 2, 'of two written down at once, the one with the greater number');
});
