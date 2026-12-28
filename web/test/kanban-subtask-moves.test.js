// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { moveAmong } from '../src/kanban-subtask-moves.js';
import { ticket } from './kanban-sample.js';

/** @param {number} id @param {boolean} [finished] @returns {import('../src/kanban-item.js').Related} */
const part = (id, finished = false) => ({ id, ticket: ticket(id), title: 'Refunds', state: finished ? 'Done' : 'Open', finished });

/** The second one is finished. */
const SUBTASKS = [part(1), part(2, true), part(3), part(4)];

/** @type {[string, number, import('../src/kanban-subtask-moves.js').Way, { place: string, past: number } | null][]} */
const MOVES = [
  ['the first goes later past a finished one', 1, 'later', { place: 'after:3', past: 3 }],
  ['the next goes earlier past a finished one', 3, 'earlier', { place: 'before:1', past: 1 }],
  ['one before the last becomes the last', 3, 'later', { place: 'after:4', past: 4 }],
  ['the first goes no earlier', 1, 'earlier', null],
  ['the last goes no later', 4, 'later', null],
  ['a finished one goes nowhere', 2, 'later', null],
];

for (const [what, id, way, expected] of MOVES) {
  test(`among subtasks ${what}`, () => {
    const move = moveAmong(SUBTASKS, id, way);
    assert.deepEqual(move === null ? null : { ...move, past: move.past.id }, expected);
  });
}
