// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { keptChoice } from '../src/kept-choice.js';

/** A window that keeps this much, or refuses to. @param {Storage | null} storage @returns {{ win: Window, tell: (key: string | null) => void }} */
function browser(storage) {
  const events = new EventTarget();
  const win = Object.defineProperty(events, 'localStorage', {
    get() {
      if (storage === null) {
        throw new DOMException('Refused.', 'SecurityError');
      }
      return storage;
    },
  });
  return {
    win: /** @type {Window} */ (/** @type {unknown} */ (win)),
    tell: (key) => events.dispatchEvent(Object.assign(new Event('storage'), { key })),
  };
}

/** @param {Record<string, string>} kept @returns {Storage} */
const keeping = (kept) => /** @type {Storage} */ (/** @type {unknown} */ ({
  getItem: (/** @type {string} */ key) => kept[key] ?? null,
  setItem: (/** @type {string} */ key, /** @type {string} */ value) => {
    kept[key] = value;
  },
}));

const choiceIn = (/** @type {Window} */ win) => keptChoice(win, 'yw.colour', ['red', 'blue']);

test('what was kept and is no choice any more is as if nobody chose', () => {
  assert.equal(choiceIn(browser(keeping({ 'yw.colour': 'green' })).win).chosen(), 'red');
});

test('a browser that keeps nothing says so, and nothing is chosen', () => {
  const choice = choiceIn(browser(null).win);
  assert.equal(choice.choose('blue'), false);
  assert.equal(choice.chosen(), 'red');
});

test('a choice made in another tab is told, and nothing else that tab keeps', () => {
  const { win, tell } = browser(keeping({ 'yw.colour': 'blue' }));
  const choice = choiceIn(win);
  let told = 0;
  choice.subscribe(() => {
    told += 1;
  });
  tell('yw.other');
  assert.equal(told, 0);
  tell('yw.colour');
  tell(null);
  assert.deepEqual([told, choice.chosen()], [2, 'blue']);
});
