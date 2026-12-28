// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { setupDesk } from '../src/machine-setup-desk.js';
import { typedWith, withProfile } from '../src/machine-setup-form.js';
import { machine } from './kanban-sample.js';
import { LISTENER, agent, parsed, setup, standing, stands } from './machine-setup-sample.js';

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
  let keys = 0;
  const one = setupDesk({
    send: async (change) => {
      asked.push(change);
      return turns[asked.length - 1]?.made ?? { kind: 'ok', body: { ask: asked.length } };
    },
    setup: async (_listener, ask) => turns[ask - 1]?.read ?? { kind: 'failed' },
    timer: { set: (run) => queueMicrotask(run), clear: () => {} },
    newKey: () => {
      keys += 1;
      return `key-${keys}`;
    },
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
  const { key, seen, wanted } = /** @type {any} */ (at.asked[2]?.body);
  assert.deepEqual([key, seen, wanted.base, wanted.branch_prefix, at.one.isSaved(LISTENER)], ['key-2', 'b'.repeat(64), 'next', 'agents', true]);
});

test('after a change nobody answered the machine is asked what became of it', async () => {
  const typed = { base: { remote: { remote: 'origin', branch: 'next' } } };
  const other = { base: { local: 'late' } };
  for (const [silence, then, came] of /** @type {const} */ ([
    [SILENT, answers({ stands: stands(typed, { digest: 'b'.repeat(64) }) }), 'saved'],
    [{ made: { kind: 'unknown' } }, answers({ stands: stands() }), 'lost'],
    // It was made, and somebody put the file back.
    [SILENT, answers({ stands: stands({}, { made: ['key-1'] }) }), 'saved'],
    [SILENT, answers({ stands: stands({ base: 'in_file' }, { digest: 'c'.repeat(64) }) }), 'rest_in_file'],
    [SILENT, answers({ stands: stands(other, { digest: 'c'.repeat(64) }) }), 'moved'],
    [SILENT, answers({ stands: stands(other, { digest: 'c'.repeat(64), made: ['key-1'] }) }), 'saved'],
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
      const { form, unsaved } = at.form();
      assert.deepEqual([unsaved?.is, form.typed.base], [came, form.standing.setup.base.kind === 'branch' ? 'next' : null]);
    }
  }
});

test('while nobody knows whether a form was saved, nothing is typed into it, and it is looked after again', async () => {
  const at = desk(answers({ stands: stands() }), SILENT, SILENT, answers({ stands: stands({}, { digest: 'b'.repeat(64), made: ['key-1'] }) }));
  await at.one.open(MACHINE);
  types(at);
  await at.one.save(LISTENER);
  at.one.type(LISTENER, (all) => typedWith(all, { base: 'late' }));
  assert.equal(at.form().form.typed.base, 'next');
  await at.one.save(LISTENER);
  assert.deepEqual(at.asked.map(({ body }) => /** @type {any} */ (body).want), ['read', 'change', 'read', 'read']);
  assert.equal(at.one.isSaved(LISTENER), true);
});

test('profiles that changed places are told as saved by the key of the change, or where the file has them so', async () => {
  const { careful, other } = setup().profiles;
  const later = (/** @type {readonly string[]} */ made) => ({ digest: 'b'.repeat(64), made });
  const alike = { careful, slow: careful };
  const unlike = { careful, slow: other };
  const says = (/** @type {string} */ model, /** @type {boolean} */ is_timed) => ({ implementer: agent({ model, is_timed }), reviewer: null });
  const timed = { careful: says('model-1', true), slow: says('model-2', false) };
  const swapped = { careful: other, slow: careful };
  const refusedFor = (/** @type {object} */ now) => [answers({ refused: { changed: now } })];
  const silentThen = (/** @type {object} */ now) => [SILENT, answers({ stands: now })];

  const asTyped = [['slow', 'careful'], ['careful', 'slow']];
  for (const [before, now, came, names] of /** @type {const} */ ([
    [alike, stands({ profiles: alike }, later(['key-1'])), 'saved'],
    [alike, stands({ profiles: alike }, later(['key-0'])), 'moved', asTyped],
    [unlike, stands({ profiles: { careful, slow: careful }, base: { local: 'next' } }, later(['key-1', 'key-9'])), 'saved'],
    // One of them is there under its new name, and the other is there no more.
    [unlike, stands({ profiles: { careful, slow: careful } }, later([])), 'moved', [['slow', 'slow'], ['careful', null]]],
    // Somebody else gave them the same names.
    [unlike, stands({ profiles: swapped }, later([])), 'saved'],
    // Their models changed places, and the time limit stayed where it was.
    [timed, stands({ profiles: { careful: says('model-2', true), slow: says('model-1', false) } }, later([])), 'moved', asTyped],
  ])) {
    for (const turns of [refusedFor(now), silentThen(now)]) {
      const at = desk(answers({ stands: stands({ profiles: before }) }), ...turns);
      await at.one.open(MACHINE);
      at.one.type(LISTENER, (typed) => withProfile(withProfile(typed, 'p1', { name: 'slow' }), 'p2', { name: 'careful' }));
      await at.one.save(LISTENER);
      if (came === 'saved') {
        assert.equal(at.one.isSaved(LISTENER), true);
      } else {
        const { form, unsaved } = at.form();
        assert.deepEqual([unsaved?.is, form.typed.profiles.map(({ name, was }) => [name, was])], [came, names]);
      }
    }
  }
});

test('a change that somebody else made too is told as saved, unless they took a time limit away with it', async () => {
  const { careful } = setup().profiles;
  const reviewed = (/** @type {object} */ over) => ({ ...careful, reviewer: agent({ ...careful.reviewer, ...over }) });
  const changed = { reviewer: { program: 'beta', model: 'model-1', effort: 'high' } };
  for (const [typed, profiles, came] of /** @type {const} */ ([
    [changed, { careful: { ...reviewed({ model: 'model-1' }), implementer: agent({ model: 'model-9' }) } }, 'saved'],
    [changed, { careful: reviewed({ model: 'model-1', is_timed: false }) }, 'rest_in_file'],
    [{ name: 'quick' }, { quick: reviewed({ is_timed: false }) }, 'rest_in_file'],
  ])) {
    const now = stands({ profiles }, { digest: 'b'.repeat(64) });
    const at = desk(answers({ stands: stands({ profiles: { careful } }) }), answers({ refused: { changed: now } }));
    await at.one.open(MACHINE);
    at.one.type(LISTENER, (all) => withProfile(all, 'p1', typed));
    await at.one.save(LISTENER);
    assert.equal(at.one.isSaved(LISTENER) ? 'saved' : at.form().unsaved?.is, came);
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
