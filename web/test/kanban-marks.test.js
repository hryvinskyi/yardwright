import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { NO_FILTER } from '../src/kanban-filter.js';
import { NO_MARKS, allOf, stretched, toggled } from '../src/kanban-marks.js';
import { showing, shown, settle } from './kanban-harness.js';
import { bob, card, claim, ticket } from './kanban-sample.js';

/** Places of cards drawn one under another, each named by its item. @param {...number} ids */
const drawn = (...ids) => ids.map((id) => ({ key: String(id), id }));

/** What is marked, in order. @param {import('../src/kanban-marks.js').Marks} marks */
const marked = ({ ids }) => [...ids].sort((a, b) => a - b);

/** Marks one card after another, each on its own. @param {...number} ids */
const each = (...ids) => drawn(...ids).reduce(toggled, NO_MARKS);

test('a mark comes and goes, and the others stay', () => {
  assert.deepEqual(marked(each(1, 3)), [1, 3]);
  assert.deepEqual(marked(each(1, 3, 1)), [3]);
});

test('a range grows from the card it began at, and gets shorter on the way back', () => {
  const places = drawn(1, 2, 3, 4, 5);
  const down = stretched(NO_MARKS, places, '2', '3');
  assert.deepEqual(marked(down), [2, 3]);
  const further = stretched(down, places, '3', '4');
  assert.deepEqual(marked(further), [2, 3, 4]);
  const back = stretched(further, places, '4', '3');
  assert.deepEqual(marked(back), [2, 3]);
  const over = stretched(stretched(back, places, '3', '2'), places, '2', '1');
  assert.deepEqual(marked(over), [1, 2], 'it turns round at the card it began at');
});

test('a card marked before a range came over it stays marked when the range gets shorter', () => {
  const places = drawn(1, 2, 3, 4);
  const over = stretched(stretched(each(3), places, '1', '3'), places, '3', '4');
  const back = stretched(stretched(over, places, '4', '3'), places, '3', '2');
  assert.deepEqual(marked(back), [1, 2, 3]);
});

test('a range begins anew at the card a person went to since, and the earlier marks stay', () => {
  const places = drawn(1, 2, 3, 4, 5);
  const first = stretched(NO_MARKS, places, '1', '2');
  assert.deepEqual(marked(stretched(first, places, '4', '5')), [1, 2, 4, 5]);
});

test('a range reaches from the card marked last to another of the same column, and to that one alone from elsewhere', () => {
  const last = each(2);
  assert.deepEqual(marked(stretched(last, drawn(1, 2, 3, 4), last.to, '4')), [2, 3, 4]);
  assert.deepEqual(marked(stretched(last, drawn(7, 8, 9), last.to, '9')), [2, 9]);
  const undone = each(2, 2);
  assert.deepEqual(marked(stretched(undone, drawn(1, 2, 3, 4), undone.to, '4')), [4], 'a mark taken away begins no range');
});

test('a range of rows counts the row, not the item, when the item stands in two of them', () => {
  const rows = [{ key: 'api/1', id: 1 }, { key: 'api/2', id: 2 }, { key: 'web/3', id: 3 }, { key: 'web/1', id: 1 }];
  assert.deepEqual(marked(stretched(NO_MARKS, rows, 'web/3', 'web/1')), [1, 3]);
});

test('everything drawn is marked at once, an item in two rows once, beside what was marked and is not drawn now', () => {
  assert.deepEqual(marked(allOf(each(1, 9), [{ key: 'api/1', id: 1 }, { key: 'web/1', id: 1 }, { key: 'web/2', id: 2 }])), [1, 2, 9]);
});

const done = { by: bob, at: new Date('2026-03-01T10:00:00Z') };

test('only what the filters show and nobody finished stays marked', async () => {
  const cards = [card({ id: 1, priority: 0 }), card({ id: 2 }), card({ id: 3 }), card({ id: 4, column: 'history', done })];
  const { kanban, boards } = await showing(cards);
  kanban.markAll(drawn(1, 2, 3, 4));
  assert.deepEqual(marked(kanban.state().marks), [1, 2, 3], 'a finished item is never marked');

  kanban.refresh();
  boards.shift()?.(shown([card({ id: 1, priority: 0 }), card({ id: 2 }), card({ id: 3, column: 'history', done })]));
  await settle();
  assert.deepEqual(marked(kanban.state().marks), [1, 2], 'somebody finished one');

  kanban.narrow({ pri: '0' });
  assert.deepEqual(marked(kanban.state().marks), [1], 'the filter hides one');
  kanban.narrow(NO_FILTER);
  assert.deepEqual(marked(kanban.state().marks), [1], 'and its mark does not come back');
});

test('a range is over once its cards lost their marks by themselves, and Shift marks none of them again', async () => {
  const cards = [card({ id: 1, priority: 0 }), card({ id: 2 }), card({ id: 3 }), card({ id: 4 }), card({ id: 5 })];
  const places = drawn(1, 2, 3, 4, 5);
  const { kanban, boards } = await showing(cards);
  kanban.markTo(places, '3', '1');
  kanban.startTogether('priority');
  const going = kanban.sendTogether(filledWith([['priority', '1'], ['reason', 'It is urgent']]));
  await settle();
  boards.shift()?.(shown(cards));
  await going;
  assert.deepEqual(marked(kanban.state().marks), [], 'all three are done');
  kanban.markTo(places, '5');
  assert.deepEqual(marked(kanban.state().marks), [5]);

  kanban.clearMarks();
  kanban.markTo(places, '3', '1');
  kanban.narrow({ pri: '0' });
  kanban.narrow(NO_FILTER);
  kanban.markTo(places, '4', '3');
  assert.deepEqual(marked(kanban.state().marks), [1, 3, 4], 'the filter took the mark of 2 away');
});

