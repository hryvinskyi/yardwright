import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ageText } from '../src/age-text.js';

test('an age is told in the largest whole unit that passed', () => {
  const now = new Date('2026-03-02T12:00:00Z');
  const ago = (/** @type {number} */ seconds) => ageText(new Date(now.getTime() - seconds * 1000), now);

  assert.equal(ago(-5), 'just now', 'the server clock may be ahead');
  assert.equal(ago(59), 'just now');
  assert.equal(ago(60), '1 min');
  assert.equal(ago(3599), '59 min');
  assert.equal(ago(3600), '1 h');
  assert.equal(ago(86_399), '23 h');
  assert.equal(ago(86_400), '1 d');
});
