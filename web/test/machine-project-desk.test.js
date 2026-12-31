// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { projectDesk } from '../src/machine-project-desk.js';
import { withTick } from '../src/machine-project-form.js';
import { savedSaid } from '../src/machine-project-words.js';
import { machine } from './kanban-sample.js';
import { open, proposed, stands, there } from './machine-project-sample.js';
import { CODE, playedDesk } from './sealed-desk.js';

const MACHINE = machine();
const LISTENER = MACHINE.listener;
const LATER = 'b'.repeat(64);

/** What the machine says of its project. @param {unknown} answer @returns {import('./sealed-desk.js').Turn} */
const says = (answer) => ({ sealed: { project: answer } });

/** A desk with an open form. @param {object} over @param {readonly import('./sealed-desk.js').Turn[]} turns what comes after the look */
async function opened(over, ...turns) {
  const at = playedDesk(projectDesk, [says({ stands: stands(over) }), ...turns]);
  await at.one.open(MACHINE);
  await at.enters(CODE);
  assert.equal(at.card()?.kind, 'form');
  return at;
}

test('saving names what the person was shown and what they take, and the form is gone once it is written', async () => {
  const at = await opened({}, says({ stands: stands({ has_settings: true }) }));
  at.one.type(LISTENER, (typed) => withTick(typed, 'check:.:npm:lint', false));
  await at.one.save(LISTENER);
  assert.deepEqual(at.asked, [{ about: 'project', want: 'read' }, {
    about: 'project', want: 'change', key: 'key-1', seen: 'a'.repeat(64), wanted: { proposals: { 'check:.:npm:test': 'take', 'check:.:npm:lint': 'leave' }, checks: [] },
  }]);
  assert.deepEqual([at.card(), at.one.isSaved(LISTENER)], [undefined, true]);
});

test('why a machine shows nothing of its project is told, also by one whose yw does not know the question', async () => {
  for (const [answer, why] of /** @type {const} */ ([
    [says({ closed: 'no_look' }), 'no_look'],
    [says({ closed: 'unusable' }), 'unusable'],
    [says({ closed: 'answers_unread' }), 'answers_unread'],
    [says({ closed: 'too_long' }), 'too_long'],
    [{ sealed: 'not_understood' }, 'not_understood'],
  ])) {
    const at = playedDesk(projectDesk, [answer]);
    await at.one.open(MACHINE);
    await at.enters(CODE);
    assert.deepEqual(at.card(), { kind: 'closed', why });
  }
});

test('a choice that cannot be is said where it stands, and what is in the way of all of it as a whole', async () => {
  const place = { part: 'checks', row: 0, field: 'command' };
  for (const [refused, unsaved] of /** @type {const} */ ([
    [{ choice: 'no_check' }, { is: 'field', place: 'checks', why: 'A run needs one check at least.' }],
    [{ choice: { row: { name: 'test', place, why: 'character' } } }, { is: 'field', place: 'checks.p0.text', why: 'Besides new lines, a command has no control characters, such as a tab.' }],
    [{ by_hand: { rows: '[[run.checks]]\n' } }, { is: 'by_hand', rows: '[[run.checks]]\n' }],
    [{ runs_at_work: { runs: [{ run: 'r-0123456789ab', why: 'compares' }] } }, { is: 'runs_at_work', runs: [{ run: 'r-0123456789ab', why: 'compares' }] }],
    ['linked', { is: 'linked' }],
  ])) {
    const at = await opened({}, says({ refused }));
    await at.one.save(LISTENER);
    assert.deepEqual(at.form().unsaved, unsaved);
  }
});

test('one that is taken before the person says which command it is asks for that, and the machine is not asked', async () => {
  const at = await opened({ proposals: [open('test', ['npm test', 'pnpm test'])] });
  at.one.type(LISTENER, (typed) => withTick(typed, 'check:.:npm:test', true));
  await at.one.save(LISTENER);
  assert.deepEqual([at.form().unsaved, at.asked.length], [{ is: 'field', place: 'checks.p0.text', why: 'Pick one of the commands, or write one.' }, 1]);
});

test('a project that changed meanwhile is shown as it stands, and is told as saved at once only when all came as it was chosen', async () => {
  const both = { has_settings: true, digest: LATER };
  for (const [what, lint, proposals, is] of /** @type {const} */ ([
    ['something is left to save', true, [there('test', 'npm test'), proposed('lint', 'npm run lint', { is_marked: false })], 'moved'],
    ['nothing is left, and one was not taken', true, [there('test', 'npm test')], 'rest_in_file'],
    ['somebody took the same', true, [there('test', 'npm test'), there('lint', 'npm run lint')], undefined],
    ['somebody took what the person left', false, [there('test', 'npm test'), there('lint', 'npm run lint')], 'rest_in_file'],
  ])) {
    const at = await opened({}, says({ refused: { changed: stands({ ...both, proposals }) } }));
    at.one.type(LISTENER, (typed) => withTick(typed, 'check:.:npm:lint', lint));
    await at.one.save(LISTENER);
    const card = at.card();
    assert.equal(card?.kind === 'form' ? card.unsaved?.is : undefined, is, what);
    assert.equal(at.one.isSaved(LISTENER), is === undefined, what);
  }
});

test('what somebody else wrote meanwhile is not told as first settings that lack the branch', async () => {
  const at = await opened({ base: { unsaid: { why: { unknown: 'upstream' }, begins: null } } }, says({ refused: {
    changed: stands({ has_settings: true, base: null, digest: LATER, proposals: [there('test', 'npm test'), there('lint', 'npm run lint')] }),
  } }));
  const lacked = savedSaid(at.form().form.standing).write;
  await at.one.save(LISTENER);
  const saved = at.one.savedForm(LISTENER);
  assert.ok(saved);
  assert.deepEqual([lacked, savedSaid(saved.standing).write], ['base = "upstream/<branch>"', null]);
});
