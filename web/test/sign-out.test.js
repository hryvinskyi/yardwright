// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { keepsWordsOf, noteReplaced, settleSignOuts } from '../src/sign-out.js';
import { ofPerson } from '../src/tab-keep.js';

const ALICE = '9';
const BOB = '5';

/** A tab in which both typed something that they did not send. */
function tabOfBoth() {
  /** @type {Map<string, string>} */
  const kept = new Map();
  /** @type {import('../src/tab-keep.js').Store} */
  const store = {
    getItem: (name) => kept.get(name) ?? null,
    setItem: (name, text) => kept.set(name, text),
    removeItem: (name) => kept.delete(name),
    key: (at) => [...kept.keys()][at] ?? null,
    get length() {
      return kept.size;
    },
  };
  [ALICE, BOB].forEach((person) => ofPerson(store, person).setItem('yw.draft.comment', 'Not sent yet'));
  const open = () => store;
  return { open, whoseWords: () => [ALICE, BOB].filter((person) => keepsWordsOf(open, person)) };
}

test('in whose place somebody else signed in is forgotten on the next page that is drawn for another', () => {
  const { open, whoseWords } = tabOfBoth();
  noteReplaced(open, BOB);
  assert.deepEqual(whoseWords(), [ALICE, BOB], 'nothing goes before they are signed out');
  settleSignOuts(open, ALICE);
  assert.deepEqual(whoseWords(), [ALICE]);
});

test('whoever is still signed in keeps what they typed, also when somebody else signs in later', () => {
  const { open, whoseWords } = tabOfBoth();
  noteReplaced(open, BOB);
  settleSignOuts(open, BOB);
  settleSignOuts(open, ALICE);
  assert.deepEqual(whoseWords(), [ALICE, BOB]);
});
