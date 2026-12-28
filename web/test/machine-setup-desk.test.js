// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { setupDesk } from '../src/machine-setup-desk.js';
import { typedWith, withCopyOf, withNewProfile, withProfile } from '../src/machine-setup-form.js';
import { machine } from './kanban-sample.js';
import { LISTENER, parsed, setup, standing, stands } from './machine-setup-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} Made */
/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<import('../src/machine-setup.js').SetupAnswer | null>} Read */
/** @typedef {{ made?: Made, read?: Read }} Turn */

const MACHINE = machine({ listener: LISTENER });

/** An ask the machine answers so. @param {unknown} answer @returns {Turn} */
const answers = (answer) => ({ read: { kind: 'ok', value: parsed(answer) } });

/** An ask nobody answers in time. @type {Turn} */
const SILENT = { read: { kind: 'missing' } };

/** An ask the server passes on to nobody. @param {string} code @param {Readonly<Record<string, unknown>>} [details] @returns {Turn} */
const refused = (code, details = {}) => ({ made: { kind: 'refused', code, message: 'It cannot be.', details } });

/** A desk whose asks come to these, one after the other. @param {readonly Turn[]} turns */
function desk(...turns) {
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const asked = [];
  const seen = { saved: 0, signedOut: 0 };
  const one = setupDesk({
    send: async (change) => {
      asked.push(change);
      return turns[asked.length - 1]?.made ?? { kind: 'ok', body: { ask: asked.length } };
    },
    setup: async (_listener, ask) => turns[ask - 1]?.read ?? { kind: 'failed' },
    timer: { set: (run) => queueMicrotask(run), clear: () => {} },
    onChange: () => {},
    onSaved: () => {
      seen.saved += 1;
    },
    onSignedOut: () => {
      seen.signedOut += 1;
    },
  });
  /** What the card of the machine is at. */
  const card = () => one.opened()[0]?.card;
  const form = () => {
    const at = card();
    assert.ok(at?.kind === 'form', 'its form is open');
    return at;
  };
  return { one, asked, seen, card, form };
}

/** Has the person type another base. @param {ReturnType<typeof desk>} at */
const types = ({ one }) => one.type(LISTENER, (typed) => typedWith(typed, { base: 'next' }));

test('a form opens with what the machine says, and is gone once it is saved', async () => {
  const at = desk(answers({ stands: stands() }), answers({ stands: stands({ base: { remote: { remote: 'origin', branch: 'next' } } }) }));
  const opening = at.one.open(MACHINE);
  assert.deepEqual(at.card(), { kind: 'reading' });
  await opening;
  types(at);
  const saving = at.one.save(LISTENER);
  assert.equal(at.form().busy, 'saving');
  at.one.type(LISTENER, (typed) => typedWith(typed, { base: 'late' }));
  assert.equal(at.form().form.typed.base, 'next', 'nothing is typed into a form that is on its way');
  await saving;
  assert.deepEqual([at.card(), at.one.isSaved(LISTENER), at.seen.saved], [undefined, true, 1]);
  const path = `/run-listeners/${LISTENER}/asks`;
  assert.deepEqual(at.asked.map(({ method, path: to }) => [method, to]), [['POST', path], ['POST', path]]);
  const { want, seen, wanted } = /** @type {any} */ (at.asked[1]?.body);
  assert.deepEqual([want, seen, wanted.base], ['change', 'a'.repeat(64), 'next']);
});

test('a form nothing was typed into asks for nothing', async () => {
  const at = desk(answers({ stands: stands() }));
  await at.one.open(MACHINE);
  await at.one.save(LISTENER);
  assert.deepEqual([at.asked.length, at.card(), at.one.isSaved(LISTENER)], [1, undefined, false]);
});

test('why a machine tells nothing is said, and it can be asked again', async () => {
  for (const [turn, kind, why] of /** @type {const} */ ([
    [refused('nobody_listens'), 'unheard', 'nobody'],
    [refused('run_setup_unsupported'), 'unheard', 'old'],
    [refused('something_new'), 'unheard', 'failed'],
    [{ made: { kind: 'unknown' } }, 'unheard', 'failed'],
    [SILENT, 'unheard', 'silent'],
    [answers({ closed: 'no_file' }), 'closed', 'no_file'],
  ])) {
    const at = desk(turn, answers({ stands: stands() }));
    await at.one.open(MACHINE);
    assert.deepEqual(at.card(), { kind, why });
    await at.one.again(LISTENER);
    assert.equal(at.form().unsaved, null);
  }
});

