// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseCommandsAnswer } from '../src/machine-commands.js';
import { stands } from './machine-commands-sample.js';

test('the commands of a machine are read part by part, and one that only the file shows is told apart from an empty one', () => {
  assert.deepEqual(parseCommandsAnswer({ commands: { stands: stands({ before_push: 'in_file', made: ['key-1'] }) } }), {
    kind: 'stands',
    standing: {
      parts: {
        prepare: [],
        checks: [{ name: 'unit', text: './check unit' }, { name: 'lint', text: './check lint' }, { name: 'types', text: './check types' }],
        before_push: null,
        clean_up: [],
        commands: [{ name: null, text: './tool list' }, { name: null, text: './tool show' }],
        variables: [{ name: null, text: 'EXAMPLE_HOME' }],
        copy: [],
      },
      digest: 'a'.repeat(64),
      made: ['key-1'],
    },
  });
});

test('each other answer about the commands is told apart', () => {
  const field = (/** @type {object} */ place, /** @type {unknown} */ why) => ({ field: { place, why } });
  for (const [refused, refusal] of /** @type {const} */ ([
    [field({ part: 'checks', row: 1, field: 'command' }, 'empty'), { is: 'field', place: { part: 'checks', row: 1, field: 'command' }, why: 'empty' }],
    [field({ part: 'checks' }, 'none_left'), { is: 'field', place: { part: 'checks', row: null, field: null }, why: 'none_left' }],
    [field({ part: 'copy', row: 0 }, { path: 'gits_own' }), { is: 'field', place: { part: 'copy', row: 0, field: null }, why: 'path_gits_own' }],
    [
      { runs_at_work: { runs: [{ run: 'r-1', why: 'compares' }, { run: 'r-2', why: 'led_by_an_older_yw' }] } },
      { is: 'runs_at_work', runs: [{ run: 'r-1', why: 'compares' }, { run: 'r-2', why: 'led_by_an_older_yw' }] },
    ],
    ['linked', { is: 'linked' }],
    ['not_written', { is: 'not_written' }],
  ])) {
    assert.deepEqual(parseCommandsAnswer({ commands: { refused } }), { kind: 'refused', refusal });
  }
  const changed = parseCommandsAnswer({ commands: { refused: { changed: stands({ copy: { rows: ['local.conf'] } }) } } });
  assert.ok(changed.kind === 'refused' && changed.refusal.is === 'changed');
  assert.deepEqual(changed.refusal.standing.parts.copy, [{ name: null, text: 'local.conf' }]);
  assert.deepEqual(parseCommandsAnswer({ commands: { closed: 'no_file' } }), { kind: 'closed', why: 'no_file' });
  assert.deepEqual(parseCommandsAnswer({ commands: { closed: 'unusable' } }), { kind: 'closed', why: 'unusable' });
  assert.deepEqual(parseCommandsAnswer('not_understood'), { kind: 'closed', why: 'not_understood' });
});

test('an answer about the commands of another shape is refused where it differs', () => {
  const { copy, ...withoutCopy } = stands();
  for (const [answer, path] of /** @type {const} */ ([
    [null, '$'],
    [{ weather: {} }, '$'],
    [{ commands: { closed: 'no_file' }, weather: {} }, '$'],
    [{ commands: { closed: 'asleep' } }, '$.commands.closed'],
    [{ commands: { stands: withoutCopy } }, '$.commands.stands.copy'],
    [{ commands: { stands: stands({ checks: { rows: ['./check unit'] } }) } }, '$.commands.stands.checks.rows[0]'],
    [{ commands: { stands: stands({ commands: { rows: [{ name: 'list', command: './tool list' }] } }) } }, '$.commands.stands.commands.rows[0]'],
    [{ commands: { refused: { field: { place: { part: 'views' }, why: 'empty' } } } }, '$.commands.refused.field.place.part'],
    [{ commands: { refused: { field: { place: { part: 'checks' }, why: 'dull' } } } }, '$.commands.refused.field.why'],
    [{ commands: { refused: { runs_at_work: { runs: [{ run: 'r-1', why: 'tired' }] } } } }, '$.commands.refused.runs_at_work.runs[0].why'],
  ])) {
    assert.throws(() => parseCommandsAnswer(answer), (error) => error instanceof Error && error.message.startsWith(`${path}: `), path);
  }
  assert.deepEqual(copy, { rows: [] });
});
