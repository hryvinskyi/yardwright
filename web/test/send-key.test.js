import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isSending } from '../src/send-key.js';

/** @param {Partial<KeyboardEvent>} [held] */
const enter = (held = {}) => ({ key: 'Enter', keyCode: 13, metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, isComposing: false, ...held });

test('Enter with the command key or Control sends, whatever was chosen', () => {
  for (const choice of /** @type {const} */ (['command', 'plain'])) {
    assert.equal(isSending(enter({ metaKey: true }), choice), true);
    assert.equal(isSending(enter({ ctrlKey: true }), choice), true);
  }
});

test('Enter alone sends only when it was chosen, and with Shift it makes a new line', () => {
  assert.equal(isSending(enter(), 'command'), false);
  assert.equal(isSending(enter(), 'plain'), true);
  assert.equal(isSending(enter({ shiftKey: true }), 'plain'), false);
});

test('an Enter that ends the composing of a letter sends nothing', () => {
  assert.equal(isSending(enter({ isComposing: true }), 'plain'), false);
  assert.equal(isSending(enter({ isComposing: true, metaKey: true }), 'plain'), false);
  assert.equal(isSending(enter({ keyCode: 229 }), 'plain'), false, 'one that Safari tells after the composing ended');
});
