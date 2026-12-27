import assert from 'node:assert/strict';
import { test } from 'node:test';

import { menuStep } from '../src/kanban-menu.js';
import { walkTo } from '../src/kanban-walk.js';

test('the keys go from card to card, past empty columns, and stop at the edges', () => {
  const columns = [[1, 2, 3], [], [4], [5, 6]];
  /** @type {[number | null, string, number][]} */
  const walks = [
    [null, 'j', 1],
    [99, 'ArrowDown', 1],
    [1, 'ArrowDown', 2],
    [3, 'j', 3],
    [2, 'k', 1],
    [1, 'ArrowUp', 1],
    [3, 'l', 4],
    [2, 'ArrowRight', 4],
    [4, 'h', 1],
    [6, 'l', 6],
    [1, 'h', 1],
  ];
  for (const [from, key, to] of walks) {
    assert.equal(walkTo(columns, from, key), to, `${key} from ${from}`);
  }
  assert.equal(walkTo([[], []], null, 'j'), null, 'no card is shown');
});

test('the keys of a menu go round it, and leave the other keys alone', () => {
  assert.equal(menuStep('ArrowDown', 2, 3), 0);
  assert.equal(menuStep('ArrowUp', 0, 3), 2);
  assert.equal(menuStep('ArrowDown', -1, 3), 0, 'no entry has the focus yet');
  assert.equal(menuStep('ArrowUp', -1, 3), 2);
  assert.equal(menuStep('Home', 2, 3), 0);
  assert.equal(menuStep('End', 0, 3), 2);
  assert.equal(menuStep('a', 0, 3), null);
});
