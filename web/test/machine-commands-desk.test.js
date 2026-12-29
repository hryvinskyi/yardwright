// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { commandsDesk } from '../src/machine-commands-desk.js';
import { withMoved, withRow, withWords } from '../src/machine-commands-form.js';
import { machine } from './kanban-sample.js';
import { named, stands } from './machine-commands-sample.js';
import { ANOTHER_CODE, CODE, SILENT, playedDesk } from './sealed-desk.js';

/** @typedef {import('../src/machine-commands-form.js').TypedParts} TypedParts */

const MACHINE = machine();
const LISTENER = MACHINE.listener;

/** What the machine says of its commands. @param {unknown} answer @returns {import('./sealed-desk.js').Turn} */
const says = (answer) => ({ sealed: { commands: answer } });

/** The desk of the commands, whose asks come to these. @param {readonly import('./sealed-desk.js').Turn[]} turns */
const desk = (...turns) => playedDesk(commandsDesk, turns);

/** A desk with an open form. @param {readonly import('./sealed-desk.js').Turn[]} turns what comes after the first read */
async function open(...turns) {
  const at = desk(says({ stands: stands() }), ...turns);
  await at.one.open(MACHINE);
  await at.enters(CODE);
  assert.equal(at.card()?.kind, 'form');
  return at;
}

/** Has the person put the first check after the second. @param {ReturnType<typeof desk>} at */
const moves = ({ one }) => one.type(LISTENER, (typed) => withMoved(typed, 'checks', 'r1', 1));

const MOVED = [{ was: 1, ...named('lint', './check lint') }, { was: 0, ...named('unit', './check unit') }, { was: 2, ...named('types', './check types') }];
const NOW = { rows: [named('lint', './check lint'), named('unit', './check unit'), named('types', './check types')] };
const LATER = 'b'.repeat(64);

test('only the code of the terminal opens the commands, and it is asked for once while it opens them', async () => {
  const at = desk(says({ stands: stands() }), says({ stands: stands() }));
  await at.one.open(MACHINE);
  assert.deepEqual([at.card(), at.why()], [{ kind: 'closed', why: 'no_code' }, undefined]);

  await at.enters('ABCD-EFGH-JKLM-NPQ0');
  assert.deepEqual([at.card(), at.why()], [{ kind: 'closed', why: 'no_code' }, 'no_code'], 'what is no code is not sent');
  await at.enters(ANOTHER_CODE);
  assert.deepEqual([at.card(), at.why(), at.one.code(LISTENER).typed], [{ kind: 'closed', why: 'not_opened' }, 'not_opened', ANOTHER_CODE]);
  assert.deepEqual(at.asked, []);

  await at.enters(`\n${CODE.toLowerCase()}\u00a0`);
  assert.equal(at.form().form.typed.checks?.length, 3);
  assert.deepEqual(at.asked, [{ about: 'commands', want: 'read' }]);

  at.one.close(LISTENER);
  await at.one.open(MACHINE);
  assert.equal(at.card()?.kind, 'form', 'the code is kept for this machine');

  at.there.code = ANOTHER_CODE;
  at.one.close(LISTENER);
  await at.one.open(MACHINE);
  assert.deepEqual([at.card(), at.why(), at.one.code(LISTENER).typed], [{ kind: 'closed', why: 'not_opened' }, 'restarted', '']);
});

test('a code that opened nothing is forgotten with the form', async () => {
  const at = desk();
  await at.one.open(MACHINE);
  await at.enters(ANOTHER_CODE);
  at.one.close(LISTENER);
  await at.one.open(MACHINE);
  assert.deepEqual([at.one.code(LISTENER), at.card()], [{ typed: '', refused: null }, { kind: 'closed', why: 'no_code' }]);
});

test('where the browser seals nothing, that is said in place of the code', async () => {
  const one = commandsDesk({
    send: async () => assert.fail('nothing is asked'),
    sealed: async () => assert.fail('nothing is read'),
    sealing: null,
    timer: { set: () => 0, clear: () => {} },
    newKey: () => 'key-1',
    onChange: () => {},
    onSaved: () => {},
    onSignedOut: () => {},
  });
  await one.open(MACHINE);
  assert.deepEqual(one.opened()[0]?.card, { kind: 'closed', why: 'insecure' });
});

test('why a machine shows no commands is said, and nothing but its sealed words and two plain ones is believed', async () => {
  for (const [what, turn, card] of /** @type {const} */ ([
    ['it takes no commands from the browser', { plain: { closed: 'commands' } }, { kind: 'closed', why: 'commands' }],
    ['it has no settings', says({ closed: 'no_file' }), { kind: 'closed', why: 'no_file' }],
    ['it is too old for this', { sealed: 'not_understood' }, { kind: 'closed', why: 'not_understood' }],
    ['it says what this page does not know', { sealed: { weather: {} } }, { kind: 'closed', why: 'unread' }],
    ['commands that nobody sealed', { plain: { stands: stands() } }, { kind: 'unheard', why: 'failed' }],
    ['a sealed text that does not open', { plain: { sealed: 'Zm9vYmFy' } }, { kind: 'unheard', why: 'failed' }],
    ['no answer in time', SILENT, { kind: 'unheard', why: 'silent' }],
    ['nobody listens', { refused: 'nobody_listens' }, { kind: 'unheard', why: 'nobody' }],
  ])) {
    const at = desk(turn, says({ stands: stands() }));
    await at.one.open(MACHINE);
    await at.enters(CODE);
    assert.deepEqual(at.card(), card, what);
    await at.one.again(LISTENER);
    assert.equal(at.form().unsaved, null, what);
  }
});

