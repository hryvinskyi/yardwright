import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { createKanban } from '../src/kanban-store.js';
import { alice, board, bob, card, claim, held, item, standing } from './kanban-sample.js';

/** @template T @typedef {import('../src/kanban-gateway.js').ReadOutcome<T>} ReadOutcome */

/** Lets every settled promise run its handlers. */
const settle = () => new Promise((resolve) => setImmediate(resolve));

const NOTHING = filledWith([]);

/**
 * A board over a server whose answers the test gives, one read at a time, and an address bar.
 * @param {{ href?: string, change?: import('../src/kanban-gateway.js').ChangeOutcome }} [given]
 */
function harness({ href = 'https://yw.example.com/ui/kanban', change = { kind: 'ok', body: {} } } = {}) {
  /** @type {((answer: ReadOutcome<import('../src/kanban-cards.js').Board>) => void)[]} */
  const boards = [];
  /** @type {{ id: number, answer: (answer: ReadOutcome<import('../src/kanban-item.js').Item>) => void }[]} */
  const items = [];
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  /** The runs whose steps were asked for, with the helper. @type {string[]} */
  const read = [];
  const bar = { href };
  const go = (/** @type {string} */ path) => {
    bar.href = new URL(path, bar.href).href;
  };
  let signedOut = 0;
  const kanban = createKanban({
    gateway: {
      board: () => new Promise((resolve) => boards.push(resolve)),
      item: (id) => new Promise((resolve) => items.push({ id, answer: resolve })),
      steps: ({ run, helper }) => {
        read.push(helper === null ? run : `${run} ${helper}`);
        return new Promise(() => {});
      },
      send: async (one) => {
        sent.push(one);
        return change;
      },
    },
    address: { href: () => bar.href, push: go, replace: go },
    timer: { set: () => 0, clear: () => {} },
    hidden: () => false,
    onSignedOut: () => {
      signedOut += 1;
    },
  });
  return { kanban, boards, items, sent, read, bar, signedOut: () => signedOut };
}

/**
 * @param {readonly import('../src/kanban-cards.js').Card[]} cards
 * @returns {ReadOutcome<import('../src/kanban-cards.js').Board>}
 */
const shown = (cards) => ({ kind: 'ok', value: board(cards) });

/** A board that shows the cards given. @param {readonly import('../src/kanban-cards.js').Card[]} cards @param {Parameters<typeof harness>[0]} [given] */
async function showing(cards, given) {
  const all = harness(given);
  const read = all.kanban.refresh();
  all.boards.shift()?.(shown(cards));
  await read;
  return all;
}

test('an older answer that arrives late does not replace a newer board', async () => {
  const { kanban, boards } = harness();
  kanban.refresh();
  kanban.refresh();
  boards[1]?.(shown([card({ id: 2 })]));
  await settle();
  boards[0]?.(shown([card({ id: 1 })]));
  await settle();
  assert.deepEqual(kanban.state().board?.cards.map((one) => one.id), [2]);
});

test('a read that fails keeps the board last shown and says so, until one succeeds', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  kanban.refresh();
  boards.shift()?.({ kind: 'failed' });
  await settle();
  assert.equal(kanban.state().failed, true);
  assert.equal(kanban.state().board?.cards.length, 1);

  kanban.refresh();
  boards.shift()?.(shown([]));
  await settle();
  assert.equal(kanban.state().failed, false);
});

test('the answer for a window closed or changed meanwhile is not shown', async () => {
  const { kanban, items } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.open(1);
  kanban.open(2);
  items[0]?.answer({ kind: 'missing' });
  await settle();
  assert.deepEqual(kanban.state().opened, { id: 2, session: null, status: 'reading', item: null });
});

test('opening and closing a window goes through the address and keeps the filters', async () => {
  const { kanban, bar } = await showing([card({ id: 1 })], { href: 'https://yw.example.com/ui/kanban?who=me' });
  kanban.open(1);
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban/items/1?who=me');
  kanban.close();
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban?who=me');
  assert.equal(kanban.state().opened, null);
  assert.equal(kanban.state().focus.card, 1, 'the focus goes back to its card');
});

/**
 * An item with the runs named, each the viewer's unless it is Bob's.
 * @param {number} id
 * @param {Readonly<Record<string, 'mine' | 'bobs'>>} runs
 * @returns {ReadOutcome<import('../src/kanban-item.js').Item>}
 */
