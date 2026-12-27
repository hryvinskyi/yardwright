import assert from 'node:assert/strict';
import { test } from 'node:test';
import { arrivals } from '../src/alerts.js';
import { board, bob, card, claim, run } from './kanban-sample.js';

/** @typedef {Parameters<typeof run>[0]} Standing */

/** A board on which the viewer's run stands so. @param {Standing} standing @param {string} [name] */
const mine = (standing, name = 'r-0123456789ab') => board([card({ column: 'working', claim: claim(), run: run(standing, { run: name }) })]);

/** @type {readonly { on: string, standing: Standing, tells: readonly string[] }[]} */
const BECAME = [
  { on: 'failed', standing: { state: 'failed' }, tells: ['stopped'] },
  { on: 'was held up by its machine', standing: { state: 'checking', heldUp: true }, tells: ['stopped'] },
  { on: 'opened its pull request', standing: { state: 'waiting_for_person' }, tells: ['ready'] },
  { on: 'was held up with its pull request open', standing: { state: 'waiting_for_person', heldUp: true }, tells: ['stopped'] },
  { on: 'was stopped by its person', standing: { state: 'stopped' }, tells: [] },
  { on: 'asks something, which the page tells itself', standing: { state: 'waiting_for_answer' }, tells: [] },
  { on: 'went on to its checks', standing: { state: 'checking' }, tells: [] },
  { on: 'was merged', standing: { state: 'merged' }, tells: [] },
];

for (const { on, standing, tells } of BECAME) {
  test(`a run of the viewer's that ${on} ${tells.length === 0 ? 'calls nobody' : `calls them as ${tells.join()}`}`, () => {
    assert.deepEqual(arrivals(mine({ state: 'implementing' }), mine(standing)), tells);
  });
}

test('a run that answered calls the member who ran it, though it gave their claim back', () => {
  const answered = (/** @type {boolean} */ own) => board([
    card({ column: 'needs_you', claim: null, run: run({ state: 'answered' }, { runner: { holder: bob, mine: own } }) }),
  ]);
  assert.deepEqual(arrivals(mine({ state: 'implementing' }), answered(true)), ['answered']);
  assert.deepEqual(arrivals(mine({ state: 'implementing' }), answered(false)), []);
});

test('what the first read finds calls nobody, and what was told once is not told again', () => {
  const failed = mine({ state: 'failed' });
  assert.deepEqual(arrivals(null, failed), []);
  assert.deepEqual(arrivals(failed, failed), []);
  assert.deepEqual(arrivals(mine({ state: 'checking', heldUp: true }), failed), []);
});

test('a run that is ready once more calls again, and so does another run in the same place', () => {
  const ready = mine({ state: 'waiting_for_person' });
  assert.deepEqual(arrivals(mine({ state: 'implementing', round: 2 }), ready), ['ready']);
  assert.deepEqual(arrivals(ready, mine({ state: 'waiting_for_person' }, 'r-fedcba987654')), ['ready']);
  assert.deepEqual(arrivals(board([]), ready), ['ready']);
});

test("somebody else's run calls nobody", () => {
  const theirs = (/** @type {Standing} */ standing) => board([card({ column: 'working', claim: claim({ holder: bob, mine: false }), run: run(standing) })]);
  assert.deepEqual(arrivals(theirs({ state: 'implementing' }), theirs({ state: 'failed' })), []);
});

test('runs that stop and runs that are ready at the same time are told apart', () => {
  const two = (/** @type {Standing} */ first, /** @type {Standing} */ second) => board([
    card({ column: 'working', claim: claim(), run: run(first, { run: 'r-0123456789ab' }) }),
    card({ id: 8, column: 'working', claim: claim(), run: run(second, { run: 'r-fedcba987654' }) }),
  ]);
  assert.deepEqual(arrivals(two({}, {}), two({ state: 'waiting_for_person' }, { state: 'failed' })), ['stopped', 'ready']);
});
