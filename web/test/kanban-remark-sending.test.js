// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createRemarkBox } from '../src/kanban-remark-box.js';
import { createRemarkSending, outlookOf } from '../src/kanban-remark-sending.js';
import { LONGEST } from '../src/kanban-words.js';
import { tab } from './kanban-harness.js';
import { standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-remarks.js').Remark} Remark */
/** @typedef {import('../src/kanban-sending.js').Sent} Sent */

/** @param {string} text @param {number} [line] @returns {Remark} */
const remark = (text, line = 3) => ({ kind: 'line', path: 'src/fees.rs', side: 'now', line, quote: 'total', text, commit: '4ead' });

/** @param {Partial<Parameters<typeof outlookOf>[0]>} [over] */
const outlook = (over = {}) => outlookOf({
  run: { standing: standing(), ended: null }, claim: 'stands', words: null, remarks: [remark('Round it up.')], paths: ['src/fees.rs'], going: null, refused: '', ...over,
});

const OWN = outlook().text;
const WAITS = { key: 'w-1', text: 'Keep the button.', taken: false, forReviewer: null };

test('remarks are added to what waits for the agent, and take its place', () => {
  const { text, insteadOf, note, canGo } = outlook({ words: WAITS });
  assert.deepEqual({ text, insteadOf, canGo }, { text: `Keep the button.\n\n${OWN}`, insteadOf: 'w-1', canGo: true });
  assert.match(note, /hears what already waits for it first/);
  assert.equal(outlook().note, '');
});

test('a message that is too long is not sent, and says by how much', () => {
  const room = LONGEST - Array.from(OWN).length;
  /** @param {number} more */
  const longer = (more) => outlook({ remarks: [remark(`Round it up.${'x'.repeat(room + more)}`)] });
  assert.deepEqual([longer(0).canGo, longer(0).why], [true, '']);
  assert.equal(longer(1).canGo, false);
  assert.match(longer(1).why, /^This is 1 character longer/);
  const besideWords = outlook({ words: WAITS, remarks: [remark(`Round it up.${'x'.repeat(room)}`)] });
  assert.match(besideWords.why, /^This is 18 characters longer/, 'what waits counts too');
});

test('remarks wait while the agent hears nothing, and are put away once it never will', () => {
  const asks = outlook({ run: { standing: standing({ state: 'waiting_for_answer' }), ended: null } });
  assert.deepEqual([asks.canGo, asks.isOver], [false, false]);
  assert.match(asks.why, /waits for an answer/);
  const taken = outlook({ words: { ...WAITS, taken: true } });
  assert.deepEqual([taken.canGo, taken.isOver, taken.note], [false, false, '']);
  const over = outlook({ run: { standing: standing({ state: 'merged' }), ended: new Date(0) }, refused: 'No answer came.' });
  assert.deepEqual([over.canGo, over.isOver], [false, true]);
  assert.match(over.why, /The run ended/);
  const left = outlook({ run: { standing: standing({ state: 'waiting_for_person' }), ended: null }, claim: 'lost' });
  assert.deepEqual([left.canGo, left.isOver, left.note], [false, true, '']);
  assert.match(left.why, /has no claim on the item/);
});

test('a run that rests says that its agent hears remarks once it goes on', () => {
  const { note, canGo } = outlook({ run: { standing: standing({ state: 'waiting_for_person' }), ended: null } });
  assert.equal(canGo, true);
  assert.match(note, /once you have the run go on/);
});

test('a message without an answer goes again as it was, whatever waits by then', () => {
  const going = { key: '1', text: OWN, insteadOf: '' };
  const { text, insteadOf } = outlook({ words: { ...WAITS, text: OWN }, going });
  assert.deepEqual({ text, insteadOf }, { text: OWN, insteadOf: '' });
});

/** Remarks on a run and a server whose answers the test gives. @param {(sent: number) => Sent} answer */
function sending(answer) {
  const kept = tab();
  const storage = () => kept;
  /** @type {string[]} */
  const keys = [];
  let named = 0;
  const open = () => {
    const box = createRemarkBox({ storage, redraw: () => {} });
    const sender = createRemarkSending({
      box,
      send: async (_ask, _subject, filled) => {
        keys.push(filled.text('key'));
        return answer(keys.length);
      },
      newKey: () => {
        named += 1;
        return String(named);
      },
      redraw: () => {},
    });
    return { box, say: () => sender.say({ id: 1, label: '#1' }, 'r-1', { text: OWN, insteadOf: '' }), why: () => sender.why('r-1') };
  };
  const page = open();
  page.box.write('r-1', remark('Round it up.'));
  page.box.keep('r-1');
  return { page, open, keys };
}

/** @type {Sent} */
const LOST = { kind: 'refused', end: 'lost', why: 'No answer came.', similar: [] };
/** @type {Sent} */
const REFUSED = { kind: 'refused', end: 'refused', why: 'Something else waits.', similar: [] };
/** @type {Sent} */
const UNSENT = { kind: 'refused', end: 'unsent', why: 'There was no connection.', similar: [] };
/** @type {Sent} */
const DONE = { kind: 'done', body: {} };

test('remarks whose answer was lost go again under the same key, after a reload too', async () => {
  const { page, open, keys } = sending((sent) => (sent < 3 ? LOST : DONE));
  await page.say();
  assert.equal(page.why(), 'No answer came.');
  await page.say();
  const reloaded = open();
  await reloaded.say();
  assert.deepEqual(keys, ['1', '1', '1']);
  assert.deepEqual(reloaded.box.of('r-1'), []);
});

test('remarks whose answer was lost keep their key over a try that was not sent', async () => {
  const { page, keys } = sending((sent) => [LOST, UNSENT, DONE][sent - 1] ?? DONE);
  await page.say();
  await page.say();
  assert.equal(page.why(), 'There was no connection.');
  await page.say();
  assert.deepEqual(keys, ['1', '1', '1']);
  assert.deepEqual(page.box.of('r-1'), []);
});

test('remarks the server refused, or that are others by now, go under a key of their own', async () => {
  const { page, keys } = sending((sent) => (sent === 1 ? REFUSED : LOST));
  await page.say();
  await page.say();
  page.box.write('r-1', remark('And test it.', 9));
  page.box.keep('r-1');
  await page.say();
  assert.deepEqual(keys, ['1', '2', '3']);
});

test('why remarks were refused is not said of others', async () => {
  const { page } = sending(() => REFUSED);
  await page.say();
  assert.equal(page.why(), 'Something else waits.');
  page.box.write('r-1', remark('And test it.', 9));
  page.box.keep('r-1');
  assert.equal(page.why(), '');
});