const withRuns = (id, runs) => ({
  kind: 'ok',
  value: item({
    id,
    runs: Object.entries(runs).map(([run, whose]) => ({
      run,
      holder: whose === 'mine' ? alice : bob,
      mine: whose === 'mine',
      standing: standing(),
      reason: null,
      started: new Date('2026-03-01T10:00:00Z'),
      ended: null,
      steps: whose === 'mine' ? 'kept' : null,
    })),
  }),
});

test('the steps of a run are asked for once its item says that it is the viewer’s', async () => {
  const { kanban, items, read } = harness({ href: 'https://yw.example.com/ui/kanban/items/1/runs/r-1/agents/h-1' });
  kanban.refresh();
  assert.deepEqual(read, []);
  items[0]?.answer(withRuns(1, { 'r-1': 'mine', 'r-2': 'bobs' }));
  await settle();
  assert.deepEqual(read, ['r-1 h-1']);
  assert.equal(kanban.state().feed?.status, 'reading');

  kanban.open(1, { run: 'r-2', helper: null });
  assert.equal(kanban.state().feed, null);
  assert.deepEqual(read, ['r-1 h-1'], 'another member’s are never asked for');
});

test('a window that turns to a run and back keeps the item it read', async () => {
  const { kanban, items, bar } = await showing([card({ id: 1 })]);
  kanban.open(1);
  items[0]?.answer(withRuns(1, { 'r-1': 'mine' }));
  await settle();
  kanban.open(1, { run: 'r-1', helper: null });
  assert.equal(kanban.state().opened?.item?.id, 1);
  assert.equal(bar.href, 'https://yw.example.com/ui/kanban/items/1/runs/r-1');

  bar.href = 'https://yw.example.com/ui/kanban/items/1';
  kanban.showAddress();
  assert.equal(kanban.state().opened?.session, null);
  assert.equal(kanban.state().opened?.item?.id, 1);
  assert.equal(kanban.state().feed, null);
});

test('going back in the browser closes the window it opened', async () => {
  const { kanban, bar } = await showing([card({ id: 1 })]);
  kanban.open(1);
  bar.href = 'https://yw.example.com/ui/kanban';
  await kanban.showAddress();
  assert.equal(kanban.state().opened, null);
});

test('going back to an item closes the form that lay over the board, which keeps what was typed', async () => {
  const { kanban, bar, items } = await showing([card({ id: 1 })]);
  kanban.ask('new', null);
  kanban.keep('new', null, [['title', 'Export orders']]);
  bar.href = 'https://yw.example.com/ui/kanban/items/1';
  kanban.showAddress();
  assert.equal(items.at(-1)?.id, 1);
  assert.equal(kanban.state().asked, null);
  assert.deepEqual(kanban.draft('new', null), [['title', 'Export orders']]);
});

test('a card put where it can go asks first; elsewhere it stays and says why', async () => {
  const { kanban, sent } = await showing([card({ id: 1 }), card({ id: 2, column: 'working', claim: claim() })]);
  kanban.move(1, 'working');
  assert.deepEqual(kanban.state().asked, { ask: 'claim', id: 1, pick: '' });

  kanban.move(2, 'history');
  assert.equal(kanban.state().asked, null);
  assert.match(kanban.state().refused?.why ?? '', /yw never merges for you/);
  assert.deepEqual(sent, [], 'a move alone sends nothing');
});

test('the place a card is dropped at means its place in the queue, and nothing to any other request', async () => {
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2, column: 'waiting', reasons: [held(true)] })]);
  kanban.move(1, 'ready', 'before:5');
  assert.deepEqual(kanban.state().asked, { ask: 'reorder', id: 1, pick: 'before:5' });

  kanban.move(2, 'ready', 'end');
  assert.deepEqual(kanban.state().asked, { ask: 'lift', id: 2, pick: '3' }, 'the hold it lifts is settled when the form opens');
});

test('the similar items answered about stay when the server names another, or refuses for another reason', async () => {
  const first = { id: 4, title: 'Export orders' };
  const second = { id: 5, title: 'Export invoices' };
  const refusing = (/** @type {Record<string, unknown>} */ details) =>
    showing([], { change: { kind: 'refused', code: 'similar_items_need_answers', message: 'Say how.', details } });

  const another = await refusing({ similar: [second] });
  const asked = await another.kanban.send('new', null, filledWith([['title', 'Export'], ['answer-4', 'differs']]), [first]);
  assert.deepEqual(asked.kind === 'refused' && asked.similar, [first, second]);

  const same = await refusing({ similar: [first] });
  const again = await same.kanban.send('new', null, filledWith([['title', 'Export']]), [first]);
  assert.deepEqual(again.kind === 'refused' && again.similar, [first], 'an item is asked about once');

  const other = await refusing({});
  const kept = await other.kanban.send('new', null, filledWith([['title', '']]), [first]);
  assert.deepEqual(kept.kind === 'refused' && kept.similar, [first]);
});

