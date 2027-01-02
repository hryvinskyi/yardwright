// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { endDesk } from '../src/machine-end-desk.js';
import { here, kept, process } from './candidate-sample.js';
import { item, known, machine, order } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('../src/kanban-control.js').Known} Known */

const RESTING = 'r-ba9876543210';
const MACHINE = machine({ resting: [RESTING] });
const LISTENER = MACHINE.listener;

/** One request waits for the machine, one was taken, and one is another checkout's. */
const FIRST = known([MACHINE], [order({ id: 6 }), order({ id: 8, standing: 'taken' }), order({ id: 9, listener: 'b0b00000b0b00000b0b00000b0b00000' })]);

/** The machine still in the list that was read last, while the list cannot be read. @type {Known} */
const UNREAD = { ...known([MACHINE]), status: 'failed' };

/** A run in the list, as far as the desk reads it. @param {string} run @returns {import('../src/run-list.js').ListedRun} */
const listed = (run) => ({
  run,
  holder: { handle: 'alice', initials: 'AL', colour: 1, href: '/ui/people/alice' },
  mine: true,
  name: null,
  standing: { state: 'implementing', heldUp: false, round: 1, checks: null, place: null },
  item: null,
  moreItems: 0,
  started: new Date('2026-03-01T09:30:00Z'),
  changed: new Date('2026-03-01T09:30:00Z'),
  marks: null,
});

/** @param {string} code @returns {ChangeOutcome} */
const refused = (code) => ({ kind: 'refused', code, message: 'It cannot be.', details: {} });

/**
 * A desk over a server that a case plays.
 * @param {{ made?: ChangeOutcome, answer?: () => Promise<'ends' | null>, looks?: readonly (Known | null)[], now?: Known, there?: import('../src/candidate-answers.js').Here | null }} [given] `made`
 *   is what comes of every change, `answer` what the machine says to the ask, `now` what is known at first, `looks`
 *   what each look finds, one after the other; `null` where it reads nothing and an earlier read ends; and `there` what
 *   the machine has of candidates, `null` where it does not say
 */
function desk({ made = { kind: 'ok', body: { ask: 1 } }, answer = async () => 'ends', looks = [], now = FIRST, there = null } = {}) {
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  const seen = { looks: 0, signedOut: 0 };
  const look = async () => {
    const before = now;
    const found = looks[seen.looks];
    now = found ?? now;
    seen.looks += 1;
    if (now !== before || found === null) {
      one.heard();
    }
    return found !== null;
  };
  const one = endDesk({
    gateway: {
      send: async (change) => {
        sent.push(change);
        return made;
      },
      ending: async () => ({ kind: 'ok', value: await answer() }),
      candidates: async () => (there === null ? { kind: 'missing' } : { kind: 'ok', value: { kind: 'here', here: there } }),
      item: async (id) => ({ kind: 'ok', value: { ...item(), id } }),
      runs: async ({ place }) => ({
        kind: 'ok',
        value: { writable: true, runs: place.machine === MACHINE.id && place.show === 'works' ? ['r-1', 'r-2', RESTING].map(listed) : [], more: false, unseen: 0, machine: null },
      }),
    },
    known: () => now,
    look,
    newer: async () => {
      while (!(await look() && now.status === 'shown')) { /* The page reads on. */ }
      return true;
    },
    timer: { set: (run) => queueMicrotask(run), clear: () => {} },
    onChange: () => {},
    onSignedOut: () => {
      seen.signedOut += 1;
    },
  });
  return { one, sent, seen, look, card: () => one.opened()[0]?.card };
}

test('before the person agrees they see the runs at work without those that rest, and what waits for this checkout', async () => {
  const at = desk();
  await at.one.open(MACHINE);
  assert.deepEqual(at.card(), { atWork: 2, items: new Map([[7, { ticket: '#7', title: 'Round the totals' }]]), isAsked: false, unheard: null, kept: null, candidates: null });
  assert.deepEqual(at.one.waiting(MACHINE).map(({ id }) => id), [6]);
  assert.deepEqual(at.sent, []);
});

