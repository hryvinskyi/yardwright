// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { setupDesk } from '../src/machine-setup-desk.js';
import { begunAgent, branchOf, typedWith, withBranch, withProfile } from '../src/machine-setup-form.js';
import { fileSays } from '../src/machine-setup-words.js';
import { machine } from './kanban-sample.js';
import { LISTENER, NOTHING_MORE, agent, parsed, setup, standing, stands } from './machine-setup-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} Made */
/** @typedef {import('../src/kanban-gateway.js').ReadOutcome<import('../src/machine-setup.js').SetupAnswer | null>} Read */
/** @typedef {import('../src/machine-setup-form.js').Typed} Typed */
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
const types = ({ one }) => one.type(LISTENER, (typed) => withBranch(typed, 'next'));

test('a form opens with what the machine says, and is gone once it is saved', async () => {
  const at = desk(answers({ stands: stands() }), answers({ stands: stands({ base: { remote: { remote: 'origin', branch: 'next' } } }) }));
  const opening = at.one.open(MACHINE);
  assert.deepEqual(at.card(), { kind: 'reading' });
  await opening;
  types(at);
  const saving = at.one.save(LISTENER);
  assert.equal(at.form().busy, 'saving');
  at.one.type(LISTENER, (typed) => withBranch(typed, 'late'));
  assert.equal(branchOf(at.form().form.typed.base), 'next', 'nothing is typed into a form that is on its way');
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
    assert.deepEqual([said, busy, branchOf(form.typed.base)], [unsaved, null, 'next']);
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
  assert.deepEqual([unsaved, form.hasMoved, branchOf(form.typed.base), form.typed.prefix], [{ is: 'moved' }, true, 'next', 'agents']);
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
      assert.deepEqual([unsaved?.is, branchOf(form.typed.base)], [came, 'next']);
    }
  }
});

test('while nobody knows whether a form was saved, nothing is typed into it, and it is looked after again', async () => {
  const at = desk(answers({ stands: stands() }), SILENT, SILENT, answers({ stands: stands({}, { digest: 'b'.repeat(64), made: ['key-1'] }) }));
  await at.one.open(MACHINE);
  types(at);
  await at.one.save(LISTENER);
  at.one.type(LISTENER, (all) => withBranch(all, 'late'));
  assert.equal(branchOf(at.form().form.typed.base), 'next');
  await at.one.save(LISTENER);
  assert.deepEqual(at.asked.slice(2).map(({ body }) => body), [{ want: 'read' }, { want: 'read' }], 'the server takes no more than this');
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

test('a change that somebody else made too is told as saved, unless what only the file can change is another there now', async () => {
  const { careful } = setup().profiles;
  const reviewed = (/** @type {object} */ over) => ({ ...careful, reviewer: agent({ ...careful.reviewer, ...over }) });
  const before = { implementer: agent({ is_timed: true }), profiles: { careful } };
  const inModel = (/** @type {Typed} */ typed) => typedWith(typed, { implementer: { ...typed.implementer, model: 'model-1' } });
  const reviewedInModel = (/** @type {Typed} */ typed) => withProfile(typed, 'p1', { reviewer: { program: 'beta', model: 'model-1', effort: 'high', ...NOTHING_MORE, isTimed: true } });
  /** Has the profile name an agent anew. @param {import('../src/machine-setup-form.js').Role} role */
  const naming = (role) => (/** @type {Typed} */ typed) => withProfile(typed, 'p1', { [role]: { ...begunAgent({ was: 'careful' }, role, standing(before).setup), model: 'model-1' } });
  const fromNext = (/** @type {Typed} */ typed) => withBranch(typed, 'next');
  const untimed = 'without a time limit, which only the file sets';
  for (const [type, now, came, said] of /** @type {const} */ ([
    // They changed another agent of the same profile besides.
    [reviewedInModel, { profiles: { careful: { ...reviewed({ model: 'model-1' }), implementer: agent({ model: 'model-9' }) } } }, 'saved'],
    [reviewedInModel, { profiles: { careful: reviewed({ model: 'model-1', is_timed: false }) } }, 'rest_in_file', [['p1.reviewer', `Beta · model-1 · high, ${untimed}`]]],
    [(/** @type {Typed} */ typed) => withProfile(typed, 'p1', { name: 'quick' }), { profiles: { quick: reviewed({ is_timed: false }) } }, 'rest_in_file', [['p1.reviewer', `Beta · high, ${untimed}`]]],
    // An agent named anew gets the limit of the usual one, or keeps the one the profile had for it.
    [naming('implementer'), { profiles: { careful: { ...careful, implementer: agent({ model: 'model-1', is_timed: true }) } } }, 'saved'],
    [naming('reviewer'), { profiles: { careful: { ...careful, reviewer: agent({ model: 'model-1', is_timed: true }) } } }, 'saved'],
    [inModel, { implementer: agent({ model: 'model-1', is_timed: true }) }, 'saved'],
    [inModel, { implementer: agent({ model: 'model-1' }) }, 'rest_in_file', [['implementer', `model-1, ${untimed}`]]],
    [fromNext, { base: { remote: { remote: 'origin', branch: 'next' } } }, 'saved'],
    [fromNext, { base: { remote: { remote: 'fork', branch: 'next' } } }, 'rest_in_file', [['base', 'next on the remote fork, which only the file changes']]],
    [fromNext, { base: { local: 'next' } }, 'rest_in_file', [['base', 'next on no remote, which only the file changes']]],
    [fromNext, { base: 'in_file' }, 'rest_in_file', [['base', 'something that only the file can change']]],
    // Something else is still to be asked for.
    [(/** @type {Typed} */ typed) => typedWith(fromNext(typed), { prefix: 'agents' }), { base: 'in_file' }, 'moved', [['base', 'something that only the file can change'], ['branch_prefix', 'nothing, so your handle']]],
    // A text was written and is not used.
    [(/** @type {Typed} */ typed) => typedWith(fromNext(typed), { own: 'Mine' }), { base: { remote: { remote: 'origin', branch: 'next' } } }, 'saved'],
  ])) {
    const at = desk(answers({ stands: stands(before) }), answers({ refused: { changed: stands({ ...before, ...now }, { digest: 'b'.repeat(64) }) } }));
    await at.one.open(MACHINE);
    at.one.type(LISTENER, type);
    await at.one.save(LISTENER);
    if (came === 'saved') {
      assert.equal(at.one.isSaved(LISTENER), true);
    } else {
      const { form, unsaved } = at.form();
      assert.deepEqual([unsaved?.is, [...fileSays(form, true)]], [came, said]);
    }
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
  assert.deepEqual([at.seen.signedOut, at.form().unsaved?.is, branchOf(at.form().form.typed.base)], [1, 'said', 'next']);
});
