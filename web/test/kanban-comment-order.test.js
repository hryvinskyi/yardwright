import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isGone, withEdited } from '../src/kanban-comment-order.js';

/**
 * A comment, by its id and the minute it was written at.
 * @param {number} id
 * @param {number} minute
 */
const comment = (id, minute) => ({ id, at: new Date(Date.UTC(2026, 2, 2, 10, minute)) });

/** Read from the tracker after the next one was written here, though somebody wrote it before. */
const readLate = comment(9, 0);
const here = comment(8, 2);
const latest = comment(10, 4);

test('comments stand in the order they were written, wherever each was read from', () => {
  assert.deepEqual(withEdited([latest, here, readLate], []), [latest, here, readLate]);
});

test('one that is still being changed keeps its place when the list no longer has it', () => {
  assert.deepEqual(withEdited([latest, readLate], [here]), [latest, here, readLate]);
  assert.deepEqual(withEdited([latest, here], [readLate]), [latest, here, readLate]);
  assert.deepEqual(withEdited([latest, here, readLate], [here]), [latest, here, readLate]);
});

test('a comment the list no longer has was deleted, unless older ones are left out and it is one of them', () => {
  /** @param {ReturnType<typeof comment>[]} notes @param {number} notesLeftOut */
  const list = (notes, notesLeftOut) => ({ notes, notesLeftOut });
  assert.equal(isGone(list([latest, here, readLate], 0), here), false);
  assert.equal(isGone(list([latest, readLate], 0), here), true);
  assert.equal(isGone(list([latest, readLate], 3), here), true);
  assert.equal(isGone(list([latest, here], 3), readLate), false);
});
