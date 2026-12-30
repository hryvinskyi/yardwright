import assert from 'node:assert/strict';
import { test } from 'node:test';

import { beganWith } from '../src/kanban-began.js';
import { RUN } from './kanban-sample.js';

test('what a run was started with is read, whichever of it there is', () => {
  assert.deepEqual(beganWith({}, '$'), { base: null, profile: null, from: null });
  assert.deepEqual(beganWith({ base: 'release/2', profile: 'quick', from: { pull: { pr: 'acme/widgets#12', way: 'beside' } } }, '$'), {
    base: 'release/2', profile: 'quick', from: { kind: 'pull', pr: 'acme/widgets#12', way: 'beside' },
  });
  assert.deepEqual(beganWith({ from: { run: RUN } }, '$').from, { kind: 'run', run: RUN });
});
