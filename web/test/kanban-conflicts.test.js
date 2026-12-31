// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { conflictWords, createConflicts } from '../src/kanban-conflicts.js';
import { parseAnswer } from '../src/kanban-machine-answer.js';
import { machineOf } from './machine-by-hand.js';

/** @typedef {import('../src/kanban-machine-answer.js').Conflicts} Conflicts */

/** @param {unknown} conflicts @returns {Conflicts} */
const told = (conflicts) => {
  const answer = parseAnswer({ answer: { conflicts } });
  assert.ok(answer?.kind === 'conflicts');
  return answer.conflicts;
};

/** @type {[string, unknown, ReturnType<typeof conflictWords>][]} */
const ANSWERS = [
  [
    'the files, when git named all of them',
    { standing: 'in_files', files: { names: ['src/bill.rs', 'src/tax.rs'], whole: true } },
    { says: '2 files conflict with main:', names: ['src/bill.rs', 'src/tax.rs'], more: null, isClash: true },
  ],
  [
    'that there are more files than it names',
    { standing: 'in_files', files: { names: ['src/bill.rs'], whole: false } },
    { says: 'These files conflict with main:', names: ['src/bill.rs'], more: 'And more, which are not named here.', isClash: true },
  ],
  ['that nothing conflicts', { standing: 'none' }, { says: 'Nothing conflicts: main merges into the branch as it is.', names: [], more: null, isClash: false }],
  [
    'that there is a conflict git named no files for',
    { standing: 'unnamed' },
    { says: 'The branch conflicts with main, but git named no files.', names: [], more: null, isClash: true },
  ],
  [
    'why it cannot tell',
    { standing: 'unknown', why: 'Git 2.41 or later is needed for this.' },
    { says: 'Its machine cannot tell whether anything conflicts. Git 2.41 or later is needed for this.', names: [], more: null, isClash: false },
  ],
  ['that it still reckons', { standing: 'reckoning' }, { says: 'Looking which files conflict with main…', names: [], more: null, isClash: false }],
];

for (const [what, answer, words] of ANSWERS) {
  test(`a machine tells ${what}`, () => {
    assert.deepEqual(conflictWords(told(answer), 'main'), words);
  });
}

test('a machine that still reckons is asked on until it tells, and then no more', async () => {
  const { deps, wants, hears, ring, waits } = machineOf();
  const conflicts = createConflicts({ ...deps, onChange: () => {} });
  conflicts.look('r-1');
  assert.equal(conflicts.known().status, 'reading');
  await hears({ kind: 'answered', answer: { kind: 'conflicts', conflicts: { standing: 'reckoning' } } });
  assert.deepEqual(waits(), [1000]);
  await ring();
  await hears({ kind: 'answered', answer: { kind: 'conflicts', conflicts: { standing: 'none' } } });
  assert.deepEqual(waits(), []);
  assert.deepEqual(wants(), [{ want: 'conflicts' }, { want: 'conflicts' }]);
  assert.deepEqual(conflicts.known(), { run: 'r-1', status: 'shown', says: null, answer: { standing: 'none' } });
});

test('a machine that did not answer is asked again, one the server does not ask is not, and neither is any once nobody looks', async () => {
  const { deps, asks, hears, waits } = machineOf();
  const conflicts = createConflicts({ ...deps, onChange: () => {} });
  conflicts.look('r-1');
  await hears({ kind: 'silent' });
  assert.deepEqual(waits(), [10_000]);
  conflicts.look('r-1');
  await hears({ kind: 'refused', says: 'The yw on alice-mac is too old to do this there.' });
  assert.deepEqual([waits(), conflicts.known().says], [[], 'The yw on alice-mac is too old to do this there.']);
  conflicts.look('r-1');
  conflicts.leave();
  assert.deepEqual([asks.at(-1)?.signal.aborted, conflicts.known().run], [true, null]);
});
