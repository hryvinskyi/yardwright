import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { NO_MARKS } from '../src/kanban-marks.js';
import { actOf, offered, sorted } from '../src/kanban-together.js';
import { settle, showing, shown } from './kanban-harness.js';
import { areaTaken, board, bob, bug, card, claim, held, run, ui } from './kanban-sample.js';

/** @typedef {import('../src/kanban-together.js').ActId} ActId */

const theirs = claim({ holder: bob, mine: false });
const CARDS = {
  open: card(),
  onHold: card({ column: 'waiting', reasons: [held(true)] }),
  blocked: card({ column: 'waiting', reasons: [areaTaken] }),
  asking: card({ column: 'waiting', reasons: [held(true, { question: true })] }),
  mine: card({ column: 'working', claim: claim() }),
  stuck: card({ column: 'needs_you', claim: claim(), reasons: [held(true)] }),
  theirs: card({ column: 'working', claim: theirs }),
  theirsHeld: card({ column: 'needs_you', claim: theirs, reasons: [held(true)] }),
  byRun: card({ column: 'working', claim: claim({ byRun: true }), run: run() }),
  published: card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) }),
  inQa: card({ column: 'qa', claim: theirs }),
};

/**
 * What each action says of each card: `null` where it can be done, or the start of why it is left out.
 * @type {[ActId, Partial<Record<keyof typeof CARDS, RegExp | null>>][]}
 */
const SAYS = [
  ['priority', { open: null, onHold: null, theirs: null, byRun: null, inQa: null }],
  ['hold', { open: null, onHold: null, blocked: null, mine: /^You hold it\. Release it first\.$/, theirs: /^bob holds it\.$/ }],
  ['lift', {
    onHold: null, stuck: null, open: /^Nothing holds it back\.$/, blocked: /^It needs billing, which bob holds\.$/,
    asking: /^A run asked a question there/, theirsHeld: /^bob holds it\.$/,
  }],
  ['release', { mine: null, open: /^Nobody holds it\.$/, theirs: /Ask bob to release it/, byRun: /A run is at work/ }],
  ['to-qa', { mine: null, theirs: null, published: null, open: /nobody has claimed this item/, byRun: /a run is still at work/, inQa: /^QA has it already\.$/ }],
  ['from-qa', { inQa: null, mine: /^It is not in QA\.$/ }],
  ['drop', { open: null, onHold: null, blocked: null, mine: /^You hold it\. Release it first\.$/, theirs: /^bob holds it\.$/ }],
];

for (const [id, says] of SAYS) {
  test(`${id} is done with the cards it can be, and names why another is left out`, () => {
    for (const [name, why] of Object.entries(says)) {
      const { takes, leaves } = sorted(actOf(id), [CARDS[/** @type {keyof typeof CARDS} */ (name)]]);
      if (why === null) {
        assert.equal(takes.length, 1, name);
      } else {
        assert.match(leaves[0]?.why ?? 'it is taken', why, name);
      }
    }
  });
}

test('only what can be done with one of the marked cards is offered, with how many it is done to, and a label once there is one', () => {
  const read = board([card({ id: 1 }), card({ id: 2 }), card({ id: 3, column: 'working', claim: claim() }), card({ id: 4 })]);
  const offers = (/** @type {number[]} */ ids, over = {}) => offered({
    board: { ...read, choices: { ...read.choices, ...over } },
    marks: { ...NO_MARKS, ids: new Set(ids) },
  }).map(({ act, count }) => [act.id, count]);
  assert.deepEqual(offers([1, 2, 3]), [['priority', 3], ['hold', 2], ['release', 1], ['to-qa', 1], ['drop', 2]]);
  assert.deepEqual(offers([3], { labels: [bug] }), [['priority', 1], ['label', 1], ['release', 1], ['to-qa', 1]]);
  assert.deepEqual(offers([]), []);
});

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

