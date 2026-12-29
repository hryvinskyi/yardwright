import assert from 'node:assert/strict';
import { test } from 'node:test';

import { canGoOn, hasAgentAtWork, isAtWork, isDriven, runFacts, runLabel, standing as parseStanding } from '../src/kanban-runs.js';
import { standing } from './kanban-sample.js';

test('the checks that sent work back are told until they run again', () => {
  const back = { round: 2, checks: { passed: 4, total: 5 } };
  assert.deepEqual(runFacts(standing(back)), ['Round 2', '4 of 5 checks passed']);
  assert.deepEqual(runFacts(standing({ ...back, state: 'checking' })), ['Round 2']);
  assert.deepEqual(runFacts(standing({ ...back, state: 'rechecking' })), ['Round 2']);
  assert.deepEqual(runFacts(standing()), [], 'the first round is no news, and no check ran yet');
});

test('a run with a pipeline of its own says first which of its steps it stands on', () => {
  const back = { round: 2, checks: { passed: 4, total: 5 }, place: { step: 'reproduce', number: 1, of: 5 } };
  assert.deepEqual(runFacts(standing(back)), ['reproduce, 1 of 5', 'Round 2', '4 of 5 checks passed']);
});

test('the place of a run in its pipeline is read from an answer, and one that does not tell it is refused', () => {
  const without = { state: 'implementing', held_up: false, round: 1, checks: null };
  const place = { name: 'bug', step: 'reproduce', number: 1, of: 5 };
  assert.deepEqual(parseStanding({ ...without, pipeline: place }, '$.run').place, { step: 'reproduce', number: 1, of: 5 });
  assert.equal(parseStanding({ ...without, pipeline: null }, '$.run').place, null);
  assert.throws(() => parseStanding(without, '$.run'), { name: 'ContractError', path: '$.run.pipeline' });
  assert.throws(() => parseStanding({ ...without, pipeline: { ...place, number: '1' } }, '$.run'), { path: '$.run.pipeline.number' });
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

test('a run that answered is read, says so and is over: nothing works on it and it does not go on', () => {
  const answered = parseStanding({ state: 'answered', held_up: false, round: 1, checks: null, pipeline: null }, '$.run');
  assert.equal(runLabel(answered, 'resting').words, 'Answered');
  assert.equal(isAtWork(answered), false);
  assert.equal(canGoOn({ standing: answered, tended: 'resting' }, true), false);
});

test('a process is at a run unless it waits for a person, is held up, or its machine says that none is', () => {
  assert.equal(isDriven(standing(), 'unknown'), true);
  assert.equal(isDriven(standing({ state: 'waiting_for_ci' }), 'carried'), true);
  assert.equal(isDriven(standing(), 'resting'), false);
  assert.equal(isDriven(standing({ heldUp: true }), 'carried'), false);
  assert.equal(isDriven(standing({ state: 'waiting_for_answer' }), 'carried'), false);
  assert.equal(isDriven(standing({ state: 'merged' }), 'unknown'), false);
});
