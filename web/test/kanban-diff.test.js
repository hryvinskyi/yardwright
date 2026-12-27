// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { besidesSpaces, firstChanged, hunksOf, pairsOf } from '../src/kanban-diff.js';

/** @typedef {import('../src/kanban-diff.js').Line} Line */

/** A line as a reader sees it: its mark, its numbers and its text. @param {Line | null} line */
const told = (line) => (line === null ? '' : `${{ added: '+', removed: '-', kept: ' ' }[line.kind]}${line.old ?? '_'}/${line.now ?? '_'} ${line.text}`);

/** @param {string} patch */
const linesOf = (patch) => hunksOf(patch).flatMap(({ lines }) => lines);

test('every line has the numbers it stands under before the change and after it', () => {
  const [first, second, ...others] = hunksOf('@@ -3,3 +3,3 @@ function list() {\n a\n-b\n+c\n d\n@@ -20 +20,2 @@\n x\n+y\n');
  assert.equal(others.length, 0);
  assert.deepEqual([first?.name, first?.lines.map(told)], ['function list() {', [' 3/3 a', '-4/_ b', '+_/4 c', ' 5/5 d']]);
  assert.deepEqual([second?.name, second?.lines.map(told)], ['', [' 20/20 x', '+_/21 y']]);
});

test('a hunk is named by all of its line, whatever separators that holds', () => {
  const [hunk] = hunksOf('@@ -1 +1 @@ a\u2028b\u2029c\r\n-x\n+y\n');
  assert.deepEqual([hunk?.name, hunk?.lines.length], ['a\u2028b\u2029c\r', 2]);
});

test('a line that looks like a head or a mark of git is a line all the same', () => {
  assert.deepEqual(linesOf('@@ -1,2 +1,2 @@\n-@@ -1 +1 @@\n--- a\n+@@ -9 +9 @@\n+++ b\n').map(told), ['-1/_ @@ -1 +1 @@', '-2/_ -- a', '+_/1 @@ -9 +9 @@', '+_/2 ++ b']);
});

test('a file that ends without a line break says so at its last line', () => {
  assert.deepEqual(linesOf('@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n').map(({ cut }) => cut), [true, false]);
});

test('a line that changed nothing but its spaces is taken as kept, and what stands between stays in order', () => {
  const lines = linesOf('@@ -1,4 +1,4 @@\n-if (a) {\n-gone\n-  b;\n-}\n+if (a)  {\n+new\n+    b;\n+}\n');
  assert.deepEqual(besidesSpaces(lines).map(told), [' 1/1 if (a)  {', '-2/_ gone', '+_/2 new', ' 3/3     b;', ' 4/4 }']);
});

test('of lines that say the same each stands for one, in their order', () => {
  const lines = linesOf('@@ -1,3 +1,3 @@\n-x\n-y\n-x\n+ y\n+ x\n+ x\n');
  assert.deepEqual(besidesSpaces(lines).map(told), ['-1/_ x', ' 2/1  y', ' 3/2  x', '+_/3  x']);
});

test('the first change is at the line as the file is now, or at the one beside what was taken away', () => {
  /** @type {[string, number][]} */
  const patches = [
    ['@@ -6,2 +6,2 @@\n a\n-b\n+c\n@@ -20 +20,2 @@\n x\n+y\n', 7],
    ['@@ -6,3 +6,2 @@\n a\n-b\n c\n', 7],
    ['@@ -6,2 +6 @@\n a\n-b\n', 6],
    ['@@ -1 +0,0 @@\n-a\n', 1],
  ];
  for (const [patch, line] of patches) {
    assert.equal(firstChanged(hunksOf(patch)), line, patch);
  }
});

test('side by side, what came in place of lines stands beside them, and the longer side goes on alone', () => {
  const pairs = pairsOf(linesOf('@@ -1,3 +1,4 @@\n a\n-b\n+c\n+d\n e\n'));
  assert.deepEqual(pairs.map(({ before, after }) => [told(before), told(after)]), [[' 1/1 a', ' 1/1 a'], ['-2/_ b', '+_/2 c'], ['', '+_/3 d'], [' 3/4 e', ' 3/4 e']]);
});