/** @type {ChangeOutcome} */
const MADE = { kind: 'ok', body: {} };
/** @type {ChangeOutcome} */
const TAKEN = { kind: 'refused', code: 'item', message: 'bob holds this item.', details: {} };
const reason = filledWith([['reason', 'Not needed']]);

/** What was not done, by item. @param {import('../src/kanban-store.js').Kanban} kanban */
const undone = (kanban) => (kanban.state().together?.undone ?? []).map(({ card: { id }, why }) => [id, why]);

/**
 * A board whose cards are all marked, with the form of an action open.
 * @param {ActId} act
 * @param {readonly import('../src/kanban-cards.js').Card[]} cards
 * @param {(ChangeOutcome | Promise<ChangeOutcome>)[]} [answers] of the server, in turn; the rest are made
 */
async function asking(act, cards, answers = []) {
  /** @type {Promise<ChangeOutcome>[]} */
  const turns = answers.map((answer) => Promise.resolve(answer));
  const all = await showing(cards, { change: () => turns.shift() ?? MADE });
  all.kanban.markAll(cards.map(({ id }) => ({ key: String(id), id })));
  all.kanban.startTogether(act);
  return {
    ...all,
    marked: () => [...all.kanban.state().marks.ids],
    /** Sends the form and answers the board that is read after it. @param {readonly import('../src/kanban-cards.js').Card[]} after */
    async sent_(after, filled = reason) {
      const going = all.kanban.sendTogether(filled);
      await settle();
      all.boards.shift()?.(shown(after));
      await going;
    },
  };
}

test('each item gets a request of its own, in the order of the board, and the form goes once all are made', async () => {
  const [one, two, mine] = [card({ id: 1 }), card({ id: 2 }), card({ id: 3, column: 'working', claim: claim() })];
  const { kanban, sent, marked, sent_ } = await asking('drop', [one, two, mine]);
  await sent_([mine]);
  assert.deepEqual(sent.map(({ method, path, body }) => [method, path, body]), [
    ['POST', '/items/1/drop', { reason: 'Not needed' }],
    ['POST', '/items/2/drop', { reason: 'Not needed' }],
  ]);
  assert.equal(kanban.state().together, null);
  assert.equal(kanban.state().said, '2 items are dropped.');
  assert.deepEqual(marked(), [3], 'what it was not done to stays marked');
});

test('a hold is lifted by its own number on each item, and a priority is set', async () => {
  const lifting = await asking('lift', [
    card({ id: 1, column: 'waiting', reasons: [held(true, { id: 11 })] }),
    card({ id: 2, column: 'waiting', reasons: [held(false, { id: 12 })] }),
  ]);
  await lifting.sent_([]);
  assert.deepEqual(lifting.sent.map(({ path }) => path), ['/items/1/holds/11?reason=Not+needed', '/items/2/holds/12?reason=Not+needed']);

  const ranking = await asking('priority', [card({ id: 1 })]);
  await ranking.sent_([], filledWith([['priority', '0'], ['reason', 'Not needed']]));
  assert.deepEqual(ranking.sent, [{ method: 'PATCH', path: '/items/1', body: { priority: 0, reason: 'Not needed' } }]);
});

test('an item that has the priority asked for is not asked to change, and stays marked with the reason', async () => {
  const { kanban, sent, marked, sent_ } = await asking('priority', [card({ id: 1, priority: 1 }), card({ id: 2, priority: 3 })]);
  await sent_([card({ id: 1, priority: 1 }), card({ id: 2, priority: 1 })], filledWith([['priority', '1'], ['reason', 'It is urgent']]));
  assert.deepEqual(sent.map(({ path }) => path), ['/items/2']);
  assert.deepEqual(undone(kanban), [[1, 'It is P1 already.']]);
  assert.equal(kanban.state().together?.said, '1 item is P1 now. 1 item stays as it was.');
  assert.deepEqual(marked(), [1]);
});

