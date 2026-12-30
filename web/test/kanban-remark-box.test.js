import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createRemarkBox } from '../src/kanban-remark-box.js';
import { tab } from './kanban-harness.js';

/** @typedef {import('../src/kanban-remarks.js').Remark} Remark */

/** @param {number} line @param {string} [text] */
const on = (line, text = '') => (/** @type {const} */ ({ kind: 'line', path: 'src/fees.rs', side: 'now', line, quote: `line ${line}`, text, commit: '4ead' }));

/** @param {string} quote @param {string} [text] @param {string | null} [commit] @returns {Remark} */
const told = (quote, text = '', commit = null) => ({ kind: 'point', part: 'changes', nth: 2, quote, text, commit });

/** @param {ReturnType<typeof tab>} storage */
const boxOver = (storage) => createRemarkBox({ storage: () => storage, redraw: () => {} });

test('a remark outlives a reload until it is taken away, and each run has its own', () => {
  const storage = tab();
  const box = boxOver(storage);
  box.write('r-1', on(3));
  box.type('r-1', 'Round it up.');
  box.keep('r-1');
  assert.deepEqual(boxOver(storage).of('r-1'), [on(3, 'Round it up.')]);
  assert.deepEqual(boxOver(storage).of('r-2'), []);
  box.drop('r-1', box.of('r-1'));
  assert.deepEqual(boxOver(storage).of('r-1'), []);
});

test('what was typed is kept when a remark on another line is begun, and forgotten when its form is left', () => {
  const box = boxOver(tab());
  box.write('r-1', on(3));
  box.type('r-1', 'Round it up.');
  box.write('r-1', on(9));
  assert.deepEqual(box.of('r-1'), [on(3, 'Round it up.')]);
  assert.deepEqual(box.open('r-1'), on(9));
  box.type('r-1', 'Never mind.');
  box.leave('r-1');
  assert.deepEqual(box.of('r-1'), [on(3, 'Round it up.')]);
  assert.equal(box.open('r-1'), null);
});

test('a remark written again takes the place of the one on its line', () => {
  const box = boxOver(tab());
  box.write('r-1', on(3));
  box.type('r-1', 'Round it up.');
  box.keep('r-1');
  box.write('r-1', on(3, 'Round it up.'));
  assert.equal(box.typed('r-1'), 'Round it up.');
  box.type('r-1', 'Round it down.');
  box.keep('r-1');
  assert.deepEqual(box.of('r-1'), [on(3, 'Round it down.')]);
});

test('a remark written anew while the others were sent stays', () => {
  const box = boxOver(tab());
  box.write('r-1', on(3));
  box.type('r-1', 'Round it up.');
  box.keep('r-1');
  const sent = box.of('r-1');
  box.write('r-1', on(9));
  box.type('r-1', 'And test it.');
  box.keep('r-1');
  box.drop('r-1', sent);
  assert.deepEqual(box.of('r-1'), [on(9, 'And test it.')]);
});

test('a page that may keep nothing holds the remarks as long as it is open', () => {
  const box = createRemarkBox({ storage: () => { throw new DOMException('refused', 'SecurityError'); }, redraw: () => {} });
  box.write('r-1', on(3));
  box.type('r-1', 'Round it up.');
  box.keep('r-1');
  assert.deepEqual(box.of('r-1'), [on(3, 'Round it up.')]);
});

test('the form that is open on a line stays as it is when its line is pressed again', () => {
  const box = boxOver(tab());
  box.write('r-1', on(3));
  box.type('r-1', 'Round it');
  box.write('r-1', on(3));
  assert.equal(box.typed('r-1'), 'Round it');
  assert.deepEqual(box.of('r-1'), []);
});

test('what somebody else said on a line is added after what the person writes there, or kept there', () => {
  const box = boxOver(tab());
  const { text, ...third } = on(3);
  box.write('r-1', on(3));
  box.type('r-1', 'Always up.');
  const open = box.open('r-1');
  box.add('r-1', third, 'bob wrote: Up?');
  assert.equal(box.typed('r-1'), 'Always up.\n\nbob wrote: Up?');
  assert.notEqual(box.open('r-1'), open, 'its form is drawn anew with what was added');
  assert.deepEqual(box.caret('r-1'), { start: 26, end: 26 });

  box.keep('r-1');
  const { text: other, ...ninth } = on(9);
  box.add('r-1', ninth, 'carol wrote: Down?');
  assert.equal(box.typed('r-1'), 'carol wrote: Down?');
  box.add('r-1', third, 'dave wrote: Both?');
  assert.equal(box.typed('r-1'), 'Always up.\n\nbob wrote: Up?\n\ndave wrote: Both?');
  assert.deepEqual(box.of('r-1').map((one) => one.kind === 'line' && one.line), [3, 9]);
});

test('a form drawn anew goes on where its person writes, and leaves them alone when they are at something else', () => {
  const box = boxOver(tab());
  const remark = on(3, 'Round it');
  box.write('r-1', remark);
  assert.deepEqual(box.caret('r-1'), { start: 8, end: 8 }, 'it begins at the end');
  box.hold('r-1', remark, { start: 2, end: 5 });
  box.type('r-1', 'Round it up');
  assert.deepEqual(box.caret('r-1'), { start: 2, end: 5 });
  box.hold('r-1', on(9), { start: 0, end: 0 });
  assert.deepEqual(box.caret('r-1'), { start: 2, end: 5 }, 'the form of another line is gone already');
  box.hold('r-1', remark, null);
  assert.equal(box.caret('r-1'), null);
});

test('a remark on the story is about the commit that was the last one when it was begun', () => {
  const box = boxOver(tab());
  box.write('r-1', told('Fees are rounded.'));
  box.date('r-1', '4ead');
  box.date('r-1', 'c0de');
  box.type('r-1', 'Up?');
  box.keep('r-1');
  assert.deepEqual(box.of('r-1'), [told('Fees are rounded.', 'Up?', '4ead')]);
});

test('a remark kept before the commit was known gets it, and not while the message with it is on its way', () => {
  const box = boxOver(tab());
  box.write('r-1', told('Fees are rounded.', 'Up?'));
  box.keep('r-1');
  box.setGoing('r-1', { key: '7', text: 'Up?', insteadOf: '' });
  box.date('r-1', '4ead');
  assert.deepEqual(box.of('r-1'), [told('Fees are rounded.', 'Up?')]);
  box.setGoing('r-1', null);
  box.date('r-1', '4ead');
  assert.deepEqual(box.of('r-1'), [told('Fees are rounded.', 'Up?', '4ead')]);
});

test('the message that said the remarks is known after a reload, until they are others', () => {
  const storage = tab();
  const box = boxOver(storage);
  const going = { key: '7', text: 'Round it up.', insteadOf: '' };
  box.write('r-1', on(3, 'Round it up.'));
  box.keep('r-1');
  box.setGoing('r-1', going);
  assert.deepEqual(boxOver(storage).going('r-1'), going);
  box.write('r-1', on(9, 'And test it.'));
  box.keep('r-1');
  assert.equal(box.going('r-1'), null);
  assert.equal(boxOver(storage).going('r-1'), null);
});