test('before the person agrees they see which checks and publications go on there, or that nobody knows', async () => {
  const there = here({
    kept: [kept()],
    processes: [
      process({ key: 'a' }),
      process({ key: 'b', candidate: null }),
      process({ key: 'c', kind: 'publish' }),
      process({ key: 'd', state: { kind: 'done' } }),
      process({ key: 'e', kind: 'tell' }),
    ],
  });
  for (const [says, candidates] of /** @type {const} */ ([
    [there, { checks: ['release for production', null], publications: ['release for production'] }],
    [null, 'unknown'],
  ])) {
    const at = desk({ there: says });
    await at.one.open({ ...MACHINE, keepsCandidates: true });
    assert.deepEqual(at.card()?.candidates, candidates);
    assert.deepEqual(at.sent.map(({ body }) => body), [{ want: 'candidates', candidates: { do: 'look' } }]);
  }
});

test('beside another checkout of the machine a start waits for this one, and what is asked of a run where the other cannot do it', () => {
  const orders = [order({ id: 6 }), order({ id: 7, kind: 'stop' }), order({ id: 8, kind: 'publish' })];
  const other = machine({ listener: 'b0b00000b0b00000b0b00000b0b00000' });
  const waiting = (/** @type {readonly import('../src/kanban-control.js').Machine[]} */ machines) => desk({ now: known(machines, orders) }).one.waiting(MACHINE).map(({ id }) => id);
  assert.deepEqual(waiting([MACHINE]), [6, 7, 8]);
  assert.deepEqual(waiting([MACHINE, other]), [6, 8]);
  assert.deepEqual(waiting([MACHINE, { ...other, beginsFrom: true }]), [6]);
});

test('a machine that says it ends listens no more, and one that a service started is said to be back', async () => {
  const at = desk({ looks: [known([]), known([MACHINE])] });
  await at.one.open(MACHINE);
  await at.one.agree(LISTENER);
  assert.deepEqual(at.sent, [{ method: 'POST', path: `/run-listeners/${LISTENER}/asks`, body: { want: 'end' } }]);
  assert.deepEqual([at.one.opened(), at.one.ended()], [[], [{ machine: MACHINE, isBack: false }]]);

  const back = desk({ looks: [known([MACHINE])] });
  await back.one.open(MACHINE);
  await back.one.agree(LISTENER);
  assert.deepEqual(back.one.ended(), [{ machine: MACHINE, isBack: true }]);
});

test('a machine that said it ends is not taken for one that is back before it left', async () => {
  const at = desk({ looks: [known([MACHINE]), known([MACHINE]), known([])] });
  await at.one.open(MACHINE);
  await at.one.agree(LISTENER);
  assert.deepEqual([at.one.ended(), at.seen.looks], [[{ machine: MACHINE, isBack: false }], 3]);
});

test('a machine that was asked is waited for though its window is closed, and is not asked twice', async () => {
  /** @type {(answer: 'ends') => void} */
  let says = () => {};
  const at = desk({ answer: () => new Promise((resolve) => { says = resolve; }), looks: [known([])] });
  await at.one.open(MACHINE);
  const asked = at.one.agree(LISTENER);
  at.one.close(LISTENER);
  await at.one.open(MACHINE);
  assert.equal(at.card()?.isAsked, true);
  await at.one.agree(LISTENER);
  assert.equal(at.sent.length, 1);
  at.one.close(LISTENER);
  await new Promise((resolve) => setImmediate(resolve));
  says('ends');
  await asked;
  assert.deepEqual(at.one.ended(), [{ machine: MACHINE, isBack: false }]);
});

test('why a machine was not asked is said in its window, which stays', async () => {
  for (const [made, why] of /** @type {const} */ ([
    [refused('nobody_listens'), 'nobody'],
    [refused('end_unsupported'), 'old'],
    [{ kind: 'unknown' }, 'failed'],
  ])) {
    const at = desk({ made });
    await at.one.open(MACHINE);
    await at.one.agree(LISTENER);
    const card = at.card();
    assert.deepEqual([card?.isAsked, card?.unheard, at.one.ended()], [false, why, []]);
  }
});