test('a label is added to each item that does not have it, beside those it has', async () => {
  const { kanban, sent, marked, sent_ } = await asking('label', [card({ id: 1, labels: [bug, ui] }), card({ id: 2, labels: [ui] })]);
  await sent_([card({ id: 1, labels: [bug, ui] }), card({ id: 2, labels: [bug, ui] })], filledWith([['label', 'bug'], ['reason', 'Sorted']]));
  assert.deepEqual(sent, [{ method: 'PATCH', path: '/items/2', body: { add_labels: ['bug'], reason: 'Sorted' } }]);
  assert.deepEqual(undone(kanban), [[1, 'It has bug already.']]);
  assert.equal(kanban.state().together?.said, '1 item has bug now. 1 item stays as it was.');
  assert.deepEqual(marked(), [1]);
});

test('the form says which hold of an item is lifted, and how many others stay', () => {
  const says = (/** @type {number} */ holds) => {
    const all = Array.from({ length: holds }, (_, at) => held(true, { id: 11 + at }));
    return actOf('lift').tells?.(card({ column: 'waiting', reasons: all }), '11');
  };
  assert.equal(says(1), 'Needs a person: which rate counts');
  assert.equal(says(2), 'Needs a person: which rate counts (one more hold stays)');
  assert.equal(says(3), 'Needs a person: which rate counts (2 more holds stay)');
});

test('the hold that is lifted is the one that stood there when the form was opened', async () => {
  const before = card({ id: 1, column: 'waiting', reasons: [held(true, { id: 11 })] });
  const { kanban, sent, boards } = await asking('lift', [before, card({ id: 2, column: 'waiting', reasons: [held(true, { id: 12 })] })]);
  kanban.refresh();
  boards.shift()?.(shown([card({ id: 1, column: 'waiting', reasons: [held(true, { id: 99 })] }), card({ id: 2, column: 'waiting', reasons: [held(true, { id: 12 })] })]));
  await settle();
  const { together } = kanban.state();
  const { leaves } = sorted(actOf('lift'), kanban.state().board?.cards ?? [], together?.picks);
  assert.deepEqual(leaves.map(({ why }) => why), ['That hold is gone already.']);
  const going = kanban.sendTogether(reason);
  await settle();
  boards.shift()?.(shown([]));
  await going;
  assert.deepEqual(sent.map(({ path }) => path), ['/items/2/holds/12?reason=Not+needed']);
});

test('a refusal stops nothing: its item stays marked under the form, with the words of the server', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 })];
  const { kanban, sent, marked, sent_ } = await asking('drop', cards, [TAKEN]);
  await sent_([card({ id: 1 })]);
  assert.equal(sent.length, 2);
  assert.deepEqual(marked(), [1]);
  assert.deepEqual(undone(kanban), [[1, 'bob holds this item.']]);
  assert.equal(kanban.state().together?.said, '1 item is dropped. 1 item stays as it was.');
  assert.equal(kanban.state().together?.sending, null, 'it can be sent again');
});

test('a move that somebody made first is told as one that changed nothing', async () => {
  const cards = [card({ id: 1, column: 'working', claim: claim() })];
  const { kanban, sent_ } = await asking('to-qa', cards, [{ kind: 'ok', body: { from: 'ready_for_qa', to: 'ready_for_qa' } }]);
  await sent_(cards);
  assert.deepEqual(undone(kanban), [[1, 'Nothing changed: somebody moved it meanwhile.']]);
});

test('without an answer the rest is not sent, and the item in question says that it may be done', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 }), card({ id: 3 })];
  const { kanban, sent, marked, sent_ } = await asking('drop', cards, [MADE, { kind: 'unknown' }]);
  // It was dropped all the same, so the board shows it among what is over and it has no mark any more.
  await sent_([card({ id: 2, column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } }), card({ id: 3 })]);
  assert.equal(sent.length, 2);
  assert.deepEqual(marked(), [3]);
  const [[lost, words] = [], rest] = undone(kanban);
  assert.equal(lost, 2);
  assert.match(String(words), /may or may not be done/);
  assert.deepEqual(rest, [3, 'Not sent.']);
  assert.match(kanban.state().together?.why ?? '', /The rest were not sent/);
});

