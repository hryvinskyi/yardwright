import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { settle, showing, shown } from './kanban-harness.js';
import { RUN, card, claim, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

const HELD = card({ id: 1, column: 'review', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
const SUBJECT = { id: 1, label: '#1' };
const PICK = `${RUN} turn 4`;

/** @type {ChangeOutcome} */
const DONE = { kind: 'ok', body: { order: { host: 'alice-mac' } } };
/** @type {ChangeOutcome} */
const DEAF = { kind: 'refused', code: 'nobody_listens', message: 'alice-mac does not listen', details: {} };

/**
 * A board with the form open, over a server that gives these answers in turn.
 * @param {boolean} goesOn whether the pull request waits, so that the run is to go on at once
 * @param {...(ChangeOutcome | ((kanban: ReturnType<typeof import('../src/kanban-store.js').createKanban>) => ChangeOutcome))} answers
 */
async function goingBack(goesOn, ...answers) {
  const all = await showing([HELD], {
    change: () => {
      const answer = answers.shift() ?? DONE;
      return typeof answer === 'function' ? answer(all.kanban) : answer;
    },
  });
  all.kanban.ask('go-back', 1, PICK);
  await settle();
  const filled = filledWith([['run', RUN], ['to', 'turn 4'], ['text', 'Round once.'], ...(goesOn ? [/** @type {const} */ (['goes_on', 'yes'])] : [])]);
  /** Answers every read of the board until a sending is over. @param {ReturnType<typeof all.kanban.send>} sending */
  const over = async (sending) => {
    for (let turn = 0; turn < 5; turn += 1) {
      await settle();
      all.boards.splice(0).forEach((answer) => answer(shown([HELD])));
    }
    return sending;
  };
  return { ...all, over, answer: await over(all.kanban.send('go-back', SUBJECT, filled, [], PICK)) };
}

/** @param {readonly import('../src/kanban-gateway.js').Change[]} sent */
const paths = (sent) => sent.map(({ method, path }) => `${method} ${path}`);
const REQUEST = `PUT /runs/${RUN}/words`;
const GO_ON = 'POST /run-orders';

test('one press sends a run back and has it go on while its pull request waits, and only sends it back while it works', async () => {
  const waits = await goingBack(true);
  assert.deepEqual([waits.answer.kind, paths(waits.sent), waits.kanban.state().asked], ['done', [REQUEST, GO_ON], null]);
  assert.deepEqual(waits.sent[1]?.body, { kind: 'resume', run: RUN });
  const works = await goingBack(false);
  assert.deepEqual([works.answer.kind, paths(works.sent), works.kanban.state().asked], ['done', [REQUEST], null]);
});

test('when the words are there and the run did not go on, the form stays, and only that is sent again', async () => {
  const { kanban, sent, over, answer } = await goingBack(true, DONE, DEAF);
  assert.equal(answer.kind === 'refused' && answer.why, 'alice-mac does not listen');
  assert.equal(kanban.state().asked?.ask, 'go-back');
  assert.equal(kanban.progress('go-back', 1, PICK).done, 1);
  assert.equal(kanban.progress('resume', 1, RUN).refusal?.why, 'alice-mac does not listen');

  await over(kanban.send('resume', SUBJECT, filledWith([['run', RUN]]), [], RUN));
  assert.deepEqual(paths(sent), [REQUEST, GO_ON, GO_ON]);
  assert.equal(kanban.state().asked, null);
});

test('a form about another place, opened before the run is told to go on, stays open once it is', async () => {
  const elsewhere = `${RUN} turn 2`;
  const { kanban, sent, answer } = await goingBack(true, (board) => {
    board.ask('go-back', 1, elsewhere);
    return DONE;
  });
  assert.deepEqual([answer.kind, paths(sent)], ['done', [REQUEST, GO_ON]]);
  assert.equal(kanban.state().asked?.pick, elsewhere);
});

/** @type {[string, string, RegExp][]} */
const REFUSED = [
  ['a place that is not named any more', 'run_turn_unknown', /^The run does not name this place any more/],
  ['files that work of others came into', 'run_files_moved', /^Work of others came into the branch since, or its base was written anew\..*without the files/],
];

for (const [what, code, says] of REFUSED) {
  test(`a refusal is worded, and what was typed stays: ${what}`, async () => {
    const { kanban, sent, answer } = await goingBack(true, { ...DEAF, code });
    assert.match(answer.kind === 'refused' ? answer.why : '', says);
    assert.deepEqual(paths(sent), [REQUEST]);
    assert.equal(kanban.state().asked?.pick, PICK);
  });
}
