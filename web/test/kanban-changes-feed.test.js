// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { openChanges } from '../src/kanban-changes-feed.js';
import { settle } from './kanban-harness.js';

test('a fault of the page while it reads the changes is said, and they can be read again', async (t) => {
  const said = t.mock.method(console, 'error', () => {});
  /** @type {string[]} */
  const seen = [];
  let reads = 0;
  const feed = openChanges({
    read: async () => {
      reads += 1;
      if (reads === 1) {
        throw new TypeError('the page is broken');
      }
      return { kind: 'ok', value: null };
    },
    onChange: ({ status }) => seen.push(status),
    onSignedOut: () => {},
  }, 'r-1');
  feed.follow(1);
  await settle();
  assert.deepEqual([seen, said.mock.callCount()], [['reading', 'failed'], 1]);
  feed.again();
  await settle();
  assert.equal(seen.at(-1), 'shown');
});