test('the items to answer about go with the text they are about when it is cancelled, before the answer or after it', async () => {
  const similar = { similar: [{ id: 4, title: 'Export orders' }] };
  const { kanban } = await showing([], { change: { kind: 'refused', code: 'similar_items_need_answers', message: 'Say how.', details: similar } });
  const sending = () => {
    kanban.keep('new', null, [['title', 'Export']]);
    return kanban.send('new', null, filledWith([['title', 'Export']]), []);
  };
  await sending();
  assert.deepEqual(kanban.progress('new', null).refusal?.similar, similar.similar, 'a form closed and opened again asks about them');
  kanban.forget('new', null);
  assert.deepEqual(kanban.progress('new', null).refusal?.similar ?? [], []);

  const again = sending();
  kanban.forget('new', null);
  await again;
  assert.deepEqual(kanban.progress('new', null).refusal?.similar, []);
});

test('a change shows once the server made it and the board was read again', async () => {
  const { kanban, boards } = await showing([card({ id: 1, column: 'working', claim: claim() })]);
  kanban.move(1, 'ready');
  const sending = kanban.send('release', { id: 1, label: '#1' }, NOTHING, []);
  await settle();
  assert.equal(kanban.state().board?.cards[0]?.column, 'working', 'nothing is shown as done before');

  boards.shift()?.(shown([card({ id: 1 })]));
  assert.equal((await sending).kind, 'done');
  assert.equal(kanban.state().board?.cards[0]?.column, 'ready');
  assert.equal(kanban.state().said, '#1 is free.');
  assert.equal(kanban.state().asked, null, 'its form is closed');
  assert.equal(kanban.state().focus.card, 1);
});

test('a form opened while the last change was read back stays open', async () => {
  const { kanban, boards } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.move(1, 'working');
  const sending = kanban.send('claim', { id: 1, label: '#1' }, NOTHING, []);
  await settle();
  kanban.ask('hold', 2);
  boards.shift()?.(shown([]));
  await sending;
  assert.deepEqual(kanban.state().asked, { ask: 'hold', id: 2, pick: '' });
});

test('a form closed unsent gives the focus back to the card it was about', async () => {
  const { kanban } = await showing([card({ id: 1 })]);
  kanban.move(1, 'working');
  kanban.dismiss();
  assert.equal(kanban.state().asked, null);
  assert.equal(kanban.state().focus.card, 1);

  const { turn } = kanban.state().focus;
  kanban.ask('new', null);
  kanban.dismiss();
  assert.equal(kanban.state().focus.turn, turn, 'a form about no card leaves the focus to the page');
});

test('a change made without a dialog, or after its dialog was closed, moves no focus', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  const { turn } = kanban.state().focus;
  const noting = kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  await noting;
  assert.equal(kanban.state().focus.turn, turn);
});

test('a change without an answer is not called done, and the board is read to see', async () => {
  const { kanban, boards, sent } = await showing([card({ id: 1 })], { change: { kind: 'unknown' } });
  const answer = await kanban.send('release', { id: 1, label: '#1' }, NOTHING, []);
  assert.equal(answer.kind, 'refused');
  assert.match(answer.kind === 'refused' ? answer.why : '', /may or may not be done/);
  assert.equal(sent.length, 1);
  assert.equal(boards.length, 1);
});

test('a form that changes nothing is not sent', async () => {
  const { kanban, sent } = await showing([card({ id: 1 })]);
  const fields = { title: 'A', summary: '', priority: 2, severity: null, module: null, environment: null, workType: null };
  const answer = await kanban.send('edit', { id: 1, label: '#1', fields }, filledWith([['title', 'A'], ['priority', '2']]), []);
  assert.equal(answer.kind, 'refused');
  assert.deepEqual(sent, []);
});