test('without a connection nothing more is sent, and no item is said to be in question', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 }), card({ id: 3 })];
  const { kanban, sent, marked, sent_ } = await asking('drop', cards, [MADE, { kind: 'refused', code: 'not_sent', message: 'Nothing was sent.', details: {} }]);
  await sent_([card({ id: 2 }), card({ id: 3 })]);
  assert.equal(sent.length, 2);
  assert.deepEqual(marked(), [2, 3]);
  assert.deepEqual(undone(kanban), [[2, 'Not sent.'], [3, 'Not sent.']]);
  assert.equal(kanban.state().together?.why, 'There was no connection. 2 items were not sent.');
});

test('a session that ends in the middle ends the sending, and nothing is read again', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 })];
  const { kanban, sent, boards, signedOut } = await asking('drop', cards, [{ kind: 'signed-out' }]);
  await kanban.sendTogether(reason);
  assert.equal(sent.length, 1);
  assert.equal(signedOut(), 1);
  assert.equal(boards.length, 0);
  assert.match(kanban.state().together?.why ?? '', /Your session ended/);
});

test('a person stops the sending after the request on its way, and again puts the form away', async () => {
  /** @type {(answer: ChangeOutcome) => void} */
  let answer = () => {};
  const cards = [card({ id: 1 }), card({ id: 2 })];
  const { kanban, sent, boards, marked } = await asking('drop', cards, [new Promise((resolve) => {
    answer = resolve;
  })]);
  const going = kanban.sendTogether(reason);
  await settle();
  assert.deepEqual(kanban.state().together?.sending?.at, 1);
  kanban.endTogether();
  assert.notEqual(kanban.state().together, null, 'the first press stops the sending');
  answer(MADE);
  await settle();
  boards.shift()?.(shown([card({ id: 2 })]));
  await going;
  assert.equal(sent.length, 1);
  assert.match(kanban.state().together?.why ?? '', /Stopped/);
  kanban.endTogether();
  assert.equal(kanban.state().together, null);
  assert.deepEqual(marked(), [2]);
});

test('a form left behind by going to a window ends the sending, and the board says how far it came', async () => {
  /** @type {(answer: ChangeOutcome) => void} */
  let answer = () => {};
  const cards = [card({ id: 1 }), card({ id: 2 })];
  const { kanban, sent, boards, items } = await asking('drop', cards, [new Promise((resolve) => {
    answer = resolve;
  })]);
  const going = kanban.sendTogether(reason);
  await settle();
  kanban.open(2);
  answer(MADE);
  await settle();
  boards.shift()?.(shown([card({ id: 2 })]));
  items.forEach((read) => read.answer({ kind: 'failed' }));
  await going;
  assert.equal(sent.length, 1);
  assert.equal(kanban.state().together, null);
  assert.match(kanban.state().said, /^1 item is dropped\. Stopped/);
});

test('a hold sent again after a lost answer goes under the same key, also after another text, which goes under another', async () => {
  const text = (/** @type {string} */ words) => filledWith([['until', 'needs_person'], ['text', words]]);
  const { sent, sent_ } = await asking('hold', [card({ id: 1 })], [{ kind: 'unknown' }, TAKEN, { kind: 'unknown' }, { kind: 'unknown' }]);
  await sent_([card({ id: 1 })], text('Which rate?'));
  await sent_([card({ id: 1 })], text('Which rate?'));
  await sent_([card({ id: 1 })], text('Which rate?'));
  await sent_([card({ id: 1 })], text('Which tax?'));
  await sent_([], text('Which rate?'));
  const keys = sent.map(({ body }) => body?.key);
  assert.deepEqual([keys[1], keys[2]], [keys[0], keys[0]], 'also after a refusal, as the first may have been made');
  assert.notEqual(keys[3], keys[0]);
  assert.equal(keys[4], keys[0], 'the first text is still the one it may have been held for');
  assert.ok(keys.every((key) => typeof key === 'string'));
});
