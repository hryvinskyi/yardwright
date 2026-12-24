import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { harness, settle, showing, shown } from './kanban-harness.js';
import { RUN, card, claim, item, known, machine, order, run } from './kanban-sample.js';

const MACHINES = [machine()];

/** @param {import('../src/kanban-control.js').Control['machines']} machines @param {import('../src/kanban-control.js').Control['orders']} [orders] */
const told = (machines, orders = []) => /** @type {const} */ ({ kind: 'ok', value: { machines, orders } });

const atWork = card({ id: 1, column: 'working', claim: claim({ byRun: true }), run: run() });

test('a board is shown though the machines could not be read, and they are read with every read of it', async () => {
  const { kanban, boards, controls, reads } = harness();
  controls.unshift({ kind: 'failed' }, told(MACHINES));
  kanban.refresh();
  boards.shift()?.(shown([card({ id: 1 })]));
  await settle();
  assert.equal(kanban.state().failed, false);
  assert.equal(kanban.state().board?.cards.length, 1);
  assert.equal(kanban.state().control.status, 'failed');

  kanban.refresh();
  await settle();
  assert.deepEqual(kanban.state().control, known(MACHINES));
  assert.equal(reads.control, 2);
});

test('a card says that nothing works on its run, whichever of the board and the machines is read last', async () => {
  const { kanban, boards, controls } = harness();
  controls.unshift(told([machine({ resting: [RUN] })]), told(MACHINES));
  kanban.refresh();
  await settle();
  boards.shift()?.(shown([atWork]));
  await settle();
  assert.equal(kanban.card(1)?.run?.tended, 'resting');

  kanban.refresh();
  await settle();
  assert.equal(kanban.card(1)?.run?.tended, 'carried');
});

/** @type {[string, import('../src/kanban-cards.js').Card, number][]} */
const WATCHED = [
  ['a run of the viewer is at work', atWork, 1],
  ['it waits for a person', { ...atWork, run: run({ state: 'waiting_for_person' }) }, 0],
  ['the run is another member\'s', { ...atWork, claim: claim({ byRun: true, mine: false }) }, 0],
];

for (const [when, shows, more] of WATCHED) {
  test(`with no event the machines are ${more === 1 ? 'read again' : 'left alone'} when ${when}`, async () => {
    const { reads, timers } = await showing([shows]);
    const before = reads.control;
    timers.splice(0).forEach(({ run: ring }) => ring());
    await settle();
    assert.equal(reads.control, before + more);
  });
}

test('a form that chooses a machine reads them as it opens, and any other form does not', async () => {
  const { kanban, reads } = await showing([card({ id: 1 }), atWork]);
  const before = reads.control;
  kanban.ask('hold', 1);
  assert.equal(reads.control, before);
  kanban.move(1, 'working');
  await settle();
  assert.equal(reads.control, before + 1);
});

test('a form chooses by the machines as a read that began with it finds them, not as they were read before', async () => {
  const { kanban, controls } = await showing([card({ id: 1 }), card({ id: 2 })]);
  /** @type {((answer: ReturnType<typeof told>) => void)[]} */
  const answers = [];
  const later = () => /** @type {Promise<ReturnType<typeof told>>} */ (new Promise((resolve) => answers.push(resolve)));
  controls.unshift(later(), later());
  /** The items whose form was drawn as one that knows the machines. @type {(number | null)[]} */
  const drawn = [];
  kanban.subscribe(() => {
    const { asked, looked } = kanban.state();
    if (asked !== null && looked) {
      drawn.push(asked.id);
    }
  });

  kanban.ask('claim', 1);
  kanban.dismiss();
  kanban.ask('claim', 2);
  answers[0]?.(told([]));
  await settle();
  assert.deepEqual(drawn, [], 'the first read began before the second form was opened');
  answers[1]?.(told(MACHINES));
  await settle();
  assert.deepEqual(drawn, [2]);
  assert.deepEqual(kanban.state().control, known(MACHINES));

  kanban.dismiss();
  kanban.ask('claim', 1);
  assert.deepEqual(drawn, [2], 'each form waits for a read of its own');
});

test('the form of a claim shows what its item said when it opened, and nothing of an item asked for before', async () => {
  const { kanban, items } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.ask('claim', 1);
  items.shift()?.answer({ kind: 'ok', value: item({ id: 1, digest: 'one' }) });
  await settle();
  kanban.dismiss();
  const stop = kanban.subscribe(() => {
    const { asked, brief } = kanban.state();
    assert.equal(asked?.id === 2 && brief.item !== null, false, 'no draw of the form of #2 has what #1 says');
  });
  kanban.ask('claim', 2);
  stop();
  items.splice(0);

  kanban.ask('claim', 1);
  kanban.ask('claim', 2);
  const [first, second] = items.splice(0);
  assert.equal(second?.id, 2);
  second?.answer({ kind: 'ok', value: item({ id: 2, digest: 'two' }) });
  first?.answer({ kind: 'ok', value: item({ id: 1, digest: 'one' }) });
  await settle();
  assert.equal(kanban.state().brief.item?.digest, 'two');

  kanban.refresh();
  await settle();
  assert.equal(items.length, 0, 'it does not change under the person who reads it');
  kanban.ask('claim', 1);
  assert.deepEqual(kanban.state().brief, { status: 'reading', item: null });
});

test('after a start refused because the item changed, what it says now is read, and after another refusal it is not', async () => {
  const refused = (/** @type {string} */ code) => /** @type {const} */ ({ kind: 'refused', code, message: 'No.', details: {} });
  for (const [code, reads] of /** @type {const} */ ([['run_item_changed', 1], ['nobody_listens', 0]])) {
    const { kanban, items } = await showing([card({ id: 1 })], { change: refused(code) });
    kanban.ask('claim', 1);
    items.shift()?.answer({ kind: 'ok', value: item({ id: 1 }) });
    await settle();
    const sent = await kanban.send('claim', { id: 1, label: '#1' }, filledWith([['who', 'agents']]), []);
    assert.equal(sent.kind, 'refused');
    assert.equal(items.length, reads, code);
    assert.equal(kanban.state().brief.status, reads === 0 ? 'shown' : 'reading');
  }
});

test('the form of a stop is about the run that was on the card when it opened', async () => {
  const { kanban } = await showing([atWork]);
  kanban.ask('stop', 1);
  assert.deepEqual(kanban.state().asked, { ask: 'stop', id: 1, pick: RUN });
});

test('a request placed with a machine closes its form once the board and the machines were read again', async () => {
  const { kanban, boards, controls, sent } = await showing([atWork], { change: { kind: 'ok', body: { order: { host: 'alice-mac' } } } });
  kanban.ask('stop', 1);
  await settle();
  controls.unshift(told(MACHINES, [order({ id: 9, kind: 'stop', item: 1, run: RUN })]));
  const sending = kanban.send('stop', { id: 1, label: '#1' }, filledWith([['run', RUN]]), [], RUN);
  await settle();
  assert.equal(kanban.progress('stop', 1, RUN).sending, true);
  assert.equal(kanban.state().asked?.ask, 'stop');
  boards.shift()?.(shown([atWork]));
  await sending;
  assert.equal(sent.length, 1);
  assert.equal(kanban.state().control.orders[0]?.id, 9);
  assert.equal(kanban.state().asked, null);
  assert.equal(kanban.state().said, 'alice-mac stops the run of #1.');
});
