import assert from 'node:assert/strict';
import { test } from 'node:test';

import { LEAD, WAIT_MS, pressed } from '../src/key-sequence.js';

test('the first key waits for a letter, and the letter in time ends the sequence', () => {
  assert.deepEqual(pressed(null, LEAD, 100), { ledAt: 100, letter: null });
  assert.deepEqual(pressed(100, 'a', 100 + WAIT_MS), { ledAt: null, letter: 'a' });
});

test('a letter that comes too late is a key of its own, and the first key begins anew', () => {
  assert.deepEqual(pressed(100, 'a', 101 + WAIT_MS), { ledAt: null, letter: null });
  assert.deepEqual(pressed(100, LEAD, 101 + WAIT_MS), { ledAt: 101 + WAIT_MS, letter: null });
});

test('a key held with another one leaves the first key waiting', () => {
  assert.deepEqual(pressed(100, 'Shift', 200), { ledAt: 100, letter: null });
});

test('a key that writes nothing takes the first key back and is no letter', () => {
  assert.deepEqual(pressed(100, 'Tab', 200), { ledAt: null, letter: null });
});
