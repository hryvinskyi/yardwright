// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseCandidateAnswer } from '../src/candidate-answers.js';
import { ContractError } from '../src/shape.js';

const C = 'c'.repeat(64);
const NONE = { first: [], more: 0 };

const SCENARIO = {
  name: 'release', base: { ref: 'origin/main' }, recipient: 'production', lists_changes: true, checks: { first: ['test'], more: 0 },
  trials: 25, minutes: 120, publication: 'browser', lacks: { changes: NONE, checks: { first: ['DATABASE_URL'], more: 0 }, publication: NONE },
};

const NIGHTLY = {
  ...SCENARIO, name: 'nightly', base: { tag: 'v*' }, recipient: 'staging', lists_changes: false,
  publication: 'terminal', lacks: { changes: { first: ['FORGE_TOKEN'], more: 2 }, checks: NONE, publication: { first: ['SHOP_TOKEN'], more: 1 } },
};

const KEPT = {
  kind: 'read', candidate: C, name: 'release', recipient: 'production', began_at: '2026-03-02T09:00:00Z', standing: 'passed', trials: 1,
  most_trials: 25, may_be_proposed: true,
};

const PROCESS = {
  key: '5f0c2a9e7b1d4c36', kind: 'publish', candidate: C, proposal: 7, began_at: '2026-03-02T09:20:00Z',
  state: { kind: 'refused', code: 'not_approved', words: 'Nobody approved it.' },
};

const HERE = {
  place: '0123456789abcdef01234567', scenarios: { told: { first: [SCENARIO, NIGHTLY], more: 3 } }, kept: [KEPT], has_more: false, processes: [PROCESS],
  is_busy_in_terminal: false,
};

const BROKEN = {
  kind: 'broken', failure: { kind: 'step', step: 'test', has_started: true }, also_failed: NONE, changes: [0, 1], needed: [0], comes_back: true,
  unproven: NONE, without: { first: [[1]], more: 0 }, stopped: null,
};

const REPORT = {
  candidate: C,
  name: 'release',
  recipient: 'production',
  base: { name: 'origin/main', commit: '1'.repeat(40) },
  commit: '2'.repeat(40),
  changes: [
    { name: 'alice/42-round', revision: '3'.repeat(40), title: 'Round the bill once', item: 'gh:acme/widgets#42', adds: 2 },
    { name: 'bob/43-rates', revision: '4'.repeat(40), title: 'Read the rates once', item: null, adds: 1 },
  ],
  needs: { first: [{ change: 1, needs: 0, known_from: 'it holds its commits' }], more: 0 },
  blockers: 'all',
  in_base: NONE,
  left_out: NONE,
  prepared_by: { first: ['install'], more: 0 },
  checked_by: { first: ['test'], more: 0 },
  most_trials: 25,
  minutes: 120,
  machine: { name: 'bob-mac', system: 'macos aarch64', git: 'git version 2.53.0' },
  began_at: '2026-03-02T09:00:00Z',
  tried_at: '2026-03-02T09:10:00Z',
  trials: [{
    number: 1, purpose: 'whole', changes: [0, 1], in_used_tree: false, seconds: 90,
    outcome: { kind: 'failed', step: 'test', how: 'exit status 1', others: 0 },
  }],
  earlier_trials: 0,
  verdict: BROKEN,
  printed: [{ trial: 1, step: 'test', how: 'exit status 1', tail: '2 tests failed\n', is_cut: false, file: '/home/bob/trials/1-test.log' }],
  reproduce: [`git merge --no-edit ${'3'.repeat(40)}`],
  may_go_on: false,
  has_items: true,
};

/** @param {unknown} candidates */
const answered = (candidates) => parseCandidateAnswer({ answer: { candidates } });

