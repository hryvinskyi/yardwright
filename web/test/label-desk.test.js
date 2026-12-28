import assert from 'node:assert/strict';
import { test } from 'node:test';

import { labelDesk } from '../src/label-desk.js';

test('a label is saved under the name it is known by, in place of the one it was and with a colour only where that is another, and deleted by a name that may hold any sign', async () => {
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  const labels = labelDesk({
    ask: async () => ({ kind: 'ok', value: [] }),
    send: async (change) => {
      sent.push(change);
      return { kind: 'ok', body: {} };
    },
    onChange: () => {},
    onSignedOut: () => {},
  });
  await labels.save({ name: 'Needs  Design', colour: 'violet' }, null);
  await labels.save({ name: 'defect', colour: 'blue' }, { name: 'bug', colour: 'red', items: 1 });
  await labels.save({ name: 'defect', colour: 'red' }, { name: 'bug', colour: 'red', items: 1 });
  await labels.forget('team/ui & more');
  assert.deepEqual(sent, [
    { method: 'PUT', path: '/labels', body: { name: 'needs design', colour: 'violet' } },
    { method: 'PUT', path: '/labels', body: { name: 'defect', colour: 'blue', instead_of: 'bug' } },
    { method: 'PUT', path: '/labels', body: { name: 'defect', instead_of: 'bug' } },
    { method: 'DELETE', path: '/labels?name=team%2Fui+%26+more' },
  ]);
});
