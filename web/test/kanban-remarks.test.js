// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hunksOf } from '../src/kanban-diff.js';
import { isSameLine, keptIn, lineOf, messageOf } from '../src/kanban-remarks.js';

/** @typedef {import('../src/kanban-remarks.js').Remark} Remark */

/** @param {Partial<Remark>} [over] @returns {Remark} */
const remark = (over = {}) => ({ path: 'src/list.js', side: 'now', line: 2, quote: 'b', text: 'Why?', commit: '1a2b3c4d5e6f', ...over });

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
  assert.equal(isSameLine(seen, remark()), false);
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [seen, { ...seen, asReviewed: 'yes' }] })).remarks, [seen]);
});

test('remarks written about two commits are told apart', () => {
  const message = messageOf([remark(), remark({ commit: 'ffff0000aaaa' })], ['src/list.js']);
  assert.deepEqual(message.match(/as of the commit \w+/g), ['as of the commit 1a2b3c4d', 'as of the commit ffff0000']);
});

test('a message holds no character that a server refuses, and none that breaks its lines', () => {
  const message = messageOf([remark({ path: 'a\nb.js', quote: 'bell\u0007\tand\u009b', text: 'One\u001b\nTwo' })], []);
  assert.equal(message.split('\n\n')[1], 'a\u{FFFD}b.js, line 2\n> bell\u{FFFD}\tand\u{FFFD}\nOne\u{FFFD}\nTwo');
});

test('what a browser kept that is no remark and no message is left out', () => {
  const going = { key: '7', text: 'Why?', insteadOf: '' };
  assert.deepEqual(keptIn(JSON.stringify({ remarks: [remark(), { path: 3 }, null], going })), { remarks: [remark()], going });
  const nothing = { remarks: [], going: null };
  assert.deepEqual(['{', 'null', null, '{"remarks":{},"going":{"key":7}}'].map(keptIn), [nothing, nothing, nothing, nothing]);
});