test('what the machine or the server refuses leaves what was typed, with the reason at its field', async () => {
  for (const [turn, unsaved] of /** @type {const} */ ([
    [answers({ refused: { field: { field: 'base', why: 'None.' } } }), { is: 'field', place: 'base', why: 'None.' }],
    [refused('invalid_request', { field: 'wanted.profiles.1.name', why: 'Too long.' }), { is: 'field', place: 'p2.name', why: 'Too long.' }],
    [answers({ refused: { runs_at_work: { runs: ['r-1'], why: 'described' } } }), { is: 'runs_at_work', runs: ['r-1'], why: 'described' }],
    [answers({ refused: 'linked' }), { is: 'linked' }],
    [answers({ closed: 'unusable' }), { is: 'closed', why: 'unusable' }],
    [refused('nobody_listens'), { is: 'unheard', why: 'nobody' }],
    [refused('project_moved'), { is: 'said', why: 'It cannot be.' }],
  ])) {
    const at = desk(answers({ stands: stands() }), turn);
    await at.one.open(MACHINE);
    types(at);
    await at.one.save(LISTENER);
    const { form, busy, unsaved: said } = at.form();
    assert.deepEqual([said, busy, form.typed.base], [unsaved, null, 'next']);
  }
});

test('when the file changed meanwhile, the form goes on from what it says now', async () => {
  const now = { base: { remote: { remote: 'origin', branch: 'release' } }, branch_prefix: 'agents' };
  const at = desk(
    answers({ stands: stands() }),
    answers({ refused: { changed: stands(now, { digest: 'b'.repeat(64) }) } }),
    answers({ stands: stands({ ...now, base: { remote: { remote: 'origin', branch: 'next' } } }) }),
  );
  await at.one.open(MACHINE);
  types(at);
  await at.one.save(LISTENER);
  const { form, unsaved } = at.form();
  assert.deepEqual([unsaved, form.hasMoved, form.typed.base, form.typed.prefix], [{ is: 'moved' }, true, 'next', 'agents']);
  await at.one.save(LISTENER);
  const { seen, wanted } = /** @type {any} */ (at.asked[2]?.body);
  assert.deepEqual([seen, wanted.base, wanted.branch_prefix, at.one.isSaved(LISTENER)], ['b'.repeat(64), 'next', 'agents', true]);
});

test('after a change nobody answered the file is read again, and what it says is told', async () => {
  const typed = { base: { remote: { remote: 'origin', branch: 'next' } } };
  const other = { base: { local: 'late' } };
  for (const [silence, then, came] of /** @type {const} */ ([
    [SILENT, answers({ stands: stands(typed, { digest: 'b'.repeat(64) }) }), 'saved'],
    [{ made: { kind: 'unknown' } }, answers({ stands: stands() }), 'lost'],
    [SILENT, answers({ stands: stands(other, { digest: 'c'.repeat(64) }) }), 'moved'],
    [SILENT, SILENT, 'unknown'],
    [SILENT, refused('nobody_listens'), 'unknown'],
    [SILENT, answers({ closed: 'unusable' }), 'unknown'],
  ])) {
    const at = desk(answers({ stands: stands() }), silence, then);
    await at.one.open(MACHINE);
    types(at);
    await at.one.save(LISTENER);
    assert.deepEqual(at.asked.map(({ body }) => /** @type {any} */ (body).want), ['read', 'change', 'read']);
    if (came === 'saved') {
      assert.equal(at.one.isSaved(LISTENER), true);
    } else {
      assert.deepEqual([at.form().unsaved?.is, at.form().form.typed.base], [came, 'next']);
    }
  }
});

test('while nobody knows whether a form was saved, nothing is typed into it, and it is looked after again', async () => {
  const typed = { base: { remote: { remote: 'origin', branch: 'next' } } };
  const at = desk(answers({ stands: stands() }), SILENT, SILENT, answers({ stands: stands(typed, { digest: 'b'.repeat(64) }) }));
  await at.one.open(MACHINE);
  types(at);
  await at.one.save(LISTENER);
  at.one.type(LISTENER, (all) => typedWith(all, { base: 'late' }));
  assert.equal(at.form().form.typed.base, 'next');
  await at.one.save(LISTENER);
  assert.deepEqual(at.asked.map(({ body }) => /** @type {any} */ (body).want), ['read', 'change', 'read', 'read']);
  assert.equal(at.one.isSaved(LISTENER), true);
});

