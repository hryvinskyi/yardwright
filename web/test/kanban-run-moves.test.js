import assert from 'node:assert/strict';
import { test } from 'node:test';

import { planMove } from '../src/kanban-moves.js';
import { cardActions } from '../src/kanban-menu.js';
import { mayAsk, mayAskAgain, mayBeginIn, needsViewer, nextSteps } from '../src/kanban-next-steps.js';
import { RUN_STATES, runLabel } from '../src/kanban-runs.js';
import { alice, bob, card, checked, claim, held, order, pullOf, run, standing } from './kanban-sample.js';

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
  for (const kind of /** @type {const} */ (['publish', 'retarget', 'go_on_from'])) {
    assert.deepEqual([mayAsk(published, kind), mayAsk(heldUp, kind)], [true, false], kind);
  }
  assert.equal(mayAsk({ ...atWork, claim: claim({ holder: bob, mine: false }) }, 'stop'), false);
});

test('nothing is asked of the run of a completed item, and what its check left is still lifted', () => {
  const done = { by: alice, at: new Date('2026-03-01T12:00:00Z') };
  for (const state of /** @type {const} */ (['waiting_for_person', 'waiting_for_ci'])) {
    const completed = card({
      column: 'history',
      done,
      run: run({ state }, { tended: 'resting', runner: { holder: alice, mine: true } }),
      qa: checked('QA blocked', { hold: 3 }),
      reasons: [held(true)],
    });
    const asked = /** @type {const} */ (['start', 'stop', 'resume', 'bring_in_base']).filter((kind) => mayAsk(completed, kind));
    assert.deepEqual(asked, [], state);
    assert.deepEqual(nextSteps(completed), [{ label: 'Lift the hold…', request: 'lift' }], state);
  }
  assert.equal(mayAsk(card({ column: 'history', done }), 'start'), false);
});

test('nothing is asked of a run whose claim was released, which is no run that is being made ready either', () => {
  for (const state of /** @type {const} */ (['waiting_for_person', 'waiting_for_answer'])) {
    const released = card({
      column: 'waiting',
      run: run({ state }, { tended: 'resting', runner: { holder: alice, mine: true } }),
      qa: checked('QA blocked', { hold: 3 }),
      reasons: [held(true)],
    });
    const asked = /** @type {const} */ (['start', 'stop', 'resume', 'bring_in_base']).filter((kind) => mayAsk(released, kind));
    assert.deepEqual(asked, [], state);
    const plan = planMove(released, 'working');
    assert.ok(!plan.ok);
    assert.match(plan.why, /waits for a decision/);
  }
});

test('a run nothing works on says so in place of its state, unless it did its part, is over or the machine held it up', () => {
  const words = (/** @type {Parameters<typeof standing>[0]} */ over) => runLabel(standing(over), 'resting').words;
  assert.equal(words({}), 'Nothing works on it now');
  assert.equal(words({ state: 'waiting_for_person' }), 'Pull request to review');
  assert.equal(words({ state: 'stopped' }), 'Run stopped');
  assert.equal(words({ heldUp: true }), 'Held up by the machine');
});

/**
 * An item nobody holds that waits with the answer of a run, under the hold the run left on it.
 * @param {boolean} mine whether the run was the viewer's
 */
const withAnswer = (mine) => card({
  column: 'needs_you',
  run: run({ state: 'answered' }, { runner: { holder: mine ? alice : bob, mine } }),
  reasons: [held(true)],
});

test('an item that waits with the answer of a run has its hold lifted or is dropped, whoever ran it', () => {
  for (const mine of [true, false]) {
    assert.deepEqual(nextSteps(withAnswer(mine)), [
      { label: 'Lift the hold…', request: 'lift' },
      { label: 'Drop it…', request: 'drop' },
    ]);
  }
});

test('such an item waits for the member whose run answered', () => {
  assert.equal(needsViewer(withAnswer(true)), true);
  assert.equal(needsViewer(withAnswer(false)), false);
});

/** @type {[import('../src/kanban-cards.js').ColumnId, string][]} */
const NOT_THERE = [
  ['working', 'Its run answered. Lift the hold to have the item worked on again.'],
  ['review', 'Its run gave an answer and opened no pull request, so there is none to review.'],
  ['qa', 'QA checks finished work, and the run on this item only gave an answer.'],
];

for (const [to, why] of NOT_THERE) {
  test(`an item that waits with an answer is not put into ${to}, and the way on is lifting its hold`, () => {
    const next = { label: 'Lift the hold…', request: 'lift' };
    assert.deepEqual(planMove(withAnswer(true), to), { ok: false, why, next });
  });
}

test('the menu of an item that waits with an answer offers lifting its hold, and dropping it once', () => {
  const nothing = () => {};
  const actions = { ask: nothing, move: nothing, follow: nothing, showMoves: null, movesKey: null, copyLink: nothing };
  const labels = cardActions(withAnswer(true), actions).map(({ label }) => label);
  assert.deepEqual(labels.filter((label) => ['Lift the hold…', 'Drop it…'].includes(label)), ['Lift the hold…', 'Drop it…']);
});

const pulls = [pullOf('acme/widgets#12')];
const twelve = { number: 12, path: 'acme/widgets' };
const inReview = card({ column: 'review', claim: claim(), pulls });

/** @type {[string, Card, boolean][]} */
const AT_A_PULL = [
  ['of an item nobody holds', card({ pulls }), true],
  ['that the viewer has in review themselves', inReview, true],
  ['whose claim is in work again', card({ ...inReview, column: 'working' }), false],
  ['a run of theirs left to them', card({ ...published, pulls }), false],
  ['a run went on in under their own claim', card({ ...inReview, run: run({ state: 'waiting_for_person' }) }), false],
  ['under the claim of another member', card({ ...inReview, claim: claim({ holder: bob, mine: false }) }), false],
];

for (const [what, on, may] of AT_A_PULL) {
  test(`agents ${may ? 'may' : 'may not'} be given a pull request ${what}`, () => {
    assert.equal(mayBeginIn(on, twelve), may);
  });
}

test('a claim lets agents into the pull request it has in review, and into no other', () => {
  assert.equal(mayBeginIn(inReview, { ...twelve, number: 13 }), false);
});

test('a start that came to nothing is asked for again under a claim the viewer made by hand only in the pull request which that has in review', () => {
  const start = (/** @type {import('../src/kanban-began.js').Began['from']} */ from) => order({
    standing: 'refused', asked: { base: null, profile: null, from, pipeline: null, branch: null, opens: null },
  });
  const inTwelve = start({ kind: 'pull', pr: 'acme/widgets#12', way: 'go_on' });
  assert.equal(mayAskAgain(inReview, inTwelve), true);
  assert.equal(mayAskAgain(inReview, start(null)), false);
  assert.equal(mayAskAgain(card({ pulls }), start(null)), true, 'nobody holds the item');
  assert.equal(mayAskAgain(card({ ...inReview, run: run({ state: 'stopped' }) }), inTwelve), true, 'an earlier run is over');
});
