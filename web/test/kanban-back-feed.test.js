import assert from 'node:assert/strict';
import { test } from 'node:test';

import { wentBackWords } from '../src/kanban-back-words.js';
import { entriesOf } from '../src/kanban-entries.js';
import { seenOf } from '../src/kanban-entry-filter.js';
import { parseSteps } from '../src/kanban-steps.js';

/** The steps an answer holds, numbered from 1. @param {...object} bodies */
const read = (...bodies) => parseSteps({
  steps: bodies.map((body, at) => ({ seq: at + 1, at: '2026-03-01T10:00:00Z', agent: null, ...body })),
  more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed: null,
}).steps;

/** @param {object} [over] */
const wentBack = (over = {}) => ({ kind: 'went_back', return: 2, to: { turn: 4 }, files: 'brought', ...over });

/** @type {[string, object, { name: string, begins: string, files: string }][]} */
const SAID = [
  ['to an answer, with its files', { reply: { start: 'Both are rounded once.\nAll of it.' } }, { name: 'You went back to an earlier answer', begins: 'Both are rounded once.', files: 'With its files.' }],
  ['without its files', { files: 'kept' }, { name: 'You went back to an earlier answer', begins: '', files: 'Without its files.' }],
  ['where the files were the same', { files: 'same' }, { name: 'You went back to an earlier answer', begins: '', files: 'The files were the same already.' }],
  ['to where it was before a return, saying the least of files it cannot tell of', { to: { return: 1 }, files: 'the_moon_is_full' }, { name: 'You went back to where it was before', begins: '', files: 'Without its files.' }],
  ['to a place unknown here', { to: { moon: 1 } }, { name: 'You went back to an earlier place', begins: '', files: 'With its files.' }],
];

for (const [what, over, expected] of SAID) {
  test(`that a run went back is told of: ${what}`, () => {
    const [entry] = entriesOf(read(wentBack(over)), null);
    assert.deepEqual(entry?.what.kind === 'went_back' && [entry.what.number, wentBackWords(entry.what)], [2, expected]);
  });
}

test('that a run went back stays in sight whatever is looked at, and is found by the answer it went back to', () => {
  const entries = entriesOf(read(
    { kind: 'called', call: 'c-1', tool: 'Bash', does: 'run', title: 'cargo test' }, wentBack({ reply: { start: 'Both are rounded once.' } }), { kind: 'said', text: { start: 'So' } },
  ), null);
  /** @param {import('../src/kanban-entry-filter.js').Asked} asked */
  const kinds = (asked) => seenOf(entries, asked).map(({ what }) => what.kind);
  assert.deepEqual(kinds({ group: 'commands', find: '' }), ['call', 'went_back']);
  assert.deepEqual(kinds({ group: 'all', find: 'rounded ONCE' }), ['went_back']);
  const [call] = entries;
  assert.equal(call?.what.kind === 'call' && call.what.left, true, 'what was still open is not under way after it');
});

test('the step that ended a turn names it', () => {
  assert.deepEqual(read({ kind: 'said', text: { start: 'So' }, turn: 4 }, { kind: 'said', text: { start: 'Then' } }).map(({ turn }) => turn), [4, null]);
});
