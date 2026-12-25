// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { nameOf } from '../src/agent-names.js';

/** One title for each way a sentence says what it is about. @type {readonly (readonly [string, string])[]} */
const NAMES = [
  ['Filters in the order list', 'Order Filters'],
  ['Order search is slow for large accounts', 'Order Search'],
  ['Invoice loses its footer', 'Invoice Footer'],
  ['A customer changes the delivery address', 'Delivery Address'],
  ['Rename settings', 'Rename Settings'],
  ['In the invoice footer', 'Invoice Footer'],
  ['Deploy: rollback can restore a wrong version', 'Deploy Rollback'],
  ['Credit notes: round the tax', 'Credit Notes'],
  ['Notifications: round the invoice totals', 'Invoice Totals'],
  ['Search: search is slow', 'Search'],
  ['Login fails on login', 'Login'],
  ['Payments are charged twice', 'Charged Twice'],
  ['Typo in status', 'Status Typo'],
  ['Print the shop’s logo', 'Shop Logo'],
  ['Додати фільтри до списку', 'Фільтри списку'],
  ['ग्राहक सूची', 'ग्राहक सूची'],
];

test('an agent is named by the words that say what its task is about', () => {
  for (const [title, name] of NAMES) {
    assert.equal(nameOf(title, '42'), name, title);
  }
});

test('a title without words gives the number of the task', () => {
  assert.equal(nameOf('404?', 'widgets#42'), 'Task 42');
});

test('a name that would be too long is one word of it, and that one is cut', () => {
  assert.equal(nameOf('Synchronise warehouse availability', '42'), 'Availability');
  assert.equal(nameOf('Internationalisation of notifications', '42'), 'Internationalisat…');
});
