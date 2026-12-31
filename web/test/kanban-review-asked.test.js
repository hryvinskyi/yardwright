import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { settle, showing, shown } from './kanban-harness.js';
import { RUN, card, claim, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

const WITH_ITS_PERSON = card({ id: 1, column: 'review', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
const SUBJECT = { id: 1, label: '#1' };
const FILLED = filledWith([['run', RUN], ['text', 'Look at the totals.'], ['reviewer', 'careful']]);

/** @type {ChangeOutcome} */
const DONE = { kind: 'ok', body: { order: { host: 'alice-mac' } } };
/** @type {ChangeOutcome} */
const DEAF = { kind: 'refused', code: 'nobody_listens', message: 'alice-mac does not listen', details: {} };

/** A board with the form open, over a server that gives these answers in turn. @param {...ChangeOutcome} answers */
async function asking(...answers) {
  const all = await showing([WITH_ITS_PERSON], { change: () => answers.shift() ?? DONE });
  all.kanban.ask('ask-review', 1, RUN);
  await settle();
  /** Answers every read of the board until a sending is over. @param {ReturnType<typeof all.kanban.send>} sending */
  const over = async (sending) => {
    for (let turn = 0; turn < 5; turn += 1) {
      await settle();
      all.boards.splice(0).forEach((answer) => answer(shown([WITH_ITS_PERSON])));
    }
    return sending;
  };
  const send = () => over(all.kanban.send('ask-review', SUBJECT, FILLED, [], RUN));
  return { ...all, over, send };
}

/** @param {readonly import('../src/kanban-gateway.js').Change[]} sent */
const paths = (sent) => sent.map(({ method, path }) => `${method} ${path}`);
const REQUEST = `PUT /runs/${RUN}/words`;
const GO_ON = 'POST /run-orders';

test('one press asks for the review and has the run go on, in this order, and closes the form', async () => {
  const { kanban, sent, send } = await asking();
  assert.equal((await send()).kind, 'done');
  assert.deepEqual(paths(sent), [REQUEST, GO_ON]);
  assert.deepEqual(sent[1]?.body, { kind: 'resume', run: RUN });
  assert.equal(kanban.state().asked, null);
});

test('a request that was refused has nothing go on, and its form stays', async () => {
  const { kanban, sent, send } = await asking({ ...DEAF, code: 'run_not_waiting' });
  assert.equal((await send()).kind, 'refused');
  assert.deepEqual(paths(sent), [REQUEST]);
  assert.equal(kanban.state().asked?.ask, 'ask-review');
});

test('when the request is there and the run did not go on, the form stays, and only that is sent again', async () => {
  const { kanban, sent, over, send } = await asking(DONE, DEAF);
  const answer = await send();
  assert.equal(answer.kind === 'refused' && answer.why, 'alice-mac does not listen');
  assert.equal(kanban.state().asked?.ask, 'ask-review');
  assert.equal(kanban.progress('ask-review', 1, RUN).done, 1);

  await over(kanban.send('resume', SUBJECT, filledWith([['run', RUN]]), [], RUN));
  assert.deepEqual(paths(sent), [REQUEST, GO_ON, GO_ON]);
  assert.equal(kanban.state().asked, null);
});

test('a request without an answer goes again as it was under the same key', async () => {
  const { sent, send } = await asking({ kind: 'unknown' });
  await send();
  await send();
  assert.deepEqual(paths(sent), [REQUEST, REQUEST, GO_ON]);
  assert.equal(typeof sent[0]?.body?.key, 'string');
  assert.equal(sent[1]?.body?.key, sent[0]?.body?.key);
});