test('what was typed outlives a closed form, a refusal and an answer that never came, and goes once it is made', async () => {
  /** @type {[string, string][]} */
  const typed = [['text', 'See the log'], ['publish', 'yes']];
  for (const change of /** @type {import('../src/kanban-gateway.js').ChangeOutcome[]} */ ([
    { kind: 'refused', code: 'too_long', message: 'Too long.', details: {} },
    { kind: 'unknown' },
  ])) {
    const { kanban, boards } = await showing([card({ id: 1 })], { change });
    kanban.keep('note', 1, typed);
    const sending = kanban.send('note', { id: 1, label: '#1' }, filledWith(typed), []);
    await settle();
    boards.shift()?.(shown([]));
    await sending;
    assert.deepEqual(kanban.draft('note', 1), typed, change.kind);
    assert.deepEqual(kanban.draft('note', 2), [], 'it belongs to its item alone');
  }

  const made = await showing([card({ id: 1 })]);
  made.kanban.keep('note', 1, typed);
  const sending = made.kanban.send('note', { id: 1, label: '#1' }, filledWith(typed), []);
  await settle();
  made.boards.shift()?.(shown([]));
  await sending;
  assert.deepEqual(made.kanban.draft('note', 1), []);
});

test('a request is on its way until the board was read again, and every form of it is told how it went', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  const sending = kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  await settle();
  assert.deepEqual(kanban.progress('note', 1), { sending: true, refusal: null, done: 0 });
  assert.equal(kanban.progress('note', 2).sending, false, 'it is about its item alone');
  boards.shift()?.(shown([card({ id: 1 })]));
  await sending;
  assert.deepEqual(kanban.progress('note', 1), { sending: false, refusal: null, done: 1 });

  const refused = await showing([card({ id: 1 })], { change: { kind: 'refused', code: 'too_long', message: 'Too long.', details: {} } });
  await refused.kanban.send('note', { id: 1, label: '#1' }, filledWith([['text', 'See the log']]), []);
  assert.deepEqual(refused.kanban.progress('note', 1), { sending: false, refusal: { why: 'Too long.', similar: [] }, done: 0 });
});

test('a dialog closed and opened again is about the request on its way and closes with it, unless it lifts another hold', async () => {
  for (const { first, again, same } of [{ first: '', again: '1', same: true }, { first: '1', again: '2', same: false }]) {
    const { kanban, boards } = await showing([
      card({ id: 7, column: 'waiting', reasons: [held(true, { id: 1 }), held(true, { id: 2 })] }),
    ]);
    kanban.ask('lift', 7, first);
    const sending = kanban.send(
      'lift',
      { id: 7, label: '#7' },
      filledWith([['hold', '1'], ['reason', 'Decided']]),
      [],
      kanban.state().asked?.pick,
    );
    kanban.dismiss();
    kanban.ask('lift', 7, again);
    await settle();
    assert.equal(kanban.progress('lift', 7, again).sending, same, `hold ${again}`);
    boards.shift()?.(shown([]));
    await sending;
    assert.equal(kanban.state().asked === null, same, `hold ${again}`);
  }
});

test('a card dropped again while its last move is on its way waits for it, and is asked about its place unless it was sent there', async () => {
  for (const { first, sent, again, asked } of [
    { first: '', sent: 'top', again: 'before:5', asked: true },
    { first: 'before:5', sent: 'top', again: 'before:5', asked: true },
    { first: '', sent: 'before:5', again: 'before:5', asked: false },
    { first: 'end', sent: 'after:9', again: 'end', asked: false },
    { first: '', sent: 'top', again: '', asked: false },
  ]) {
    const { kanban, boards } = await showing([card({ id: 1 })]);
    kanban.ask('reorder', 1, first);
    const sending = kanban.send('reorder', { id: 1, label: '#1' }, filledWith([['place', sent], ['reason', 'Urgent']]), [], first);
    kanban.dismiss();
    kanban.move(1, 'ready', again);
    await settle();
    assert.equal(kanban.progress('reorder', 1, again).sending, true);
    boards.shift()?.(shown([card({ id: 1 })]));
    await sending;
    assert.equal(kanban.progress('reorder', 1, again).sending, false);
    assert.equal(kanban.state().asked?.pick, asked ? again : undefined, `dropped at ${again}, sent to ${sent}`);
  }
});

test('the form of a move closes once the move is made, also when another place was chosen in it', async () => {
  const { kanban, boards } = await showing([card({ id: 1 })]);
  kanban.move(1, 'ready', 'before:5');
  const sending = kanban.send('reorder', { id: 1, label: '#1' }, filledWith([['place', 'top'], ['reason', 'Urgent']]), [], 'before:5');
  await settle();
  boards.shift()?.(shown([card({ id: 1 })]));
  await sending;
  assert.equal(kanban.state().asked, null);
});

test('an ended session stops the board and is told once to the page', async () => {
  const { kanban, boards, signedOut } = await showing([card({ id: 1 })]);
  kanban.refresh();
  boards.shift()?.({ kind: 'signed-out' });
  await settle();
  assert.equal(kanban.state().stream, 'ended');
  assert.equal(signedOut(), 1);
});
