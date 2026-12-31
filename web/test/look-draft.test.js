import assert from 'node:assert/strict';
import { test } from 'node:test';

import { begun, colouredAs, followed, isMeanwhile, isUntouched, lookOf, namedAs } from '../src/look-draft.js';

/** @typedef {import('../src/project-gateway.js').Look} Look */

/** @type {Look} */
const PLAIN = { name: null, colour: 'gray' };
/** @type {Look} */
const SHOP = { name: 'Widgets shop', colour: 'green' };
/** @type {Look} */
const OTHERS = { name: 'Globex', colour: 'red' };

/** The form a person typed `Widgets shop` in and chose green, over what they saw. @param {Look} seen */
const typed = (seen) => colouredAs(namedAs(begun(seen), ' Widgets shop '), 'green');

test('a form nobody touched shows what others make of the project', () => {
  const form = followed(begun(PLAIN), OTHERS);
  assert.deepEqual(lookOf(form), OTHERS);
  assert.equal(isMeanwhile(form, OTHERS), false);
});

test('what a person typed stays when somebody else changes the project, and is told of', () => {
  const form = followed(typed(PLAIN), OTHERS);
  assert.deepEqual(lookOf(form), SHOP);
  assert.deepEqual(form.seen, PLAIN);
  assert.equal(isMeanwhile(form, OTHERS), true);
});

test('a project that looks as the form says, whoever saved it, leaves nothing to save', () => {
  const form = followed(typed(PLAIN), SHOP);
  assert.equal(isMeanwhile(form, SHOP), false);
  assert.equal(isUntouched(form), true);
});

test('a name of blanks is no name', () => {
  assert.deepEqual(lookOf(namedAs(begun(SHOP), '   ')), { name: null, colour: 'green' });
});
