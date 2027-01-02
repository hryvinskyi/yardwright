// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { pipelinesDesk } from '../src/machine-pipelines-desk.js';
import { withStep } from '../src/machine-pipelines-form.js';
import { machine } from './kanban-sample.js';
import { LISTED, described, lookedAt, nowhere } from './machine-pipelines-sample.js';
import { ANOTHER_CODE, CODE, SILENT, playedDesk } from './sealed-desk.js';

const MACHINE = machine();
const LISTENER = MACHINE.listener;
const LATER = 'b'.repeat(64);

/** What the machine says of its pipelines. @param {unknown} answer @returns {import('./sealed-desk.js').Turn} */
const says = (answer) => ({ sealed: { pipelines: answer } });

/** @typedef {import('../src/machine-sealed-desk.js').SealedDeskDeps<void>} Deps */

/** A desk that shows the pipelines of the machine. @param {(deps: Deps) => import('../src/machine-pipelines-desk.js').PipelinesDesk} make @param {readonly import('./sealed-desk.js').Turn[]} turns what comes after that */
async function listedBy(make, ...turns) {
  const at = playedDesk(make, [says(LISTED), ...turns]);
  await at.one.open(MACHINE);
  await at.enters(CODE);
  assert.equal(at.card()?.kind, 'listed');
  const open = () => {
    const card = at.card();
    assert.ok(card?.kind === 'open' && card.card.kind === 'form', `no form is open: ${JSON.stringify(card)}`);
    return { ...card, card: card.card };
  };
  /** Waits until the machine said what the draft is. */
  const read = async () => {
    for (let turn = 0; turn < 200 && !open().look.isCurrent && open().look.why === null; turn += 1) {
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    return open().look;
  };
  return { ...at, open, read };
}

/** @param {readonly import('./sealed-desk.js').Turn[]} turns */
const listed = (...turns) => listedBy(pipelinesDesk, ...turns);

/** One with the description that stands there open and read. @param {readonly import('./sealed-desk.js').Turn[]} turns */
async function opened(...turns) {
  const at = await listed(says({ stands: described() }), says({ looked: lookedAt({ changes: [] }) }), ...turns);
  await at.one.choose(LISTENER, 'triage');
  await at.read();
  return at;
}

/** The change that was asked for last. @param {Awaited<ReturnType<typeof listed>>} at */
const changeOf = ({ asked }) => asked.filter(({ want }) => want === 'change').at(-1);

/** @param {Awaited<ReturnType<typeof listed>>} at @param {string} title */
const entitles = (at, title) => at.one.type(LISTENER, (typed) => ({ ...typed, title }));

test('a changed description is looked at as it is typed, is saved by its name over what the person was shown, and leads back to all of them', async () => {
  const at = await opened(says({ looked: lookedAt() }), says({ stands: described({ digest: LATER }) }), says(LISTED));
  entitles(at, 'Another');
  assert.equal(at.open().look.isCurrent, false);
  assert.equal((await at.read()).looked?.changes.length, 1);
  await at.one.save(LISTENER);
  const [, read, , look, change] = at.asked;
  assert.deepEqual(read, { about: 'pipelines', want: 'read', name: 'triage' });
  assert.deepEqual([look?.want, look?.name, look?.supposed], ['look', 'triage', { outcomes: {}, changed: null }]);
  assert.deepEqual([change?.want, change?.name, change?.seen, change?.wanted], ['change', 'triage', 'a'.repeat(64), look?.draft]);
  const card = at.card();
  assert.equal(card?.kind === 'listed' ? card.saved : undefined, 'triage');
});

test('a draft is shown as text once the machine read that very draft, and what is supposed of a run makes no other draft of it', async () => {
  const at = await opened(says({ looked: lookedAt() }));
  assert.equal(at.one.canSee(LISTENER, 'text'), true);
  entitles(at, 'Another');
  assert.equal(at.one.canSee(LISTENER, 'text'), false);
  await at.read();
  at.one.type(LISTENER, (typed) => ({ ...typed, outcomes: { triage: 'bug' } }));
  at.one.see(LISTENER, 'text');
  assert.equal(at.open().card.form.typed.text, lookedAt().text);
});

test('a description that changed meanwhile keeps what was typed and is compared with what stands now', async () => {
  const at = await opened(
    says({ looked: lookedAt() }),
    says({ refused: { changed: described({ digest: LATER, text: 'theirs' }) } }),
    says({ looked: lookedAt({ changes: [] }) }),
    says({ stands: described() }),
  );
  entitles(at, 'Another');
  await at.read();
  await at.one.save(LISTENER);
  assert.deepEqual([at.open().card.unsaved, at.open().card.form.typed.title], [{ is: 'moved' }, 'Another']);
  assert.deepEqual((await at.read()).looked?.changes, []);
  await at.one.save(LISTENER);
  assert.equal(changeOf(at)?.seen, LATER);
});

test('why a description was not written stays at the form with what was typed', async () => {
  for (const [refused, unsaved] of /** @type {const} */ ([
    [{ unfit: 'it has no steps' }, { is: 'unfit', why: 'it has no steps' }],
    ['linked', { is: 'linked' }],
    ['not_written', { is: 'not_written' }],
  ])) {
    const at = await opened(says({ looked: lookedAt() }), says({ refused }));
    entitles(at, 'Another');
    await at.read();
    await at.one.save(LISTENER);
    assert.deepEqual([at.open().card.unsaved, at.open().card.form.typed.title], [unsaved, 'Another']);
  }
});

test('a new pipeline begins with no steps or as a copy, which is written over no file, and says when there was nothing to copy', async () => {
  const empty = await listed(says({ stands: nowhere('mine') }), says({ looked: lookedAt() }));
  await empty.one.choose(LISTENER, 'mine');
  assert.deepEqual(empty.open().card.form.typed.steps, []);

  const lost = await listed(says({ stands: nowhere('mine') }), says({ closed: 'too_long' }), says({ looked: lookedAt() }));
  await lost.one.choose(LISTENER, 'mine', 'triage');
  assert.deepEqual([lost.open().card.form.typed.steps.length, lost.open().untaken], [0, 'triage']);

  const late = await listed(SILENT, says({ stands: nowhere('mine') }), says({ stands: described() }), says({ looked: lookedAt() }));
  await late.one.choose(LISTENER, 'mine', 'triage');
  await late.one.again(LISTENER);
  assert.deepEqual([late.open().card.form.typed.steps.length, late.open().untaken], [3, null]);

  const copy = await listed(says({ stands: nowhere('mine') }), says({ stands: described() }), says({ looked: lookedAt() }), says({ stands: nowhere('mine') }), says(LISTED));
  await copy.one.choose(LISTENER, 'mine', 'triage');
  assert.deepEqual([copy.open().card.form.typed.steps.length, copy.open().untaken], [3, null]);
  await copy.read();
  await copy.one.save(LISTENER);
  const change = changeOf(copy);
  assert.deepEqual([change?.name, change?.seen], ['mine', null]);
});

test('nothing is typed into a form while what takes the place of its words is on its way', async () => {
  /** What was on its way when somebody typed, and the title after that. @type {Map<number | string, string>} */
  const typedWhile = new Map();
  const at = await listedBy(
    ({ onChange, ...deps }) => {
      const one = pipelinesDesk({
        ...deps,
        onChange: () => {
          const card = one.opened()[0]?.card;
          if (card?.kind === 'open' && card.card.kind === 'form' && card.taking !== null && !typedWhile.has(card.taking)) {
            typedWhile.set(card.taking, '');
            one.type(LISTENER, (typed) => ({ ...typed, title: 'Lost' }));
            const after = one.opened()[0]?.card;
            typedWhile.set(card.taking, after?.kind === 'open' && after.card.kind === 'form' ? after.card.form.typed.title : 'no form');
          }
          onChange();
        },
      });
      return one;
    },
    says({ stands: nowhere('mine') }),
    says({ stands: described() }),
    says({ looked: lookedAt() }),
    says({ looked: lookedAt() }),
    says({ stands: described({ text: 'as it was', version: 1 }) }),
  );
  await at.one.choose(LISTENER, 'mine', 'triage');
  await at.read();
  entitles(at, 'Mine');
  await at.read();
  await at.one.take(LISTENER, 1);
  assert.deepEqual([...typedWhile], [['triage', ''], [1, 'Mine']]);
});

test('an earlier version takes the place of the draft, and nothing is written for that', async () => {
  const at = await opened(says({ stands: described({ text: 'as it was', version: 1 }) }), says({ looked: lookedAt() }), says({ closed: 'not_there' }));
  await at.one.take(LISTENER, 1);
  assert.deepEqual([at.open().card.form.typed.as, at.open().card.form.typed.text], ['text', 'as it was']);
  await at.read();
  await at.one.take(LISTENER, 2);
  assert.deepEqual([at.open().untaken, at.open().card.form.typed.text], [2, 'as it was']);
  assert.deepEqual(at.asked.filter(({ want }) => want === 'change'), []);
});

test('saved while an earlier version is still on its way, the description is saved as that version, and not at all when it does not come', async () => {
  const came = await opened(says({ stands: described({ text: 'as it was', version: 1 }) }), says({ looked: lookedAt() }), says({ stands: described() }), says(LISTED));
  const taken = came.one.take(LISTENER, 1);
  await came.one.save(LISTENER);
  await taken;
  assert.deepEqual(changeOf(came)?.wanted, { text: 'as it was' });

  const lost = await opened(says({ looked: lookedAt() }), says({ closed: 'not_there' }));
  entitles(lost, 'Another');
  await lost.read();
  const missed = lost.one.take(LISTENER, 1);
  await lost.one.save(LISTENER);
  await missed;
  assert.deepEqual([changeOf(lost), lost.open().untaken], [undefined, 1]);
});

test('a machine that says nothing of a draft is asked about it again', async () => {
  const at = await listed(says({ stands: described() }), says({ closed: 'unusable' }), says({ looked: lookedAt() }));
  await at.one.choose(LISTENER, 'triage');
  assert.equal((await at.read()).why, 'unusable');
  at.one.lookAgain(LISTENER);
  assert.equal((await at.read()).isCurrent, true);
});

test('a draft whose turn to be looked at came while the form was being saved is looked at once it was not saved', async () => {
  /** What a timer waits with until the form is being saved. @type {(() => void)[]} */
  const held = [];
  let isHolding = false;
  const at = await listedBy(
    ({ timer, onChange, ...deps }) => {
      const one = pipelinesDesk({
        ...deps,
        timer: { ...timer, set: (run, ms) => (isHolding ? void held.push(run) : timer.set(run, ms)) },
        onChange: () => {
          const card = one.opened()[0]?.card;
          if (card?.kind === 'open' && card.card.kind === 'form' && card.card.busy === 'saving') {
            held.splice(0).forEach((run) => run());
          }
          onChange();
        },
      });
      return one;
    },
    says({ stands: described() }),
    says({ looked: lookedAt({ changes: [] }) }),
    says({ refused: 'linked' }),
    says({ looked: lookedAt() }),
  );
  await at.one.choose(LISTENER, 'triage');
  await at.read();
  isHolding = true;
  entitles(at, 'Another');
  isHolding = false;
  await at.one.save(LISTENER);
  assert.deepEqual([held.length, at.open().card.unsaved], [0, { is: 'linked' }]);
  assert.equal((await at.read()).isCurrent, true);
});

test('a machine that has another code by now looks at the draft once that code is typed, and what was typed stays', async () => {
  const at = await opened(says({ looked: lookedAt() }));
  at.there.code = ANOTHER_CODE;
  entitles(at, 'Another');
  assert.equal((await at.read()).why, 'not_opened');
  at.one.typeCode(LISTENER, CODE);
  at.one.lookAgain(LISTENER);
  assert.deepEqual([(await at.read()).why, at.why()], ['not_opened', 'not_opened']);
  at.one.typeCode(LISTENER, 'no code');
  at.one.lookAgain(LISTENER);
  assert.equal(at.why(), 'no_code');
  at.one.typeCode(LISTENER, ANOTHER_CODE);
  at.one.lookAgain(LISTENER);
  assert.deepEqual([(await at.read()).isCurrent, at.open().card.form.typed.title], [true, 'Another']);
});

test('a field that cannot be so comes into sight when the form is saved', async () => {
  const at = await opened(says({ looked: lookedAt() }));
  at.one.type(LISTENER, (typed) => withStep(typed, 'r3', { attempts: 'many' }));
  assert.equal(at.open().card.form.typed.view, 'graph');
  await at.one.save(LISTENER);
  const { card } = at.open();
  assert.deepEqual([card.unsaved?.is, card.form.typed.view, changeOf(at)], ['field', 'steps', undefined]);
});
