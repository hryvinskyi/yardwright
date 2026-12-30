import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseSteps } from '../src/kanban-steps.js';
import { runTurns, turnAt } from '../src/kanban-turns.js';
import { askedWords, runWishes } from '../src/kanban-wishes.js';
import { goneBack, itemRun, turn } from './kanban-sample.js';

const AT = '2026-03-01T10:00:00Z';

test('a file that this page cannot tell to be free of the work of others is not offered, and a return to a place unknown here is passed over', () => {
  const { turns, returns } = runTurns({
    turns: [
      { number: 3, session: 1, at: AT, files: 'can' },
      { number: 4, session: 2, at: AT, files: 'others_came_in', left_talk: true },
      { number: 5, session: 2, at: AT, files: 'the_moon_is_full', left_talk: true, left_work: true },
    ],
    returns: [
      { number: 1, at: AT, to: { turn: 3 }, files: true, files_before: 'can' },
      { number: 2, at: AT, to: { moon: 3 }, files: true, files_before: 'can' },
      { number: 3, at: AT, to: { return: 1 }, files: false, files_before: 'the_moon_is_full' },
    ],
  }, '$');
  assert.deepEqual(turns.map(({ number, canBring, leftTalk, leftWork }) => [number, canBring, leftTalk, leftWork]), [
    [3, true, false, false], [4, false, true, false], [5, false, true, true],
  ]);
  assert.deepEqual(returns.map(({ number, to, canBring }) => [number, to, canBring]), [
    [1, { kind: 'turn', number: 3 }, true], [3, { kind: 'return', number: 1 }, false],
  ]);
});

test('a run that tells of no turns has none', () => {
  assert.deepEqual(runTurns({ current: 1, list: [] }, '$'), { turns: [], returns: [] });
});

/** @type {[string, Partial<import('../src/kanban-item.js').Run>, number, number | null][]} */
const BEFORE = [
  ['the turn that ended last before it', { turns: [turn(1), turn(2), turn(3)], returns: [goneBack(1, { kind: 'turn', number: 1 }, 2)] }, 1, 2],
  ['the place of the return right before it', { turns: [turn(1), turn(2)], returns: [goneBack(1, { kind: 'turn', number: 1 }, 2), goneBack(2, { kind: 'turn', number: 2 }, 2)] }, 2, 1],
  ['the place before the return that the one before it led to', {
    turns: [turn(1), turn(2)], returns: [goneBack(1, { kind: 'turn', number: 1 }, 2), goneBack(2, { kind: 'return', number: 1 }, 2), goneBack(3, { kind: 'turn', number: 1 }, 2)],
  }, 3, 2],
  ['nothing known, when the return before it is not told of', { turns: [turn(1), turn(2)], returns: [goneBack(4, { kind: 'turn', number: 1 }, 2), goneBack(6, { kind: 'turn', number: 1 }, 2)] }, 6, null],
  ['nothing known, when the turns before it are not told of', { turns: [turn(9)], returns: [goneBack(1, { kind: 'turn', number: 2 }, 8)] }, 1, null],
];

for (const [what, over, number, expected] of BEFORE) {
  test(`where a run was before it went back is ${what}`, () => {
    assert.equal(turnAt(itemRun(over), { kind: 'return', number })?.number ?? null, expected);
  });
}

test('words to go back by are told apart from any other wish, and a place unknown here is still a return', () => {
  /** @param {object} [wish] */
  const told = (wish) => ({ seq: 1, at: AT, agent: null, kind: 'told', text: { start: 'Once' }, wish });
  const { steps } = parseSteps({
    steps: [told({ back: { turn: 4, files: true } }), told({ back: { return: 2, files: false } }), told({ back: { moon: 2, files: true } }), told()],
    more: false, helpers: [], ended: false, full: false, removed: false, words: null, changed: null,
  });
  const read = steps.flatMap(({ body }) => (body.kind === 'told' ? [body] : []));
  assert.deepEqual(read.map(({ back }) => back), [
    { to: { kind: 'turn', number: 4 }, files: true }, { to: { kind: 'return', number: 2 }, files: false }, { to: null, files: true }, null,
  ]);
  assert.deepEqual(read.map(askedWords), [
    'Going back to an earlier answer, with its files.',
    'Going back to where it was before, without its files.',
    'Going back to an earlier place, with its files.',
    '',
  ]);
});

test('that a yw can go back is among what it takes', () => {
  assert.deepEqual(runWishes({ list: [], takes: ['back', 'time_travel'] }, '$').takes, ['back']);
});
