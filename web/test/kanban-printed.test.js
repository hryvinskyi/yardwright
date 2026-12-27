// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { beginsAt, endsAt, firstToShow, heldWith, piecesOf, placesOf, plainText, textOf } from '../src/kanban-printed.js';

/** @typedef {import('../src/kanban-machine-answer.js').Output} Output */

/** @param {number} from @param {string} text @param {number} [number] */
const part = (from, text, number = 1) => ({ number, from, to: from + text.length, text });

/** @param {number} number @param {Partial<Output>} [over] @returns {Output} */
const output = (number, over = {}) => ({
  number, program: 'unit', stage: 'checking', round: 1, stream: 'all', size: 1, isKept: true, began: new Date(0), ended: new Date(1), end: 'passed', ...over,
});

/** What is held with one more part, while all of it is kept. @param {import('../src/kanban-printed.js').Held | null} held @param {import('../src/kanban-machine-answer.js').OutputPart} next */
const joined = (held, next) => heldWith(held, next, Infinity);

/** @param {import('../src/kanban-printed.js').Held} held */
const read = (held) => textOf(piecesOf(held));

test('the parts of an output join where they touch, and one that touches nothing stands alone', () => {
  const end = joined(null, part(10, 'cd'));
  const grown = joined(end, part(12, 'ef'));
  const whole = joined(grown, part(0, '0123456789'));
  assert.deepEqual([beginsAt(whole), endsAt(whole), read(whole)], [0, 14, '0123456789cdef']);
  assert.equal(joined(whole, part(14, '')), whole, 'nothing was printed since');
  assert.equal(read(joined(whole, part(90, 'later'))), 'later', 'what is between is not known');
  assert.equal(read(joined(whole, part(14, 'another', 2))), 'another');
});

test('of an output that goes on for long the oldest parts leave the page', () => {
  const long = 'x'.repeat(100_000);
  let held = heldWith(null, part(0, long), 400_000);
  for (let at = 1; at < 6; at += 1) {
    held = heldWith(held, part(at * long.length, long), 400_000);
  }
  assert.deepEqual([beginsAt(held), endsAt(held)], [200_000, 600_000]);
});

test('what is held is in pieces of whole lines, which stay as they are when more is read', () => {
  const long = `${'x'.repeat(70_000)}\n`;
  const first = joined(null, part(100, `${long}one\u001b[3`));
  const more = joined(first, part(100 + long.length + 6, '1mtwo\nthree'));
  assert.deepEqual(piecesOf(more), [{ from: 100, text: long }, { from: 100 + long.length + 6, text: 'onetwo\nthree' }]);
  const older = joined(more, part(0, `${'y'.repeat(99)}\n`));
  assert.deepEqual(piecesOf(older).slice(1), piecesOf(more));
  const dots = [part(0, '.'.repeat(70_000)), part(70_000, 'done')].reduce(joined, /** @type {import('../src/kanban-printed.js').Held | null} */ (null));
  assert.deepEqual(dots === null ? [] : piecesOf(dots).map(({ from, text }) => [from, text.length]), [[70_000, 70_004]], 'one line in two parts');
});

test('what a terminal takes for orders is no text, and what is printed over a line replaces it', () => {
  for (const [printed, shown] of [
    ['\u001b[1;31mfailed\u001b[0m: 2', 'failed: 2'],
    ['\u001b]0;title\u0007a \u001b]8;;https://example.com\u001b\\link\u001b]8;;\u001b\\', 'a link'],
    ['one\r\ntwo\r\n', 'one\ntwo\n'],
    ['10%\r50%\r100%\ndone', '100%\ndone'],
    ['50%\r', '50%'],
    ['a\tb\u0000\u0008c', 'a\tbc'],
    ['cut off \u001b[3', 'cut off '],
    ['[31m is text', '[31m is text'],
  ]) {
    assert.equal(plainText(printed ?? ''), shown);
  }
});

test('words are found as they are written, whatever their case, and as many as can be shown', () => {
  /** @param {...string} texts */
  const pieces = (...texts) => texts.map((text, from) => ({ from, text }));
  assert.deepEqual(placesOf(pieces('Error (1)\n', 'in error'), 'ERROR').places, [{ piece: 0, from: 0, to: 5 }, { piece: 1, from: 3, to: 8 }]);
  assert.deepEqual(placesOf(pieces('a.b (c) axb'), 'a.b (').places, [{ piece: 0, from: 0, to: 5 }]);
  assert.deepEqual(placesOf(pieces('any'), ''), { places: [], more: false });
  const { places, more } = placesOf(pieces('a'.repeat(2001)), 'a');
  assert.deepEqual([places.length, more, places[0]?.from, places.at(-1)?.to], [2000, true, 1, 2001], 'the last ones, as an output is read from its end');
});

test('the output shown unasked says most: what works now, then what failed in the last round, then the last', () => {
  const works = output(4, { round: 2, end: null });
  const failed = output(3, { round: 2, end: 'failed' });
  const failedBefore = output(1, { end: 'failed' });
  /** @param {...Output} outputs */
  const first = (...outputs) => firstToShow(outputs)?.number;
  assert.equal(first(failedBefore, failed, works, output(5, { round: 2, end: null, stream: 'err' })), 4);
  assert.equal(first(failedBefore, output(2, { round: 2 }), failed, output(6, { round: 2 })), 3);
  assert.equal(first(output(1, { end: 'unexpected_pass' }), output(2, { end: 'expected_failure' }), output(3)), 1);
  assert.equal(first(failedBefore, output(2, { round: 2 })), 2);
  assert.equal(first(), undefined);
});
