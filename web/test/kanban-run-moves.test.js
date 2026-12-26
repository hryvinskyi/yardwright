import assert from 'node:assert/strict';
import { test } from 'node:test';

import { planMove } from '../src/kanban-moves.js';
import { mayAsk, nextSteps } from '../src/kanban-next-steps.js';
import { RUN_STATES, runLabel } from '../src/kanban-runs.js';
import { bob, card, claim, held, run, standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-cards.js').Card} Card */

const byRun = claim({ byRun: true });

/** @param {Parameters<typeof run>} of */
const working = (...of) => card({ column: 'working', claim: byRun, run: run(...of) });

const atWork = working();
const nameless = card({ column: 'working', claim: byRun });
const resting = working({}, { tended: 'resting' });
const heldUp = card({ column: 'needs_you', claim: byRun, run: run({ heldUp: true }) });
const heldUpLong = card({ ...heldUp, claim: claim({ byRun: true, silent: true }) });
const restingAtChecks = card({ column: 'checks', claim: byRun, run: run({ state: 'checking' }, { tended: 'resting' }) });
const silent = card({ column: 'checks', claim: claim({ byRun: true, silent: true }), run: run({ state: 'checking' }) });
const publishing = card({ column: 'review', claim: byRun, run: run({ state: 'publishing' }) });
const published = card({ column: 'needs_you', claim: byRun, run: run({ state: 'waiting_for_person' }) });
const answeredLong = card({
  column: 'needs_you',
  claim: claim({ byRun: true, silent: true }),
  run: run({ state: 'waiting_for_answer' }),
  reasons: [held(true, { question: true })],
});

/** @param {boolean} mine */
const preparing = (mine) => card({ run: run({ state: 'preparing' }, { runner: { holder: bob, mine } }) });

/** @type {[string, Card][]} */
const GOES_ON = [
  ['a run the machine held up', heldUp],
  ['a held-up run, however long it was silent', heldUpLong],
  ['a run nothing works on', restingAtChecks],
  ['a silent run whose machine does not say whether it works on it', silent],
];

for (const [what, on] of GOES_ON) {
  test(`${what} goes on when its card is put into Working`, () => {
    const plan = planMove(on, 'working');
    assert.equal(plan.ok && plan.request, 'resume');
  });
}

/** @type {[string, Card, import('../src/kanban-cards.js').ColumnId, RegExp, string | null][]} */
const REFUSED = [
  ['a run at work moves its card by itself, and can be stopped', atWork, 'ready', /moves it by itself/, 'stop'],
  ['a run of which only the claim is known is stopped by a command on its machine', nameless, 'ready', /yw run stop <run>/, null],
  ['a run that has its answer is still at work, however long it waited', answeredLong, 'ready', /moves it by itself/, 'stop'],
  ['a run that opens its pull request cannot be stopped', publishing, 'ready', /cannot be stopped/, null],
  ['a run that left its pull request to people leads to QA', published, 'ready', /left its pull request to you/, 'to-qa'],
  ['an item the viewer’s run is being prepared for is not claimed again', preparing(true), 'working', /being prepared/, 'stop'],
];

for (const [name, from, to, why, next] of REFUSED) {
  test(name, () => {
    const plan = planMove(from, to);
    assert.ok(!plan.ok);
    assert.match(plan.why, why);
    const way = plan.next;
    assert.equal(way === null ? null : 'request' in way ? way.request : way.link.href, next);
  });
}

test('the next steps with a run are going on with it when it stands still, and stopping it last', () => {
  const steps = (/** @type {Card} */ one) => nextSteps(one).map((step) => ('request' in step ? step.request : step.link.href));

  assert.deepEqual(steps(atWork), ['stop']);
  assert.deepEqual(steps(resting), ['resume', 'stop']);
  assert.deepEqual(steps(heldUp), ['resume', 'stop']);
  assert.deepEqual(steps({ ...heldUp, reasons: [held(true)] }), ['lift', 'stop'], 'what a person decides about comes first');
  assert.deepEqual(steps(preparing(true)), ['stop']);
  assert.deepEqual(steps(preparing(false)), ['claim'], 'the run of another is no reason to wait');
  assert.deepEqual(steps(nameless), []);
  assert.deepEqual(steps({ ...atWork, claim: claim({ holder: bob, mine: false }) }), ['/ui/claims/7', 'write']);
});

const STOPPED_BY_HAND = ['preparing', 'implementing', 'checking', 'rechecking', 'reviewing', 'waiting_for_ci', 'waiting_for_answer'];

for (const state of RUN_STATES) {
  const can = STOPPED_BY_HAND.includes(state);
  test(`a run ${can ? 'can' : 'cannot'} be stopped when it is “${state}”`, () => {
    assert.equal(mayAsk(working({ state }), 'stop'), can);
  });
}

test('a request that came to nothing can be made again only where it can work', () => {
  assert.equal(mayAsk(card(), 'start'), true);
  assert.equal(mayAsk(card({ column: 'waiting', reasons: [held(true)] }), 'start'), false);
  assert.equal(mayAsk(card({ column: 'working', claim: claim() }), 'start'), false);
  assert.equal(mayAsk(preparing(true), 'start'), false);
  assert.equal(mayAsk(heldUp, 'resume'), true);
  assert.equal(mayAsk(atWork, 'resume'), false);
  assert.equal(mayAsk(published, 'bring_in_base'), true);
  assert.equal(mayAsk(heldUp, 'bring_in_base'), false);
  assert.equal(mayAsk({ ...atWork, claim: claim({ holder: bob, mine: false }) }, 'stop'), false);
});

test('a run nothing works on says so in place of its state, unless it did its part, is over or the machine held it up', () => {
  const words = (/** @type {Parameters<typeof standing>[0]} */ over) => runLabel(standing(over), 'resting').words;
  assert.equal(words({}), 'Nothing works on it now');
  assert.equal(words({ state: 'waiting_for_person' }), 'Pull request to review');
  assert.equal(words({ state: 'stopped' }), 'Run stopped');
  assert.equal(words({ heldUp: true }), 'Held up by the machine');
});
