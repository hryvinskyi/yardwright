import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { isChangeOf, roomOfWords, roomToSay, startOf, typedBeside } from '../src/kanban-words.js';
import { standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-runs.js').RunState} RunState */

/**
 * @param {RunState} state
 * @param {boolean | null} taken what waits: nothing, or words that are taken or not
 * @param {{ ended?: boolean, claim?: import('../src/kanban-whose.js').RunClaim }} [about] whether the run is over, and how its claim stands
 */
const room = (state, taken, { ended = false, claim = 'stands' } = {}) => {
  const run = { standing: standing({ state }), ended: ended ? new Date(0) : null };
  return taken === null ? roomToSay(run, claim) : roomOfWords(run, { taken }, claim);
};

test('an agent is told something until its run is over, but for while it waits for an answer', () => {
  /** @type {readonly RunState[]} */
  const hears = ['preparing', 'implementing', 'checking', 'rechecking', 'reviewing', 'publishing', 'waiting_for_ci', 'waiting_for_person'];
  assert.deepEqual(hears.map((state) => room(state, null)), hears.map(() => 'write'));
  assert.equal(room('waiting_for_answer', null), 'asks');
});

test('what was said is changed until the run is given it, and put away when the run ended before', () => {
  assert.equal(room('checking', false), 'waits');
  assert.equal(room('checking', true), 'taken');
  assert.equal(room('waiting_for_person', false), 'rests');
  assert.equal(room('waiting_for_answer', false), 'held', 'the server takes no change while the agent asks');
  assert.equal(room('failed', true, { ended: true }), 'unheard');
  assert.equal(room('merged', null, { ended: true }), 'over');
});

test('an agent that waits hears nothing more once its run cannot go on', () => {
  /** @param {RunState} state @param {import('../src/kanban-whose.js').RunClaim} claim */
  const rooms = (state, claim) => [room(state, null, { claim }), room(state, false, { claim })];
  assert.deepEqual(rooms('waiting_for_person', 'lost'), ['gone', 'gone']);
  assert.deepEqual(rooms('waiting_for_person', 'closed'), ['gone', 'gone']);
  assert.deepEqual(rooms('waiting_for_answer', 'lost'), ['asks', 'held'], 'with its answer the run claims the item again');
  assert.deepEqual(rooms('waiting_for_answer', 'closed'), ['gone', 'gone']);
  assert.deepEqual(rooms('checking', 'lost'), ['write', 'waits'], 'one at work hears until it stops');
  assert.equal(room('waiting_for_person', false, { ended: true, claim: 'lost' }), 'unheard');
});

/** @param {string} text @param {string} [insteadOf] what was typed, and the words it was to replace */
const typed = (text, insteadOf = '') => filledWith([['instead_of', insteadOf], ['text', text]]);

test('what was typed when other words came is kept beside them, and is added when they are changed', () => {
  const words = { key: 'w-1', text: 'Keep the button.' };
  assert.equal(typedBeside(typed('And the label.'), words), 'And the label.');
  assert.equal(startOf(typed('And the label.'), words), 'Keep the button.\n\nAnd the label.');
  assert.equal(typedBeside(typed('Keep the old button.', 'w-1'), words), '', 'a change of these words is no other text');
  assert.equal(startOf(typed('Keep the old button.', 'w-1'), words), 'Keep the old button.');
  assert.equal(typedBeside(typed('Keep the button.'), words), '', 'these words are what was typed');
  assert.equal(startOf(filledWith([]), words), 'Keep the button.');
  assert.deepEqual(
    [typed('Keep the old button.', 'w-1'), typed('Keep the button.', 'w-1'), typed('', 'w-1'), typed('And the label.')].map((left) => isChangeOf(left, words)),
    [true, false, false, false],
    'only another text for these words changes them',
  );
  assert.equal(typedBeside(typed('And the label.', 'w-1'), null), 'And the label.');
  assert.equal(startOf(typed('And the label.', 'w-1'), null), 'And the label.');
});
