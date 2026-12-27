import assert from 'node:assert/strict';
import { test } from 'node:test';

import { keyName } from '../src/key-name.js';

test('a letter key of a keyboard set to another script is known by its Latin letter, in the same case', () => {
  assert.equal(keyName({ key: 'п', code: 'KeyG' }), 'g');
  assert.equal(keyName({ key: 'П', code: 'KeyG' }), 'G');
});

test('a key that writes a Latin character is known by what it writes, wherever the layout has it', () => {
  assert.equal(keyName({ key: 'a', code: 'KeyQ' }), 'a');
  assert.equal(keyName({ key: '?', code: 'Slash' }), '?');
});

test('a key that is no letter keeps its own name', () => {
  assert.equal(keyName({ key: 'ArrowUp', code: 'ArrowUp' }), 'ArrowUp');
  assert.equal(keyName({ key: 'є', code: 'Quote' }), 'є');
});