test('whether a machine that stopped is back is not known while the server cannot be asked', async () => {
  const at = desk({ looks: Array.from({ length: 60 }, () => ({ ...known([MACHINE]), status: 'failed' })) });
  await at.one.open(MACHINE);
  await at.one.agree(LISTENER);
  assert.deepEqual(at.one.ended(), [{ machine: MACHINE, isBack: null }]);
});

test('whoever closed the window meanwhile is told that the machine did not stop, and its window stays closed', async () => {
  const at = desk({ made: refused('nobody_listens'), looks: [known([])] });
  await at.one.open(MACHINE);
  const asked = at.one.agree(LISTENER);
  at.one.close(LISTENER);
  await asked;
  assert.deepEqual([at.one.opened(), at.one.missed()], [[], [{ machine: MACHINE, why: 'nobody' }]]);
  await at.one.open(MACHINE);
  assert.deepEqual([at.card()?.isAsked, at.card()?.unheard, at.one.missed()], [false, 'nobody', []]);
});

test('that nobody listens there is said no more once the machine listens again, and why it did not stop still is', async () => {
  const without = known([]);
  for (const [code, why, stays, now] of /** @type {const} */ ([
    ['nobody_listens', 'nobody', false, FIRST],
    ['nobody_listens', 'nobody', false, without],
    ['end_unsupported', 'old', true, FIRST],
  ])) {
    const at = desk({ made: refused(code), now, looks: [without, known([MACHINE]), UNREAD, known([])] });
    await at.one.open(MACHINE);
    const asked = at.one.agree(LISTENER);
    at.one.close(LISTENER);
    await asked;
    assert.deepEqual(at.one.missed().map((one) => one.why), [why]);
    for (const then of ['it listens again', 'the machines cannot be read', 'it stopped once more']) {
      await at.look();
      assert.deepEqual(at.one.missed().map((one) => one.why), stays ? [why] : [], then);
    }
  }
});

test('that nobody listens there is over with the first list read after it that names the machine, however late that one comes', async () => {
  for (const unheard of [[], [null, null], [UNREAD, UNREAD]]) {
    const at = desk({ made: refused('nobody_listens'), looks: [...unheard, known([MACHINE]), known([])] });
    await at.one.open(MACHINE);
    const asked = at.one.agree(LISTENER);
    at.one.close(LISTENER);
    await asked;
    await at.look();
    assert.deepEqual([at.one.missed(), at.seen.looks], [[], unheard.length + 2]);
  }
});

test('that nobody listens there outlives a list from before it, which still names the machine', async () => {
  const at = desk({ made: refused('nobody_listens'), looks: [null, known([])] });
  await at.one.open(MACHINE);
  const asked = at.one.agree(LISTENER);
  at.one.close(LISTENER);
  await asked;
  assert.deepEqual([at.one.missed(), at.seen.looks], [[{ machine: MACHINE, why: 'nobody' }], 2]);
});

test('what was said of a machine is taken away for it alone', async () => {
  const at = desk({ made: refused('end_unsupported') });
  await at.one.open(MACHINE);
  const asked = at.one.agree(LISTENER);
  at.one.close(LISTENER);
  await asked;
  at.one.unsay('b0b00000b0b00000b0b00000b0b00000');
  assert.equal(at.one.missed().length, 1);
  at.one.unsay(LISTENER);
  assert.deepEqual(at.one.missed(), []);

  const ends = desk({ looks: [known([])] });
  await ends.one.open(MACHINE);
  await ends.one.agree(LISTENER);
  ends.one.unsay(LISTENER);
  assert.deepEqual(ends.one.ended(), []);
});

test('a request that waits is taken back there, and one that was not says why', async () => {
  const [request] = desk().one.waiting(MACHINE);
  assert.ok(request !== undefined);
  const at = desk({ looks: [known([MACHINE])] });
  await at.one.open(MACHINE);
  await at.one.withdraw(LISTENER, request);
  assert.deepEqual(at.sent, [{ method: 'DELETE', path: '/run-orders/6' }]);
  assert.deepEqual([at.one.waiting(MACHINE), at.card()?.kept], [[], null]);

  const late = desk({ made: refused('run_order_taken') });
  await late.one.open(MACHINE);
  await late.one.withdraw(LISTENER, request);
  assert.equal(late.card()?.kept, 'It cannot be.');
});
