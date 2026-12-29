// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseSetupAnswer } from '../src/machine-setup.js';
import { NOTHING_MORE, agent, parsed, stands } from './machine-setup-sample.js';

test('what a machine tells of how its runs work is read, and what of it can be chosen', () => {
  const read = parsed({ stands: stands() });
  const none = { program: '', model: '', effort: '', ...NOTHING_MORE };
  assert.deepEqual(read, {
    kind: 'stands',
    standing: {
      setup: {
        implementer: { ...none, program: 'alpha', model: 'alpha-large', effort: 'high' },
        reviewer: none,
        profiles: [
          { name: 'careful', implementer: null, reviewer: { ...none, program: 'beta', effort: 'high', isTimed: true } },
          { name: 'other', implementer: { ...none, program: '?', model: 'gamma-1' }, reviewer: null },
        ],
        pipeline: 'feature',
        base: { kind: 'branch', remote: 'origin', branch: 'main' },
        prefix: '',
        describes: true,
        drafts: false,
        template: 'none',
        own: '',
      },
      digest: 'a'.repeat(64),
      programs: [
        { id: 'alpha', name: 'Alpha', efforts: ['low', 'high', 'most'], models: ['example-model', 'example-quick'], isExplicit: false },
        { id: 'beta', name: 'Beta', efforts: ['low', 'high'], models: [], isExplicit: false },
        { id: 'delta', name: 'Delta', efforts: ['low'], models: [], isExplicit: true },
      ],
      pipelines: [{ name: 'feature', title: 'Feature' }, { name: 'quick', title: 'No review' }],
      described: ['r-0123456789ab'],
      made: [],
    },
  });
});

test('an agent has variables and tool servers where the machine says so, and an older yw says it of none', () => {
  const read = parsed({ stands: stands({ implementer: agent({ has_variables: true }), reviewer: agent({ has_tool_servers: true }), profiles: { careful: { implementer: agent(), reviewer: null } } }) });
  assert.ok(read.kind === 'stands');
  const { implementer, reviewer, profiles } = read.standing.setup;
  assert.deepEqual([implementer, reviewer, profiles[0]?.implementer].map((one) => [one?.hasVariables, one?.hasServers]), [[true, false], [false, true], [false, false]]);
});

test('each other answer of a machine is told apart, and none while there is none', () => {
  assert.equal(parseSetupAnswer({ answer: null }), null);
  for (const [answer, read] of /** @type {const} */ ([
    [{ closed: 'no_file' }, { kind: 'closed', why: 'no_file' }],
    [{ closed: 'unusable' }, { kind: 'closed', why: 'unusable' }],
    [{ refused: { field: { field: 'base', why: 'It is none.' } } }, { kind: 'refused', refusal: { is: 'field', field: 'base', why: 'It is none.' } }],
    [
      { refused: { runs_at_work: { runs: ['r-1'], why: 'led_by_an_older_yw' } } },
      { kind: 'refused', refusal: { is: 'runs_at_work', runs: ['r-1'], why: 'led_by_an_older_yw' } },
    ],
    [{ refused: 'linked' }, { kind: 'refused', refusal: { is: 'linked' } }],
    [{ refused: 'not_written' }, { kind: 'refused', refusal: { is: 'not_written' } }],
  ])) {
    assert.deepEqual(parsed(answer), read);
  }
  const changed = parsed({ refused: { changed: stands({ base: { local: 'next' } }) } });
  assert.ok(changed.kind === 'refused' && changed.refusal.is === 'changed');
  assert.deepEqual(changed.refusal.standing.setup.base, { kind: 'branch', remote: null, branch: 'next' });
});

test('what only the file can change is told apart from what is not set', () => {
  const look = { describe: true, draft: true, template: 'own' };
  const read = (/** @type {object} */ over) => {
    const answer = parsed({ stands: stands(over) });
    return answer.kind === 'stands' ? answer.standing.setup : null;
  };
  assert.deepEqual(read({ base: 'in_file' })?.base, { kind: 'in-file' });
  assert.equal(read({ pull_request: { ...look, own_template: 'in_file' } })?.own, null);
  assert.equal(read({ pull_request: { ...look, own_template: { text: '## What\n' } } })?.own, '## What\n');
  assert.equal(read({ pipeline: null })?.pipeline, null);
});

test('an answer of another shape is refused where it differs', () => {
  for (const [answer, path] of /** @type {const} */ ([
    [{ moved: {} }, '$.answer'],
    [{ closed: 'asleep' }, '$.answer.closed'],
    [{ closed: 'no_file', stands: stands() }, '$.answer'],
    [{ stands: stands({ reviewer: agent({ program: 'some' }) }) }, '$.answer.stands.setup.reviewer.program'],
    [{ stands: stands({ profiles: { careful: { implementer: {}, reviewer: null } } }) }, '$.answer.stands.setup.profiles.careful.implementer.program'],
    [{ stands: stands({}, { programs: [{ id: 'alpha' }] }) }, '$.answer.stands.programs[0].name'],
    [{ refused: { runs_at_work: { runs: ['r-1'], why: 'tired' } } }, '$.answer.refused.runs_at_work.why'],
  ])) {
    assert.throws(() => parseSetupAnswer({ answer }), (error) => error instanceof Error && error.message.startsWith(`${path}: `), path);
  }
});
