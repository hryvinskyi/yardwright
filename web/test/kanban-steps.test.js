import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseSteps } from '../src/kanban-steps.js';

const page = (/** @type {object} */ body) => ({
  steps: [{ seq: 1, at: '2026-03-01T10:00:00.123456789Z', agent: null, ...body }],
  more: false,
  helpers: [{ helper: 'h-1', role: 'Explore', title: 'Find it', end: null }],
  ended: false,
  full: false,
  removed: false,
  words: null,
  changed: null,
});

test('a step says when it was written down, and a text what is missing from it', () => {
  const whole = parseSteps(page({ kind: 'said', text: { start: 'Hi' } }));
  assert.equal(whole.steps[0]?.at.toISOString(), '2026-03-01T10:00:00.123Z');
  assert.deepEqual(whole.steps[0]?.body, { kind: 'said', text: { start: 'Hi', leftOut: 0, end: '' } });

  const cut = parseSteps(page({ kind: 'answered', call: 'c-1', failed: true, exit: -1, output: { start: 'a', left_out: 7, end: 'z' } }));
  assert.deepEqual(cut.steps[0]?.body, { kind: 'answered', call: 'c-1', failed: true, exit: -1, output: { start: 'a', leftOut: 7, end: 'z' } });
});

test('what waits to be heard comes with the steps, and says whether it can still be changed', () => {
  assert.equal(parseSteps(page({ kind: 'told', text: { start: 'Keep it' } })).words, null);
  const words = { key: 'w-1', text: 'Keep it', said_at: '2026-03-01T10:00:00Z', taken: true };
  const waiting = parseSteps({ ...page({ kind: 'lost' }), words }).words;
  assert.deepEqual(waiting, { key: 'w-1', text: 'Keep it', saidAt: new Date('2026-03-01T10:00:00Z'), taken: true });
});

test('a step of another shape is refused with the place it broke at', () => {
  assert.throws(() => parseSteps(page({ kind: 'dreamt' })), /\$\.steps\[0\]\.kind/);
  assert.throws(() => parseSteps(page({ kind: 'said', text: 'Hi' })), /\$\.steps\[0\]\.text/);
});