test('profiles that changed places are neither told to be saved nor changed back where the file does not show it', async () => {
  const { careful, other } = setup().profiles;
  const next = { base: { remote: { remote: 'origin', branch: 'next' } } };
  const later = { digest: 'b'.repeat(64) };
  const alike = { careful, slow: careful };
  const unlike = { careful, slow: other };
  const swapped = { careful: other, slow: careful };
  const swap = [['slow', 'careful'], ['careful', 'slow']];
  const own = [['careful', 'careful'], ['slow', 'slow']];
  const refusedFor = (/** @type {object} */ now) => [answers({ refused: { changed: stands(now, later) } })];
  const silentThen = (/** @type {object} */ now) => [SILENT, answers({ stands: stands(now, later) })];
  /** The names in the form, each with the one it is made of. @param {ReturnType<typeof desk>} at */
  const names = (at) => at.form().form.typed.profiles.map(({ name, was }) => [name, was]);

  for (const [before, turns, came, asked] of /** @type {const} */ ([
    // The words are the same in either place.
    [alike, silentThen({ profiles: alike }), 'untold', own],
    [alike, refusedFor({ profiles: alike }), 'untold', own],
    [alike, silentThen({ profiles: alike, ...next }), 'untold', own],
    // Here they tell that the change was made, whatever else is another since,
    [unlike, silentThen({ profiles: swapped }), 'saved', null],
    [unlike, refusedFor({ profiles: swapped }), 'saved', null],
    [unlike, refusedFor({ profiles: swapped, ...next }), 'moved', [['slow', 'slow'], ['careful', 'careful']]],
    // that it was not,
    [unlike, silentThen({ profiles: unlike, ...next }), 'moved', swap],
    // or nothing, once somebody changed the profiles too: a machine whose answer was lost made the change
    // before it was asked again.
    [unlike, silentThen({ profiles: { careful, slow: careful } }), 'untold', own],
    [unlike, refusedFor({ profiles: { careful, slow: careful } }), 'untold', own],
  ])) {
    const at = desk(answers({ stands: stands({ profiles: before }) }), ...turns);
    await at.one.open(MACHINE);
    at.one.type(LISTENER, (typed) => withProfile(withProfile(typed, 'p1', { name: 'slow' }), 'p2', { name: 'careful' }));
    await at.one.save(LISTENER);
    const said = at.one.isSaved(LISTENER) ? ['saved', null] : [at.form().unsaved?.is, names(at)];
    assert.deepEqual(said, [came, asked]);
  }
});

test('the names in the file tell whether profiles were made, whoever changed one of them meanwhile', async () => {
  const { careful, other } = setup().profiles;
  const later = { digest: 'b'.repeat(64) };
  /** @typedef {import('../src/machine-setup-form.js').Typed} Typed */
  const added = (/** @type {Typed} */ typed) => withProfile(withNewProfile(typed), 'p3', { name: 'night' });
  const copied = (/** @type {Typed} */ typed) => withProfile(withCopyOf(typed, 'p1'), 'p3', { name: 'night' });
  const passedOn = (/** @type {Typed} */ typed) => withProfile(withProfile(typed, 'p1', { name: 'slow' }), 'p2', { name: 'last' });

  for (const [change, profiles, asked] of /** @type {const} */ ([
    [added, { careful: other, slow: other }, [['careful', 'careful'], ['slow', 'slow'], ['night', null]]],
    [copied, { careful: other, slow: other }, [['careful', 'careful'], ['night', 'careful'], ['slow', 'slow']]],
    [passedOn, { careful, slow: careful }, [['slow', 'careful'], ['last', 'slow']]],
    [passedOn, { slow: careful, last: careful }, [['slow', 'slow'], ['last', null], ['last', 'last']]],
    [passedOn, { slow: other, last: other }, [['slow', 'slow'], ['last', 'last']]],
    // Somebody has made one of the names as well: what was typed cannot be told from it.
    [passedOn, { careful, slow: other, last: careful }, [['careful', 'careful'], ['last', 'last'], ['slow', 'slow']]],
  ])) {
    const at = desk(answers({ stands: stands({ profiles: { careful, slow: other } }) }), SILENT, answers({ stands: stands({ profiles }, later) }));
    await at.one.open(MACHINE);
    at.one.type(LISTENER, change);
    await at.one.save(LISTENER);
    assert.deepEqual(at.form().form.typed.profiles.map(({ name, was }) => [name, was]), asked);
  }
});

test('an agent whose program is not known is not sent to be changed', async () => {
  const at = desk(answers({ stands: stands({ implementer: setup().profiles.other.implementer }) }));
  await at.one.open(MACHINE);
  at.one.type(LISTENER, (typed) => typedWith(typed, { implementer: { ...typed.implementer, effort: 'low' } }));
  await at.one.save(LISTENER);
  const { unsaved } = at.form();
  assert.ok(unsaved?.is === 'field' && unsaved.place === 'implementer.program');
  assert.equal(at.asked.length, 1);
});

test('a form that was closed hears nothing more, and one opened again is read anew', async () => {
  const at = desk(answers({ stands: stands() }), answers({ stands: stands({ base: { local: 'next' } }) }));
  const first = at.one.open(MACHINE);
  at.one.close(LISTENER);
  await at.one.open(MACHINE);
  await first;
  assert.deepEqual(at.form().form.standing, standing({ base: { local: 'next' } }));
});

test('a session that ended is told, and what was typed stays', async () => {
  const at = desk(answers({ stands: stands() }), { made: { kind: 'signed-out' } });
  await at.one.open(MACHINE);
  types(at);
  await at.one.save(LISTENER);
  assert.deepEqual([at.seen.signedOut, at.form().unsaved?.is, at.form().form.typed.base], [1, 'said', 'next']);
});
