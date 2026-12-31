import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { wishEntries } from '../src/kanban-tell-wish.js';
import { NO_WISH } from '../src/kanban-wishes.js';
import { aloneText, chosenFor, heldOf, isChangeOf, isSaid, notAmong, picturesOf, startOf, typedBeside } from '../src/kanban-words-form.js';

/** @param {string} text @param {string} [insteadOf] what was typed, and the words it was to replace */
const typed = (text, insteadOf = '') => filledWith([['instead_of', insteadOf], ['text', text]]);

test('what was typed when other words came is kept beside them, and is added when they are changed', () => {
  const words = { key: 'w-1', text: 'Keep the button.', pictures: [], wish: NO_WISH };
  assert.equal(typedBeside(typed('And the label.'), words), 'And the label.');
  assert.equal(startOf(typed('And the label.'), words), 'Keep the button.\n\nAnd the label.');
  assert.equal(typedBeside(typed('Keep the old button.', 'w-1'), words), '', 'a change of these words is no other text');
  assert.equal(startOf(typed('Keep the old button.', 'w-1'), words), 'Keep the old button.');
  assert.equal(typedBeside(typed('Keep the button.'), words), '', 'these words are what was typed');
  assert.equal(startOf(filledWith([]), words), 'Keep the button.');
  assert.deepEqual(
    [typed('Keep the old button.', 'w-1'), typed('Keep the button.', 'w-1'), typed('', 'w-1'), typed('And the label.')].map((left) => isChangeOf(left, [], words)),
    [true, false, false, false],
    'only another text for these words changes them',
  );
  assert.equal(typedBeside(typed('And the label.', 'w-1'), null), 'And the label.');
  assert.equal(startOf(typed('And the label.', 'w-1'), null), 'And the label.');
});

const CART = { key: 'p-1', name: 'cart.png', size: 2048 };
const TOTAL = { key: 'p-2', name: 'total.png', size: 1024 };
const SHOWN = { key: 'w-1', text: 'Like this.', taken: false, pictures: [CART, TOTAL], wish: NO_WISH };

/** What stands in a form. @param {string} text @param {string} insteadOf @param {readonly string[]} pictures those of the words that it still has */
const form = (text, insteadOf, pictures) => filledWith([
  ['instead_of', insteadOf], ...pictures.map((key) => /** @type {const} */ (['picture', key])), ['text', text],
]);

/**
 * What stands in a form while the words of `SHOWN` wait, what was chosen in it by the names the server
 * knows it by, and whether it changes those words or is among them already.
 * @type {[string, ReturnType<typeof form>, readonly (string | null)[], 'changes' | 'said' | 'beside'][]}
 */
const STANDS = [
  ['the words as they are', form('Like this.', 'w-1', ['p-1', 'p-2']), [], 'said'],
  ['the words without one of their pictures', form('Like this.', 'w-1', ['p-2']), [], 'changes'],
  ['the words and a picture more', form('Like this.', 'w-1', ['p-1', 'p-2']), [null], 'changes'],
  ['no text, but a picture more', form('', 'w-1', ['p-1', 'p-2']), [null], 'changes'],
  ['neither a text nor a picture of its own', form('', 'w-1', []), [], 'beside'],
  ['words that were sent, though no answer came', form('Like this.', '', []), ['p-1', 'p-2'], 'said'],
  ['such words after a reload, which keeps no chosen picture', form('Like this.', '', []), [], 'said'],
  ['the same text with a picture that nobody sent', form('Like this.', '', []), ['p-1', null], 'beside'],
];

for (const [what, typed, chosen, stands] of STANDS) {
  test(`words that wait and a form that holds ${what}: ${stands}`, () => {
    assert.deepEqual([isChangeOf(typed, chosen, SHOWN), isSaid(typed, chosen, SHOWN)], [stands === 'changes', stands === 'said']);
  });
}

test('what is asked for with words is a part of them: another wish alone changes them, and the same one does not', () => {
  const words = { ...SHOWN, wish: { newSession: true, agents: { profile: 'fast' } } };
  /** @param {import('../src/kanban-wishes.js').Wish} wish @param {string} [text] */
  const stands = (wish, text = 'Like this.') => {
    const typed = filledWith([['instead_of', 'w-1'], ['picture', 'p-1'], ['picture', 'p-2'], ['text', text], ...wishEntries(wish)]);
    return [isChangeOf(typed, [], words), isSaid(typed, [], words)];
  };
  assert.deepEqual(stands(words.wish), [false, true]);
  assert.deepEqual(stands({ ...words.wish, newSession: false }), [true, false]);
  assert.deepEqual(stands({ newSession: true, agents: { profile: null } }), [true, false]);
  assert.deepEqual(stands(NO_WISH, ''), [true, false], 'the text was emptied as well');
  assert.deepEqual(stands(words.wish, ''), [false, false], 'nothing in the form is its own');
});

test('a change begins with the pictures of the words, or with those that were left of them', () => {
  assert.deepEqual(heldOf(filledWith([]), SHOWN), ['p-1', 'p-2']);
  assert.deepEqual(heldOf(form('Like this.', 'w-1', ['p-2']), SHOWN), ['p-2']);
  assert.deepEqual(heldOf(form('And that.', 'w-0', []), SHOWN), ['p-1', 'p-2'], 'what was typed beside is added to all of them');
  assert.deepEqual(picturesOf(['p-2'], SHOWN), { kept: [TOTAL], stayBehind: false });
});

test('pictures of words the agent heard meanwhile do not go with what is typed, and the form tells so', () => {
  const held = heldOf(form('Like that.', 'w-1', ['p-1']), null);
  assert.deepEqual(picturesOf(held, null), { kept: [], stayBehind: true });
  assert.deepEqual(picturesOf(['p-1'], { ...SHOWN, taken: true }), { kept: [], stayBehind: true });
  assert.deepEqual(picturesOf([], null), { kept: [], stayBehind: false }, 'there were none');
});

test('a change of words that wait no longer says what of them does not go with it', () => {
  assert.equal(aloneText({ pictures: false, back: false }), '');
  assert.match(aloneText({ pictures: true, back: false }), /do not wait any more\. This goes on its own, without their pictures\.$/);
  assert.match(aloneText({ pictures: false, back: true }), /This goes on its own, and the run does not go back with it\.$/);
  assert.match(aloneText({ pictures: true, back: true }), /This goes on its own, without their pictures, and the run does not go back with it\.$/);
});

test('a picture chosen for a change before a reload was never sent, so the change goes on without it', () => {
  const change = form('Like this.', 'w-1', ['p-1', 'p-2']);
  assert.equal(isChangeOf(change, chosenFor(change, [], 1, SHOWN), SHOWN), true);
  const sent = form('Like this.', '', []);
  assert.equal(isSaid(sent, chosenFor(sent, [], 1, SHOWN), SHOWN), true, 'words of their own may have come with it');
});

test('of the pictures chosen beside words that wait, those the words have are no longer beside them', () => {
  const files = [{ name: 'cart.png', file: 'p-1' }, { name: 'c.png', file: 'p-3' }, { name: 'd.png', file: null }];
  assert.deepEqual(notAmong(files, SHOWN).map(({ name }) => name), ['c.png', 'd.png']);
  assert.equal(notAmong(files, null).length, 3);
});
