import assert from 'node:assert/strict';
import { test } from 'node:test';

import { markOf } from '../src/writing-bar.js';

/** @param {Partial<KeyboardEvent>} [held] */
const b = (held = {}) => ({ key: 'b', code: 'KeyB', keyCode: 66, metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, isComposing: false, ...held });

test('bold and italic are on the command key of the keyboard, and on no other', () => {
  assert.equal(markOf(b({ metaKey: true }), true), 'bold');
  assert.equal(markOf(b({ ctrlKey: true }), false), 'bold');
  assert.equal(markOf(b({ key: 'i', code: 'KeyI', metaKey: true }), true), 'italic');
  assert.equal(markOf(b({ ctrlKey: true }), true), null, 'on a Mac it moves the caret');
  assert.equal(markOf(b({ metaKey: true }), false), null);
  assert.equal(markOf(b(), true), null);
  assert.equal(markOf(b({ key: 'e', code: 'KeyE', metaKey: true }), true), null);
});

test('a key held with Shift or Alt too is another one', () => {
  assert.equal(markOf(b({ ctrlKey: true, shiftKey: true }), false), null);
  assert.equal(markOf(b({ ctrlKey: true, altKey: true }), false), null);
});

test('the keys are the same with a keyboard set to another alphabet, and with capitals locked', () => {
  assert.equal(markOf(b({ key: 'и', metaKey: true }), true), 'bold');
  assert.equal(markOf(b({ key: 'B', ctrlKey: true }), false), 'bold');
});