test('a range stays as it is when a card beside it loses its mark, and goes back to its first card when one of its own does', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 }), card({ id: 3 }), card({ id: 4 }), card({ id: 9, column: 'working', claim: claim({ holder: bob, mine: false }) })];
  const places = drawn(1, 2, 3, 4);
  const { kanban, boards } = await showing(cards);
  const finishing = async (/** @type {number} */ id) => {
    kanban.refresh();
    boards.shift()?.(shown(cards.map((one) => (one.id === id ? card({ id, column: 'history', done }) : one))));
    await settle();
  };
  kanban.mark({ key: '9', id: 9 });
  kanban.markTo(places, '3', '1');
  await finishing(9);
  kanban.markTo(places, '2', '3');
  assert.deepEqual(marked(kanban.state().marks), [1, 2], 'it still gets shorter');

  kanban.markTo(places, '3', '2');
  await finishing(2);
  assert.deepEqual(marked(kanban.state().marks), [1, 3]);
  kanban.markTo(places, '4');
  assert.deepEqual(marked(kanban.state().marks), [1, 3, 4], 'Shift and a click reach from the card it began at');
  kanban.clearMarks();
  assert.equal(kanban.state().focus.card, 1);
});

test('a card of a range keeps its mark when somebody takes it to another column and the range goes on, or back', async () => {
  const cards = [card({ id: 1 }), card({ id: 2 }), card({ id: 3 }), card({ id: 4 })];
  const { kanban, boards } = await showing(cards);
  kanban.markTo(drawn(1, 2, 3, 4), '3', '1');
  kanban.refresh();
  boards.shift()?.(shown(cards.map((one) => (one.id === 2 ? card({ id: 2, column: 'working', claim: claim({ holder: bob, mine: false }) }) : one))));
  await settle();
  const left = drawn(1, 3, 4);
  kanban.markTo(left, '4', '3');
  assert.deepEqual(marked(kanban.state().marks), [1, 2, 3, 4]);
  kanban.markTo(left, '3', '4');
  assert.deepEqual(marked(kanban.state().marks), [1, 2, 3]);
});

test('a range goes on past a card that cannot be marked, and gets shorter over it on the way back', async () => {
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2, column: 'history', done }), card({ id: 3 })]);
  const places = drawn(1, 2, 3);
  kanban.arrange({ view: 'list' });
  kanban.markTo(places, '2', '1');
  kanban.markTo(places, '3', '2');
  assert.deepEqual(marked(kanban.state().marks), [1, 3]);
  kanban.markTo(places, '2', '3');
  assert.deepEqual(marked(kanban.state().marks), [1]);
});

test('the marks go from the columns to the list and back, and stay when a card changes its column', async () => {
  const { kanban, boards } = await showing([card({ id: 1 }), card({ id: 2 })]);
  kanban.mark({ key: '1', id: 1 });
  kanban.arrange({ view: 'list' });
  kanban.refresh();
  boards.shift()?.(shown([card({ id: 1, column: 'working', claim: claim({ holder: bob, mine: false }) }), card({ id: 2 })]));
  await settle();
  assert.deepEqual(marked(kanban.state().marks), [1]);
  kanban.arrange({ view: 'board' });
  assert.deepEqual(marked(kanban.state().marks), [1]);
});

test('without its marks the board gives the focus to the card the range began at, or to the one marked last', async () => {
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2 }), card({ id: 3 })]);
  kanban.markTo(drawn(1, 2, 3), '3', '1');
  kanban.clearMarks();
  assert.deepEqual([marked(kanban.state().marks), kanban.state().focus.card], [[], 1]);

  kanban.markAll(drawn(1, 2));
  kanban.clearMarks();
  assert.deepEqual([marked(kanban.state().marks), kanban.state().focus.card], [[], 2]);
});

test('a subtask that is hidden loses its mark, in the list too', async () => {
  /** @type {import('../src/kanban-hidden-parts.js').Hidden} */
  let hidden = new Set();
  const parent = { id: 40, ticket: ticket(40), title: 'Refunds' };
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2, parent })], { hiddenParts: () => hidden });
  kanban.arrange({ view: 'list' });
  kanban.markAll(drawn(1, 2));
  hidden = new Set(['subtasks']);
  kanban.hidingChosen();
  assert.deepEqual(marked(kanban.state().marks), [1]);
});

test('a card of a column that is hidden loses its mark, once the board is shown in columns', async () => {
  /** @type {import('../src/kanban-hidden-columns.js').Hidden} */
  let hidden = new Set();
  const { kanban } = await showing([card({ id: 1 }), card({ id: 2, column: 'checks' }), card({ id: 3, column: 'qa' })], { hiddenColumns: () => hidden });
  kanban.markAll(drawn(1, 2, 3));
  hidden = new Set(['checks']);
  kanban.hidingChosen();
  assert.deepEqual(marked(kanban.state().marks), [1, 3]);

  kanban.arrange({ view: 'list' });
  kanban.markAll(drawn(1, 2, 3));
  assert.deepEqual(marked(kanban.state().marks), [1, 2, 3], 'the list shows every column');
  kanban.arrange({ view: 'board' });
  assert.deepEqual(marked(kanban.state().marks), [1, 3]);
});
