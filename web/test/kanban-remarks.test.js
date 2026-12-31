// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hunksOf } from '../src/kanban-diff.js';
import { lineOf } from '../src/kanban-line-places.js';
import { isSamePlace, keptIn, messageOf } from '../src/kanban-remarks.js';

/** @typedef {import('../src/kanban-remarks.js').Remark} Remark */

/** @typedef {import('../src/kanban-remarks.js').OnLine & { text: string }} LineRemark */

/** @param {Partial<LineRemark>} [over] @returns {LineRemark} */
const remark = (over = {}) => ({ kind: 'line', path: 'src/list.js', side: 'now', line: 2, quote: 'b', text: 'Why?', commit: '1a2b3c4d5e6f', ...over });

test('a remark stays with its line when the file changes around it', () => {
  const lines = hunksOf('@@ -1,2 +1,6 @@\n+b\n+x\n+y\n a\n+b\n-b\n+c\n').flatMap((hunk) => hunk.lines);
  assert.equal(lineOf(remark(), lines)?.now, 1);
  assert.equal(lineOf(remark({ line: 4 }), lines)?.now, 5);
  assert.equal(lineOf(remark({ side: 'old' }), lines)?.old, 2);
  assert.equal(lineOf(remark({ quote: 'gone' }), lines), null);
});

test('a remark is not moved to a line far away that only reads the same', () => {
  /** @param {string} text @param {number} at */
  const added = (text, at) => hunksOf(`@@ -0,0 +${at} @@\n+${text}\n`).flatMap((hunk) => hunk.lines);
  const bracket = remark({ line: 10, quote: '  }' });
  assert.equal(lineOf(bracket, added('  }', 40))?.now, 40);
  assert.equal(lineOf(bracket, added('  }', 41)), null);
  const telling = remark({ line: 10, quote: 'let fee = rate * days;' });
  assert.equal(lineOf(telling, added(telling.quote, 900))?.now, 900, 'a line of its own words has moved');
  assert.equal(lineOf(telling, [...added(telling.quote, 900), ...added(telling.quote, 990)]), null, 'either can be it');
});

test('the agent is told the commit, the file, the line and its words with every remark, in the order of the files', () => {
  const message = messageOf([
    remark({ path: 'src/z.js', line: 9, text: ' Keep it. ' }),
    remark({ line: 21, quote: '  const all = [];' }),
    remark({ line: 3, side: 'old', quote: '   ', text: 'Bring it back.' }),
  ], ['src/list.js', 'src/z.js']);
  assert.equal(message, [
    'Remarks on what you changed, as of the commit 1a2b3c4d:',
    'src/list.js, removed line 3\nBring it back.',
    'src/list.js, line 21\n> const all = [];\nWhy?',
    'src/z.js, line 9\n> b\nKeep it.',
  ].join('\n\n'));
});

test('a line that only a reviewer saw is told as that, and is not the line of the same number', () => {
  const seen = remark({ asReviewed: true });
  assert.match(messageOf([seen], []), /^src\/list\.js, line 2 as the reviewer saw it, which may be elsewhere now or gone$/m);
  assert.equal(isSamePlace(seen, remark()), false);
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [seen, { ...seen, asReviewed: 'yes' }] })).remarks, [seen]);
});

/** @type {Remark} */
const POINT = { kind: 'point', part: 'changes', nth: 2, quote: 'Every fee is rounded.', text: 'Up or down?', commit: '1a2b3c4d5e6f' };
/** @type {Remark} */
const PICTURE = { kind: 'picture', view: 'cart', side: 'after', caption: 'The total', text: 'Too small.', commit: 'ffff0000aaaa' };

test('the agent is told which point of its story and which picture a remark is on, before the lines of the same commit', () => {
  const why = { ...POINT, part: /** @type {const} */ ('why'), nth: null, quote: 'Cents get lost.', text: 'Where?' };
  assert.equal(messageOf([remark(), PICTURE, POINT, why], ['src/list.js']), [
    'Remarks on what you changed, as of the commit 1a2b3c4d:',
    'The story of your change, Why\n> Cents get lost.\nWhere?',
    'The story of your change, What changed, point 2\n> Every fee is rounded.\nUp or down?',
    'src/list.js, line 2\n> b\nWhy?',
    'Remarks on what you changed, as of the commit ffff0000:',
    'The picture “cart” after the change: The total\nToo small.',
  ].join('\n\n'));
});

test('a point of the story of a run that told no commit goes to the agent without one', () => {
  assert.match(messageOf([{ ...POINT, commit: null }], []), /^Remarks on what you changed:\n\nThe story of your change, What changed, point 2\n/);
});

test('remarks written about two commits are told apart', () => {
  const message = messageOf([remark(), remark({ commit: 'ffff0000aaaa' })], ['src/list.js']);
  assert.deepEqual(message.match(/as of the commit \w+/g), ['as of the commit 1a2b3c4d', 'as of the commit ffff0000']);
});

test('a message holds no character that a server refuses, and none that breaks its lines', () => {
  const message = messageOf([remark({ path: 'a\nb.js', quote: 'bell\u0007\tand\u009b', text: 'One\u001b\nTwo' })], []);
  assert.equal(message.split('\n\n')[1], 'a\u{FFFD}b.js, line 2\n> bell\u{FFFD}\tand\u{FFFD}\nOne\u{FFFD}\nTwo');
});

test('a remark that a browser kept before there were others than on lines is on its line', () => {
  const { kind, ...before } = remark();
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [before] })).remarks, [remark()]);
});

test('remarks on the story and on its pictures are kept, and one on a part yw wrote itself is none', () => {
  const kept = [POINT, { ...POINT, nth: null, commit: null }, PICTURE];
  const broken = [{ ...POINT, part: 'checks' }, { ...POINT, commit: 7 }, { ...PICTURE, side: 'now' }, { ...PICTURE, kind: 'film' }];
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [...kept, ...broken] })).remarks, kept);
});

test('what a browser kept that is no remark and no message is left out', () => {
  const going = { key: '7', text: 'Why?', insteadOf: '' };
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [remark(), { path: 3 }, null], going })), { remarks: [remark()], going });
  const nothing = { remarks: [], going: null };
  assert.deepEqual(['{', 'null', null, '{"remarks":{},"going":{"key":7}}'].map(keptIn), [nothing, nothing, nothing, nothing]);
});