test('a change names what the person saw and what they changed, and the form is gone once it is made', async () => {
  const at = await open(says({ stands: stands({ checks: NOW }) }));
  moves(at);
  await at.one.save(LISTENER);
  assert.deepEqual(at.asked[1], { about: 'commands', want: 'change', key: 'key-1', seen: 'a'.repeat(64), wanted: { checks: MOVED } });
  assert.deepEqual([at.card(), at.one.isSaved(LISTENER), at.seen.saved], [undefined, true, 1]);
});

test('what cannot be so is said at its field, by the page before it is sent and by the machine after', async () => {
  const at = await open(says({ refused: { field: { place: { part: 'copy', row: 0 }, why: { path: 'gits_own' } } } }));
  at.one.type(LISTENER, (typed) => withRow(typed, 'copy'));
  await at.one.save(LISTENER);
  const place = 'copy.r1.text';
  assert.ok(at.form().unsaved?.is === 'field' && at.asked.length === 1);
  at.one.type(LISTENER, (typed) => withWords(typed, 'copy', 'r1', { text: '.git/config' }));
  await at.one.save(LISTENER);
  const { unsaved, form } = at.form();
  assert.deepEqual([at.asked.length, unsaved?.is === 'field' && unsaved.place, form.typed.copy?.[0]?.text], [2, place, '.git/config']);
});

test('runs in the way are named, and the change is made despite those the person saw', async () => {
  const [one, other] = [{ run: 'r-1', why: 'compares' }, { run: 'r-2', why: 'led_by_an_older_yw' }];
  const refuses = (/** @type {object[]} */ ...runs) => says({ refused: { runs_at_work: { runs } } });
  const at = await open(refuses(one), refuses(one, other), refuses(other), says({ stands: stands({ checks: NOW }) }));
  moves(at);
  await at.one.save(LISTENER);
  assert.deepEqual(at.form().unsaved, { is: 'runs_at_work', runs: [one] });
  await at.one.saveAnyway(LISTENER);
  assert.deepEqual(at.form().unsaved, { is: 'runs_at_work', runs: [one, other] });

  at.one.type(LISTENER, (typed) => withMoved(typed, 'commands', 'r1', 1));
  assert.equal(at.form().unsaved, null, 'the person agreed to nothing of what they typed since');
  await at.one.save(LISTENER);
  await at.one.saveAnyway(LISTENER);
  assert.deepEqual(at.asked.slice(1).map(({ key, despite }) => [key, despite]), [
    ['key-1', undefined], ['key-2', ['r-1']], ['key-3', undefined], ['key-4', ['r-2']],
  ]);
  assert.equal(at.one.isSaved(LISTENER), true);
});

test('after a change of which nothing was heard the machine is asked how it stands, and its key tells', async () => {
  for (const [what, then, came] of /** @type {const} */ ([
    ['it was made, and the file changed on', stands({ digest: LATER, made: ['key-1'], checks: { rows: [] } }), 'saved'],
    ['the file is as it was', stands(), 'lost'],
    ['the machine forgot what it made, and the file says what was wanted', stands({ digest: LATER, checks: NOW }), 'saved'],
    ['somebody else changed the file', stands({ digest: LATER, copy: { rows: ['local.conf'] } }), 'moved'],
    ['only the file changes it by now', stands({ digest: LATER, checks: 'in_file' }), 'rest_in_file'],
  ])) {
    const at = await open(SILENT, says({ stands: then }));
    moves(at);
    await at.one.save(LISTENER);
    assert.equal(at.one.isSaved(LISTENER) ? 'saved' : at.form().unsaved?.is, came, what);
  }
});

test('while it is not known whether a change was made, what was typed stands and the machine is asked again', async () => {
  const at = await open(SILENT, SILENT, says({ stands: stands({ digest: LATER, made: ['key-1'] }) }));
  moves(at);
  await at.one.save(LISTENER);
  assert.deepEqual(at.form().unsaved, { is: 'unknown', key: 'key-1', why: 'silent' });
  at.one.type(LISTENER, (typed) => withRow(typed, 'copy'));
  assert.equal(at.form().form.typed.copy?.length, 0);
  await at.one.save(LISTENER);
  assert.equal(at.one.isSaved(LISTENER), true);
  const look = { about: 'commands', want: 'read', gives_up: 'key-1' };
  assert.deepEqual(at.asked.slice(2), [look, look], 'each look tells the machine which change it is not to make any more');
});

test('a listener that was started again asks for its new code, and what was typed stays', async () => {
  const at = await open(says({ stands: stands() }));
  moves(at);
  at.there.code = ANOTHER_CODE;
  await at.one.save(LISTENER);
  assert.deepEqual([at.form().unsaved, at.why()], [{ is: 'unknown', key: 'key-1', why: 'not_opened' }, 'restarted']);
  await at.one.save(LISTENER);
  assert.deepEqual([at.asked.length, at.why()], [1, 'no_code']);
  at.one.typeCode(LISTENER, ANOTHER_CODE);
  await at.one.save(LISTENER);
  const { form, unsaved } = at.form();
  assert.deepEqual([unsaved, form.typed.checks?.map(({ name }) => name)], [{ is: 'lost' }, ['lint', 'unit', 'types']]);
});

test('an unsealed word that no commands are taken does not tell whether a change was made, and the machine is asked again', async () => {
  const none = { plain: { closed: 'commands' } };
  const at = await open(none, none, says({ stands: stands({ digest: LATER, made: ['key-1'] }) }));
  moves(at);
  for (const what of ['after the change', 'after a look']) {
    await at.one.save(LISTENER);
    const { form, unsaved } = at.form();
    assert.deepEqual([unsaved, form.typed.checks?.[0]?.name], [{ is: 'unknown', key: 'key-1', why: 'commands' }, 'lint'], what);
  }
  await at.one.save(LISTENER);
  assert.equal(at.one.isSaved(LISTENER), true);
});
