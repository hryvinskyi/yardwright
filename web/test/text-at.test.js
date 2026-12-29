import assert from 'node:assert/strict';
import { test } from 'node:test';

import { keyAct, nameAt, namesTyped, offeredFor, overBy, placeFor } from '../src/text-at.js';

/** What is typed, with `|` where the caret stands. @param {string} drawn */
const at = (drawn) => nameAt(drawn.replace('|', ''), drawn.indexOf('|'));

/** @type {[string, { at: number, typed: string } | null][]} */
const CARETS = [
  ['See @bu|', { at: 4, typed: 'bu' }],
  ['@|', { at: 0, typed: '' }],
  ['(@Bug-1_a|)', { at: 1, typed: 'Bug-1_a' }],
  ['one\n@звіт|', { at: 4, typed: 'звіт' }],
  ['@हिन्दी|', { at: 0, typed: 'हिन्दी' }],
  ['«@bu|»', { at: 1, typed: 'bu' }],
  ['@a @bu|', { at: 3, typed: 'bu' }],
  ['alice@example.com|', null],
  ['@bu|g', null],
  ['@bu g|', null],
  ['@bu.|', { at: 0, typed: 'bu.' }],
  ['@crates/app|', { at: 0, typed: 'crates/app' }],
  ['@asks.rs|', { at: 0, typed: 'asks.rs' }],
  ['Ask @bu|.', { at: 4, typed: 'bu' }],
  ['@crates|/app', null],
  ['@asks|.rs', null],
  ['|@bu', null],
  ['bu|', null],
];

for (const [drawn, name] of CARETS) {
  test(`the name at the caret of ${JSON.stringify(drawn)} is ${JSON.stringify(name?.typed ?? null)}`, () => {
    assert.deepEqual(at(drawn), name);
  });
}

/** A field with the caret at its end. @param {string} value */
const field = (value) => ({ value, selectionStart: value.length, selectionEnd: value.length });

test('a name whose list was put away stays without one until its @ is typed anew', () => {
  const names = namesTyped();
  const one = field('See @bu');
  assert.equal(names.of(one)?.typed, 'bu');
  names.putAway(one);
  assert.equal(names.of(one), null);
  assert.equal(names.of(Object.assign(one, field('See @bug'))), null, 'one more letter');
  assert.equal(names.of(field('See @bug'))?.typed, 'bug', 'another field');
  assert.equal(names.of(Object.assign(one, field('See @bug @')))?.at, 9, 'another @ of the field');

  names.putAway(one);
  names.of(Object.assign(one, field('See @bug ')));
  assert.equal(names.of(Object.assign(one, field('See @bug @')))?.at, 9, 'the same place again');

  names.putAway(one);
  names.begun(Object.assign(one, field('See @bug @')));
  assert.equal(names.of(one)?.at, 9, 'typed over the one before it, or after the page emptied the field');
});

test('a selection has no name', () => {
  assert.equal(namesTyped().of({ value: '@bu', selectionStart: 0, selectionEnd: 3 }), null);
});

test('the texts offered begin with what is typed, then have it in them, whatever its capitals', () => {
  const texts = ['a-bug', 'bug', 'bug-report', 'tests'].map((name) => ({ name, words: 'Words' }));
  /** @param {string} typed */
  const names = (typed) => offeredFor(texts, typed).map(({ name }) => name);
  assert.deepEqual(names('BUG'), ['bug', 'bug-report', 'a-bug']);
  assert.deepEqual(names(''), ['a-bug', 'bug', 'bug-report', 'tests']);
  assert.deepEqual(names('why'), []);

  const composed = [{ name: 'мой', words: 'Words' }];
  assert.equal(offeredFor(composed, 'Мои\u0306').length, 1, 'a letter typed as two characters');
});

test('a text is too long for a field by what the field cannot hold once the text stands for its name', () => {
  const typed = { ...field('See @bu'), maxLength: 10 };
  assert.equal(overBy(typed, 4, '123456'), 0);
  assert.equal(overBy(typed, 4, '1234567'), 1);
  assert.equal(overBy({ ...typed, maxLength: -1 }, 4, '1234567'), 0, 'a field that takes any number');
});

const PLAIN = { metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, isComposing: false, keyCode: 0 };

test('the list has four keys of its own, goes round, and leaves every other one to the field', () => {
  /** @param {string} key @param {Partial<typeof PLAIN>} [held] @param {number} [index] */
  const act = (key, held = {}, index = 0) => keyAct({ ...PLAIN, ...held, key }, index, 3);
  assert.deepEqual(act('ArrowDown'), { kind: 'mark', index: 1 });
  assert.deepEqual(act('ArrowDown', {}, 2), { kind: 'mark', index: 0 });
  assert.deepEqual(act('ArrowUp'), { kind: 'mark', index: 2 });
  assert.deepEqual(act('Enter', {}, 1), { kind: 'take', index: 1 });
  assert.deepEqual(act('Tab', {}, 1), { kind: 'take', index: 1 });
  assert.deepEqual(act('Escape'), { kind: 'put-away' });
  assert.equal(act('a'), null);
  assert.equal(act('Home'), null);
  assert.equal(act('Enter', { metaKey: true }), null);
  assert.equal(act('Enter', { ctrlKey: true }), null);
  assert.equal(act('Tab', { shiftKey: true }), null);
  assert.equal(act('ArrowDown', { altKey: true }), null);
  assert.equal(act('Enter', { isComposing: true }), null);
});

test('while there is nothing to take, a key only puts the line away', () => {
  const act = (/** @type {string} */ key) => keyAct({ ...PLAIN, key }, 0, 0);
  assert.deepEqual(act('Escape'), { kind: 'put-away' });
  for (const key of ['Enter', 'Tab', 'ArrowDown', 'ArrowUp']) {
    assert.equal(act(key), null, key);
  }
});

test('the list stands under the field, above it where there is more room, and over it where there is none', () => {
  const view = { top: 0, bottom: 800 };
  assert.deepEqual(placeFor({ top: 100, bottom: 200 }, view, 300), { top: 204, height: 300 });
  assert.deepEqual(placeFor({ top: 500, bottom: 700 }, view, 300), { top: 196, height: 300 });
  assert.deepEqual(placeFor({ top: 300, bottom: 600 }, view, 400), { top: 8, height: 288 }, 'as high as there is room for');
  assert.deepEqual(placeFor({ top: 20, bottom: 790 }, view, 300), { top: 492, height: 300 });
  assert.deepEqual(placeFor({ top: 150, bottom: 250 }, { top: 100, bottom: 400 }, 300), { top: 254, height: 138 }, 'above a keyboard');
});
