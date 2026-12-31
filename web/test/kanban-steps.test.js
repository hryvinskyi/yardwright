import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseSteps } from '../src/kanban-steps.js';
import { NO_WISH } from '../src/kanban-wishes.js';

const page = (/** @type {object} */ body) => ({
  steps: [{ seq: 1, at: '2026-03-01T10:00:00.123456789Z', agent: null, ...body }],
  more: false,
  helpers: [{ helper: 'h-1', role: 'Explore', title: 'Find it', end: null, left: true }, { helper: 'h-2', role: 'Explore', title: 'Read it', end: 'done' }],
  ended: false,
  full: false,
  removed: false,
  words: null,
  changed: null,
});

test('a helper whose agent went on in another session before it told how it ended is left', () => {
  const { helpers } = parseSteps(page({ kind: 'lost' }));
  assert.deepEqual(helpers.map(({ helper, end, left }) => [helper, end, left]), [['h-1', null, true], ['h-2', 'done', false]]);
});

test('a step says when it was written down, and a text what is missing from it', () => {
  const whole = parseSteps(page({ kind: 'said', text: { start: 'Hi' } }));
  assert.equal(whole.steps[0]?.at.toISOString(), '2026-03-01T10:00:00.123Z');
  assert.deepEqual(whole.steps[0]?.body, { kind: 'said', text: { start: 'Hi', leftOut: 0, end: '' }, review: null });

  const cut = parseSteps(page({ kind: 'answered', call: 'c-1', failed: true, exit: -1, output: { start: 'a', left_out: 7, end: 'z' } }));
  assert.deepEqual(cut.steps[0]?.body, {
    kind: 'answered', call: 'c-1', failed: true, exit: -1, refused: null, output: { start: 'a', leftOut: 7, end: 'z' },
  });
});

test('a call that was refused says whether its person can allow it', () => {
  for (const refused of ['can_allow', 'never', 'unknown']) {
    const [step] = parseSteps(page({ kind: 'answered', call: 'c-1', failed: true, exit: null, refused, output: { start: '' } })).steps;
    assert.equal(step?.body.kind === 'answered' && step.body.refused, refused);
  }
});

test('what a reviewer said comes with the decision, each finding at its line, and how many are missing', () => {
  const said = (/** @type {object} */ review) => {
    const [step] = parseSteps(page({ kind: 'said', text: { start: 'All of it' }, review })).steps;
    return step?.body.kind === 'said' ? step.body.review : null;
  };
  const found = { path: 'src/round.rs', line: 12, text: { start: 'It rounds', left_out: 9, end: 'twice.' } };
  assert.deepEqual(said({ decision: 'revise', findings: [found], left_out: 2 }), {
    decision: 'revise', findings: [{ path: 'src/round.rs', line: 12, text: { start: 'It rounds', leftOut: 9, end: 'twice.' } }], leftOut: 2, onRequest: null,
  });
  assert.deepEqual(said({ decision: 'approve', findings: [] }), { decision: 'approve', findings: [], leftOut: 0, onRequest: null });
});

const CART = { key: 'p-1', name: 'cart.png', kind: 'png', size: 2048 };

test('what waits to be heard comes with the steps, and says whether it can still be changed', () => {
  assert.equal(parseSteps(page({ kind: 'told', text: { start: 'Keep it' } })).words, null);
  const words = { key: 'w-1', text: 'Keep it', said_at: '2026-03-01T10:00:00Z', taken: true };
  const waiting = parseSteps({ ...page({ kind: 'lost' }), words }).words;
  assert.deepEqual(waiting, {
    key: 'w-1', text: 'Keep it', saidAt: new Date('2026-03-01T10:00:00Z'), taken: true, pictures: [], wish: NO_WISH, forReviewer: null, back: null, picturesNotTaken: false,
  });
});

test('words to an agent come with their pictures, while they wait and once it heard them', () => {
  const words = { key: 'w-1', text: 'Like this', said_at: '2026-03-01T10:00:00Z', taken: false, pictures: [CART], pictures_not_taken: true };
  const { words: waiting, steps } = parseSteps({ ...page({ kind: 'told', text: { start: 'Like this' }, pictures: [CART] }), words });
  const pictures = [{ key: 'p-1', name: 'cart.png', size: 2048 }];
  assert.deepEqual([waiting?.pictures, waiting?.picturesNotTaken], [pictures, true]);
  assert.deepEqual(steps[0]?.body, { kind: 'told', text: { start: 'Like this', leftOut: 0, end: '' }, pictures, wish: NO_WISH, forReviewer: null, back: null });
  assert.deepEqual(parseSteps(page({ kind: 'told', text: { start: 'Keep it' } })).steps[0]?.body, {
    kind: 'told', text: { start: 'Keep it', leftOut: 0, end: '' }, pictures: [], wish: NO_WISH, forReviewer: null, back: null,
  });
});

test('words to an agent come with what was asked for with them, while they wait and once it heard them', () => {
  /** @param {unknown} wish */
  const read = (wish) => {
    const words = { key: 'w-1', text: 'Go on', said_at: '2026-03-01T10:00:00Z', taken: false, wish };
    const { words: waiting, steps: [step] } = parseSteps({ ...page({ kind: 'told', text: { start: 'Go on' }, wish }), words });
    assert.deepEqual(step?.body.kind === 'told' && step.body.wish, waiting?.wish);
    return waiting?.wish;
  };
  assert.deepEqual(read({ new_session: true }), { newSession: true, agents: null });
  assert.deepEqual(read({ agents: { profile: 'fast' } }), { newSession: false, agents: { profile: 'fast' } });
  assert.deepEqual(read({ agents: { profile: null } }), { newSession: false, agents: { profile: null } }, 'the usual agents are asked for too');
});

test('a step of another shape is refused with the place it broke at', () => {
  assert.throws(() => parseSteps(page({ kind: 'dreamt' })), /\$\.steps\[0\]\.kind/);
  assert.throws(() => parseSteps(page({ kind: 'said', text: 'Hi' })), /\$\.steps\[0\]\.text/);
});
