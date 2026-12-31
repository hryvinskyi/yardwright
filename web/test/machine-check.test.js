// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseCheckAnswer } from '../src/machine-check.js';
import { checkDesk } from '../src/machine-check-desk.js';
import { ContractError } from '../src/shape.js';
import { machine } from './kanban-sample.js';
import { ANOTHER_CODE, CODE, SILENT, playedDesk } from './sealed-desk.js';

const MACHINE = machine();
const LISTENER = MACHINE.listener;

/** @param {readonly unknown[]} parts */
const found = (parts) => ({ check: { parts } });

/** That git is there, as the machine says it. */
const GIT = Object.freeze({ part: 'program', name: 'git', standing: 'fit' });

test('what a machine found is read part by part, with the reason of one that stops a run', () => {
  assert.deepEqual(parseCheckAnswer(found([
    { part: 'sign_in', standing: 'fit' },
    { part: 'hooks', standing: 'amiss' },
    { part: 'settings', standing: 'amiss', why: 'run.toml: unknown field `chekcs`' },
    { part: 'forge_sign_in', standing: 'fit' },
    GIT,
    { part: 'agent', agent: { role: 'implementer' }, program: 'Some Agent', standing: 'fit' },
    { part: 'agent', agent: { role: 'reviewer', profile: 'quick' }, standing: 'amiss', why: 'none is installed' },
    { part: 'checks', count: 3, standing: 'unseen' },
    { part: 'pool', standing: 'fit' },
    { part: 'agents_at_work', standing: 'unseen' },
    { part: 'installed', what: 'Some Agent plugin', standing: 'absent' },
  ])), {
    kind: 'found',
    parts: [
      { part: 'sign_in', standing: 'fit', why: null },
      { part: 'hooks', standing: 'amiss', why: null },
      { part: 'settings', standing: 'amiss', why: 'run.toml: unknown field `chekcs`' },
      { part: 'forge_sign_in', standing: 'fit', why: null },
      { part: 'program', name: 'git', standing: 'fit', why: null },
      { part: 'agent', role: 'implementer', profile: null, program: 'Some Agent', standing: 'fit', why: null },
      { part: 'agent', role: 'reviewer', profile: 'quick', program: null, standing: 'amiss', why: 'none is installed' },
      { part: 'checks', count: 3, standing: 'unseen', why: null },
      { part: 'pool', standing: 'fit', why: null },
      { part: 'agents_at_work', standing: 'unseen', why: null },
      { part: 'installed', what: 'Some Agent plugin', standing: 'absent', why: null },
    ],
  });
  assert.deepEqual(parseCheckAnswer('not_understood'), { kind: 'closed', why: 'not_understood' });
  /** @type {[unknown, string][]} */
  const broken = [
    [found([{ part: 'patience', standing: 'fit' }]), '$.check.parts[0].part'],
    [found([{ ...GIT, standing: 'fine' }]), '$.check.parts[0].standing'],
    [found([{ part: 'agent', agent: { role: 'cook' }, standing: 'fit' }]), '$.check.parts[0].agent.role'],
  ];
  for (const [answer, path] of broken) {
    assert.throws(() => parseCheckAnswer(answer), (error) => error instanceof ContractError && error.message.includes(path), path);
  }
});

test('a machine looks itself over for whoever has its code, and once more without typing it again', async () => {
  const at = playedDesk(checkDesk, [{ sealed: found([{ ...GIT, standing: 'amiss' }]) }, { sealed: found([GIT]) }]);
  await at.one.open(MACHINE);
  assert.deepEqual([at.card(), at.asked], [{ kind: 'closed', why: 'no_code' }, []]);
  await at.enters(ANOTHER_CODE);
  assert.deepEqual([at.card(), at.why(), at.asked], [{ kind: 'closed', why: 'not_opened' }, 'not_opened', []]);
  await at.enters(CODE);
  const [amiss, fit] = /** @type {const} */ (['amiss', 'fit']).map((standing) => ({ kind: 'found', parts: [{ part: 'program', name: 'git', standing, why: null }] }));
  assert.deepEqual(at.card(), amiss);
  await at.one.again(LISTENER);
  assert.deepEqual(at.card(), fit);
  assert.deepEqual(at.asked, [{ about: 'check' }, { about: 'check' }]);
});

test('a machine that says nothing of itself is said to be silent, and asked again when the person wants it', async () => {
  const at = playedDesk(checkDesk, [SILENT, { refused: 'nobody_listens' }, { plain: { closed: 'commands' } }]);
  await at.one.open(MACHINE);
  await at.enters(CODE);
  assert.deepEqual(at.card(), { kind: 'unheard', why: 'silent' });
  await at.one.again(LISTENER);
  assert.deepEqual(at.card(), { kind: 'unheard', why: 'nobody' });
  await at.one.again(LISTENER);
  assert.deepEqual(at.card(), { kind: 'closed', why: 'commands' });
});
