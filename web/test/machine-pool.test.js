// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parsePoolAnswer } from '../src/machine-pool.js';
import { DEFAULTS, fields, stands, standsWithout } from './machine-pool-sample.js';

test('a pool is read field by field: a key that is not there is empty, and one that only the file shows is told apart from it', () => {
  const left = '/home/alice/widgets-worktrees';
  assert.deepEqual(parsePoolAnswer({ pool: { stands: stands({
    says: { fields: fields({ reset: 'in_file' }) }, made: ['change-1'], worktrees: { ready: 2, preparing: true }, left_in: left,
  }) } }), {
    kind: 'stands',
    standing: {
      fields: { count: 3, prepare: './scripts/prepare', reset: null, idle: '', idle_after: '1h', root: '../pool', prefix: '', base: '' },
      defaults: DEFAULTS,
      digest: 'a'.repeat(64),
      made: ['change-1'],
      worktrees: { ready: 2, isPreparing: true },
      leftIn: left,
    },
  });
});

test('a checkout without a pool says what one would be by default, and whether its folder has to be typed', () => {
  assert.deepEqual(parsePoolAnswer({ pool: { stands: standsWithout({ defaults: { ...DEFAULTS, root: null } }) } }), {
    kind: 'stands',
    standing: { fields: null, defaults: { ...DEFAULTS, root: null }, digest: 'a'.repeat(64), made: [], worktrees: null, leftIn: null },
  });
});

test('each other answer about a pool is told apart', () => {
  const held = { name: 'worktree3', field: 'count', holder: 'a session of bob since noon' };
  for (const [refused, refusal] of /** @type {const} */ ([
    [{ field: { field: 'root', why: 'inside_checkout' } }, { is: 'field', field: 'root', why: 'inside_checkout' }],
    [{ held: { worktrees: [held] } }, { is: 'held', worktrees: [held] }],
    [{ runs_at_work: { runs: [{ run: 'r-1', why: 'own_tree' }] } }, { is: 'runs_at_work', runs: [{ run: 'r-1', why: 'own_tree' }] }],
    ['linked', { is: 'linked' }],
    ['not_written', { is: 'not_written' }],
  ])) {
    assert.deepEqual(parsePoolAnswer({ pool: { refused } }), { kind: 'refused', refusal });
  }
  const changed = parsePoolAnswer({ pool: { refused: { changed: standsWithout() } } });
  assert.ok(changed.kind === 'refused' && changed.refusal.is === 'changed' && changed.refusal.standing.fields === null);
  assert.deepEqual(parsePoolAnswer({ pool: { closed: 'unusable' } }), { kind: 'closed', why: 'unusable' });
  assert.deepEqual(parsePoolAnswer('not_understood'), { kind: 'closed', why: 'not_understood' });
});

test('an answer about a pool of another shape is refused where it differs, also one that lacks what may be nothing', () => {
  const { worktrees, ...untold } = stands();
  const { idle, ...withoutIdle } = fields();
  for (const [answer, path] of /** @type {const} */ ([
    [null, '$'],
    [{ commands: { closed: 'unusable' } }, '$'],
    [{ pool: { closed: 'no_file' } }, '$.pool.closed'],
    [{ pool: { stands: untold } }, '$.pool.stands.worktrees'],
    [{ pool: { stands: stands({ says: { fields: withoutIdle } }) } }, '$.pool.stands.says.fields.idle'],
    [{ pool: { stands: stands({ says: { fields: fields({ prepare: null }) } }) } }, '$.pool.stands.says.fields.prepare'],
    [{ pool: { stands: stands({ says: { fields: fields({ root: '../pool' }) } }) } }, '$.pool.stands.says.fields.root'],
    [{ pool: { stands: stands({ defaults: { root: null, prefix: 'worktree', base: 'origin/main' } }) } }, '$.pool.stands.defaults.idle_after'],
    [{ pool: { refused: { field: { field: 'views', why: 'empty' } } } }, '$.pool.refused.field.field'],
    [{ pool: { refused: { field: { field: 'root', why: 'dull' } } } }, '$.pool.refused.field.why'],
    [{ pool: { refused: { held: { worktrees: [{ name: 'worktree3', field: 'reset', holder: 'bob' }] } } } }, '$.pool.refused.held.worktrees[0].field'],
    [{ pool: { refused: { runs_at_work: { runs: [{ run: 'r-1', why: 'tired' }] } } } }, '$.pool.refused.runs_at_work.runs[0].why'],
  ])) {
    assert.throws(() => parsePoolAnswer(answer), (error) => error instanceof Error && error.message.startsWith(`${path}: `), path);
  }
  assert.deepEqual([worktrees, idle], [{ ready: 3, preparing: false }, null]);
});