test('what is there is told as the server documents it', () => {
  assert.deepEqual(answered({ here: HERE }), {
    kind: 'here',
    here: {
      place: '0123456789abcdef01234567',
      scenarios: {
        is: 'told',
        first: [{
          name: 'release', base: { is: 'ref', name: 'origin/main' }, recipient: 'production', listsChanges: true, checks: { first: ['test'], more: 0 },
          trials: 25, minutes: 120, publication: 'browser', lacks: { changes: NONE, checks: { first: ['DATABASE_URL'], more: 0 }, publication: NONE },
        }, {
          name: 'nightly', base: { is: 'tag', name: 'v*' }, recipient: 'staging', listsChanges: false, checks: { first: ['test'], more: 0 },
          trials: 25, minutes: 120, publication: 'terminal',
          lacks: { changes: { first: ['FORGE_TOKEN'], more: 2 }, checks: NONE, publication: { first: ['SHOP_TOKEN'], more: 1 } },
        }],
        more: 3,
      },
      kept: [{
        kind: 'read', candidate: C, name: 'release', recipient: 'production', beganAt: new Date('2026-03-02T09:00:00Z'), standing: 'passed',
        trials: 1, mostTrials: 25, mayBeProposed: true,
      }],
      hasMore: false,
      processes: [{
        key: '5f0c2a9e7b1d4c36', kind: 'publish', candidate: C, proposal: 7, beganAt: new Date('2026-03-02T09:20:00Z'),
        state: { kind: 'refused', said: { code: 'not_approved', words: 'Nobody approved it.' } },
      }],
      isBusyInTerminal: false,
    },
  });
});

test('a report is told as the server documents it', () => {
  assert.deepEqual(answered({ report: REPORT }), {
    kind: 'report',
    report: {
      candidate: C,
      name: 'release',
      recipient: 'production',
      base: { name: 'origin/main', commit: '1'.repeat(40) },
      commit: '2'.repeat(40),
      changes: [
        { name: 'alice/42-round', revision: '3'.repeat(40), title: 'Round the bill once', item: 'gh:acme/widgets#42' },
        { name: 'bob/43-rates', revision: '4'.repeat(40), title: 'Read the rates once', item: null },
      ],
      needs: { first: [{ change: 1, needs: 0, knownFrom: 'it holds its commits' }], more: 0 },
      blockers: 'all',
      inBase: NONE,
      leftOut: NONE,
      checkedBy: { first: ['test'], more: 0 },
      machine: { name: 'bob-mac', system: 'macos aarch64', git: 'git version 2.53.0' },
      triedAt: new Date('2026-03-02T09:10:00Z'),
      trials: [{
        number: 1, purpose: 'whole', changes: [0, 1], inUsedTree: false, seconds: 90,
        outcome: { kind: 'failed', step: 'test', how: 'exit status 1', others: 0 },
      }],
      earlierTrials: 0,
      verdict: {
        kind: 'broken', failure: { kind: 'step', step: 'test', hasStarted: true }, alsoFailed: NONE, changes: [0, 1], needed: [0], comesBack: true,
        unproven: NONE, without: { first: [[1]], more: 0 }, stopped: null,
      },
      printed: [{ trial: 1, step: 'test', how: 'exit status 1', tail: '2 tests failed\n', isCut: false, file: '/home/bob/trials/1-test.log' }],
      reproduce: [`git merge --no-edit ${'3'.repeat(40)}`],
      mayGoOn: false,
      hasItems: true,
    },
  });
});

test('the word of a machine and the reason of its refusal are told apart', () => {
  assert.equal(parseCandidateAnswer({ answer: null }), null);
  for (const [said, told] of [
    ['began', { kind: 'began' }],
    ['stops', { kind: 'stops' }],
    ['over', { kind: 'over' }],
    [{ refused: 'runs' }, { kind: 'refused', why: { is: 'runs' } }],
    [{ refused: { not_started: 'No space is left.' } }, { kind: 'refused', why: { is: 'not_started', words: 'No space is left.' } }],
  ]) {
    assert.deepEqual(answered(said), told);
  }
});

test('what this page does not know is no answer, whatever part of one it is', () => {
  for (const unknown of [
    'begins',
    { refused: 'asleep' },
    { here: { ...HERE, kept: [{ ...KEPT, standing: 'doubtful' }] } },
    { here: { ...HERE, processes: [{ ...PROCESS, state: { kind: 'sleeps' } }] } },
    { report: { ...REPORT, verdict: { kind: 'doubtful' } } },
    { report: { ...REPORT, verdict: { ...BROKEN, changes: [0, 2] } } },
  ]) {
    assert.throws(() => answered(unknown), ContractError);
  }
});
