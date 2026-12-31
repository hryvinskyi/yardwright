import assert from 'node:assert/strict';
import { test } from 'node:test';

import { contextWords, currentSession, runSessions } from '../src/kanban-context.js';
import { ContractError } from '../src/shape.js';
import { standing } from './kanban-sample.js';

/** A session as the server tells it. @param {object} [over] */
const told = (over = {}) => ({ number: 1, program: 'Some Agent', model: 'large', effort: null, began_at: '2026-03-02T09:05:00Z', ...over });

/** @param {number} used @param {number} [window] */
const takes = (used, window = 1_000_000) => ({ context: { used, window } });

/** What is said of a run that works in the last of these sessions. @param {readonly object[]} list @param {Parameters<typeof standing>[0]} [stands] */
const words = (list, stands = { state: 'reviewing' }) => contextWords({
  agentSession: currentSession({ current: list.length, list }, '$'),
  standing: standing(stands),
});

test('a session is told by how much of the window of its model it takes, which can be more than all of it', () => {
  assert.equal(words([told(takes(410_000))]), '41% of 1M tokens');
  assert.equal(words([told(takes(9_999))]), 'under 1% of 1M tokens');
  assert.equal(words([told(takes(10_000))]), '1% of 1M tokens');
  assert.equal(words([told(takes(199_999, 200_000))]), '99% of 200K tokens');
  assert.equal(words([told(takes(1_040_000))]), '104% of 1M tokens');
});

test('a session that its program shortened says how many times, also when its size is not told', () => {
  assert.equal(words([told({ ...takes(410_000), shortened: 1 })]), '41% of 1M tokens, shortened once');
  assert.equal(words([told({ ...takes(410_000), shortened: 3 })]), '41% of 1M tokens, shortened 3 times');
  assert.equal(words([told({ shortened: 1 })]), 'not told by its program, shortened once');
});

test('a size nobody told is said to be missing only once the agent was through with its first work, when a program tells it', () => {
  assert.equal(words([told()], { state: 'preparing', round: 1 }), null);
  assert.equal(words([told()], { state: 'implementing', round: 1 }), null);
  assert.equal(words([told(takes(410_000))], { state: 'implementing', round: 1 }), '41% of 1M tokens');
  assert.equal(words([told()], { state: 'implementing', round: 2 }), 'not told by its program');
  assert.equal(words([told()], { state: 'checking', round: 1 }), 'not told by its program');
});

test('a session that another took the place of is through with its work, whatever the other is at', () => {
  const list = [told(), told({ number: 2 })];
  const run = { agentSession: currentSession({ current: 2, list }, '$'), standing: standing({ state: 'implementing', round: 1 }) };
  const [past, current] = runSessions({ current: 2, list }, '$');
  assert.equal(contextWords(run, past), 'not told by its program');
  assert.equal(contextWords(run, current), null);
});

test('of several sessions the one the run works in is told, and of a run that tells of none nothing is', () => {
  assert.equal(words([told(takes(900_000)), told({ number: 2, ...takes(20_000) })]), '2% of 1M tokens');
  assert.equal(contextWords({ agentSession: null, standing: standing({ state: 'reviewing' }) }), null);
  assert.throws(() => currentSession({ current: 2, list: [told()] }, '$'), (error) => error instanceof ContractError && error.path === '$.current');
});
