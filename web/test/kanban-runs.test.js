import assert from 'node:assert/strict';
import { test } from 'node:test';

import { hasAgentAtWork, runFacts, runLabel } from '../src/kanban-runs.js';
import { standing } from './kanban-sample.js';

test('the checks that sent work back are told until they run again', () => {
  const back = { round: 2, checks: { passed: 4, total: 5 } };
  assert.deepEqual(runFacts(standing(back)), ['Round 2', '4 of 5 checks passed']);
  assert.deepEqual(runFacts(standing({ ...back, state: 'checking' })), ['Round 2']);
  assert.deepEqual(runFacts(standing({ ...back, state: 'rechecking' })), ['Round 2']);
  assert.deepEqual(runFacts(standing()), [], 'the first round is no news, and no check ran yet');
});

test('a run the machine held up says so whatever it was at, unless it is over', () => {
  assert.equal(runLabel(standing({ heldUp: true })).words, 'Held up by the machine');
  assert.equal(runLabel(standing({ state: 'failed', heldUp: true })).words, 'Run failed');
});

test('an agent is at work while it writes or reviews, unless the machine held the run up', () => {
  assert.equal(hasAgentAtWork(standing()), true);
  assert.equal(hasAgentAtWork(standing({ state: 'reviewing' })), true);
  assert.equal(hasAgentAtWork(standing({ state: 'checking' })), false);
  assert.equal(hasAgentAtWork(standing({ heldUp: true })), false);
});
