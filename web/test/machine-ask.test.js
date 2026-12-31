// @ts-check
import assert from 'node:assert/strict';
import { getEventListeners } from 'node:events';
import { test } from 'node:test';

import { askMachine } from '../src/machine-ask.js';

test('a wait that is over leaves nothing behind on the page, however often it is made again', async () => {
  const leaving = new AbortController();
  let looks = 0;
  const heard = await askMachine({
    make: async () => ({ kind: 'ok', body: { ask: 1 } }),
    read: async () => {
      looks += 1;
      return { kind: 'ok', value: looks < 5 ? null : 'done' };
    },
    timer: { set: (run) => queueMicrotask(run), clear: () => {} },
    leaves: () => false,
  }, leaving.signal);
  assert.deepEqual(heard, { kind: 'answered', answer: 'done' });
  assert.equal(getEventListeners(leaving.signal, 'abort').length, 0);
});
