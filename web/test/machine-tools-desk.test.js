// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { toolsDesk } from '../src/machine-tools-desk.js';
import { withGiven, withVariable, withVariableWords } from '../src/machine-tools-form.js';
import { machine } from './kanban-sample.js';
import { reviews, stands, variable, works } from './machine-tools-sample.js';
import { CODE, SILENT, playedDesk } from './sealed-desk.js';

const MACHINE = machine();
const LISTENER = MACHINE.listener;
const QUICK = 'quick/implementer';
const LATER = 'b'.repeat(64);

/** What the machine says of what its agents are given. @param {unknown} answer @returns {import('./sealed-desk.js').Turn} */
const says = (answer) => ({ sealed: { tools: answer } });

/** A desk with an open form, in which the profile quick was given a variable. @param {readonly import('./sealed-desk.js').Turn[]} turns what comes after the first read */
async function typedFor(...turns) {
  const at = playedDesk(toolsDesk, [says({ stands: stands() }), ...turns]);
  await at.one.open(MACHINE);
  await at.enters(CODE);
  at.one.type(LISTENER, (typed) => withVariableWords(withVariable(typed, QUICK), QUICK, 'r1', { name: 'LOG_LEVEL', value: 'debug' }));
  return at;
}

const FOR_QUICK = { agent: { profile: 'quick', role: 'implementer' }, environment: [{ was: null, name: 'LOG_LEVEL', value: 'debug' }], servers: null };

test('a change is asked of the file as it is now, once that changed, and made despite the runs the person saw', async () => {
  const runs = [{ run: 'r-1', why: 'holds_variable' }, { run: 'r-2', why: 'led_by_an_older_yw' }];
  const at = await typedFor(
    says({ refused: { changed: stands({ digest: LATER }) } }),
    says({ refused: { runs_at_work: { runs } } }),
    says({ stands: stands() }),
  );
  await at.one.save(LISTENER);
  assert.deepEqual(at.form().unsaved, { is: 'moved' });
  await at.one.save(LISTENER);
  assert.deepEqual(at.form().unsaved, { is: 'runs_at_work', runs });
  await at.one.saveAnyway(LISTENER);
  assert.equal(at.one.isSaved(LISTENER), true);
  const change = { about: 'tools', want: 'change', wanted: { servers: null, agents: [FOR_QUICK] } };
  assert.deepEqual(at.asked, [
    { about: 'tools', want: 'read' },
    { ...change, key: 'key-1', seen: 'a'.repeat(64) },
    { ...change, key: 'key-2', seen: LATER },
    { ...change, key: 'key-3', seen: LATER, despite: ['r-1', 'r-2'] },
  ]);
});

test('what cannot be so is said where it was typed, by the page before it is sent and by the machine after', async () => {
  const at = await typedFor(says({ refused: { field: { place: { part: 'agents', row: 0, field: 'variable', item: 0 }, why: 'reserved' } } }));
  await at.one.save(LISTENER);
  const { unsaved } = at.form();
  assert.equal(unsaved?.is === 'field' && unsaved.place, 'agents.quick/implementer.variables.r1.name');
  at.one.type(LISTENER, (typed) => withVariableWords(typed, QUICK, 'r1', { value: 'a\tb' }));
  await at.one.save(LISTENER);
  const { unsaved: stopped } = at.form();
  assert.equal(stopped?.is === 'field' && stopped.place, 'agents.quick/implementer.variables.r1.value');
  assert.equal(at.asked.length, 2);
});

test('a change of which nothing was heard is not told as saved where its profile is gone', async () => {
  const usual = [works(null, [variable('LOG_LEVEL', 'debug')], ['tracker']), reviews(null, [])];
  const at = await typedFor(SILENT, says({ stands: stands({ digest: LATER, agents: usual }) }));
  at.one.type(LISTENER, (typed) => withGiven(typed, QUICK, 'r1', true));
  await at.one.save(LISTENER);
  assert.deepEqual([at.one.isSaved(LISTENER), at.form().unsaved], [false, { is: 'rest_in_file' }]);
});
