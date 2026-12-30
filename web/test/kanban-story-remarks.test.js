// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { story } from '../src/kanban-story.js';
import { inStory, pointOf } from '../src/kanban-story-remarks.js';

/** @typedef {import('../src/kanban-remarks.js').OnPoint} OnPoint */
/** @typedef {import('../src/kanban-remarks.js').OnPicture} OnPicture */

/** A picture as the server answers it. @param {string} commit */
const shot = (commit) => ({ address: `/ui/runs/r-1/pictures/${commit}`, width: 1280, height: 720, commit });

/** A story with these points and one view. @param {string[]} changes @param {unknown} after */
const told = (changes, after) => story({
  title: 'Round the bill',
  why: 'Cents get lost.',
  changes,
  checks: ['lint'],
  more_checks: 0,
  shared: true,
  pull: { label: 'widgets#7', title: 'acme/widgets#7', main: { href: 'https://github.com/acme/widgets/pull/7', outside: true }, out: null },
  views: [{ name: 'cart', caption: 'The total', before: null, after }],
}, '$.story');

/** @type {OnPoint & { text: string }} */
const POINT = { kind: 'point', part: 'changes', nth: 1, quote: 'The sum is exact.', commit: '4ead', text: 'How exact?' };
/** @type {OnPicture & { text: string }} */
const PICTURE = { kind: 'picture', view: 'cart', side: 'after', caption: 'The total', commit: '4ead', text: 'Too small.' };

test('a remark stays with its point when another is told before it, and with its picture when that is made anew', () => {
  const { on, apart } = inStory([POINT, PICTURE], told(['Fees are rounded.', 'The sum is exact.'], shot('c0de')));
  assert.deepEqual(on({ ...POINT, nth: 2, commit: null }), [POINT]);
  assert.deepEqual(on({ ...POINT, nth: 1, quote: 'Fees are rounded.', commit: null }), []);
  assert.deepEqual(on({ ...PICTURE, commit: 'c0de' }), [PICTURE]);
  assert.deepEqual(apart, []);
});

test('remarks on a point told in other words and on a picture that is gone stand apart, and those on lines are elsewhere', () => {
  /** @type {import('../src/kanban-remarks.js').Remark} */
  const line = { kind: 'line', path: 'src/fees.rs', side: 'now', line: 3, quote: 'total', text: 'Up?', commit: '4ead' };
  const { apart } = inStory([POINT, line, PICTURE], told(['The sum is right.'], { reason: 'The command ended with 1' }));
  assert.deepEqual(apart, [POINT, PICTURE]);
});

test('what yw says of the checks is no place for a remark', () => {
  assert.equal(pointOf('checks', 'lint', null), null);
});
