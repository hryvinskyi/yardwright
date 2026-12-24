import assert from 'node:assert/strict';
import { test } from 'node:test';

import { holdToLift, needsViewer, nextSteps, planMove, queuePlace } from '../src/kanban-moves.js';
import { areaTaken, bob, card, claim, held, run } from './kanban-sample.js';

const ready = card();
const onHold = card({ column: 'waiting', reasons: [held(true)] });
const behind = card({ column: 'waiting', reasons: [held(false)] });
const blocked = card({ column: 'waiting', reasons: [areaTaken] });
const cleaned = card({ column: 'waiting', reasons: [{ ...areaTaken, handsOver: true }] });
const mine = card({ column: 'working', claim: claim() });
const inReview = card({ column: 'review', claim: claim() });
const stuck = card({ column: 'needs_you', claim: claim(), reasons: [held(true)] });
const theirs = card({ column: 'working', claim: claim({ holder: bob, mine: false }) });
const silent = card({ column: 'working', claim: claim({ holder: bob, mine: false, silent: true }) });
const byRun = card({ column: 'working', claim: claim({ byRun: true }) });
const atWork = card({ column: 'working', claim: claim(), run: run() });
const agentReview = card({ column: 'review', claim: claim({ byRun: true }), run: run({ state: 'reviewing' }) });
const published = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
const heldUp = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ heldUp: true }) });
const lost = card({ column: 'working', claim: claim({ silent: true }), run: run() });
const heldUpLong = card({ column: 'needs_you', claim: claim({ byRun: true, silent: true }), run: run({ heldUp: true }) });
const lostAtChecks = card({ column: 'checks', claim: claim({ silent: true }), run: run({ state: 'checking' }) });
const lostAndHeld = card({ column: 'needs_you', claim: claim({ silent: true }), run: run(), reasons: [held(true)] });
const failed = card({ column: 'working', claim: claim({ byRun: true }), run: run({ state: 'failed' }) });
const reviewedRun = card({ column: 'review', claim: claim({ byRun: true }) });
const asks = held(true, { id: 8, question: true });
const asking = card({ column: 'needs_you', claim: claim({ byRun: true }), question: true, reasons: [asks] });
const answered = card({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks] });
const answeredLong = card({ ...answered, claim: claim({ byRun: true, silent: true }), run: run({ state: 'waiting_for_answer' }) });
const stuckRun = card({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks, held(true)] });
const inQa = card({ column: 'qa', claim: claim({ holder: bob, mine: false }) });
const done = card({ column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } });

/** @type {[string, import('../src/kanban-cards.js').Card, import('../src/kanban-cards.js').ColumnId, string][]} */
const MADE = [
  ['a ready card inside Ready takes another place in the queue', ready, 'ready', 'reorder'],
  ['a ready card is claimed to start', ready, 'working', 'claim'],
  ['a card whose area is held only for clean-up is claimed', cleaned, 'working', 'claim'],
  ['a ready card is held back', ready, 'waiting', 'hold'],
  ['a held card becomes ready when its hold is lifted', onHold, 'ready', 'lift'],
  ['the viewer releases their own work', mine, 'ready', 'release'],
  ['the viewer hands their own work to QA', mine, 'qa', 'to-qa'],
  ['work whose run went silent is the viewer’s to release', lost, 'ready', 'release'],
  ['a decision it waits for keeps nobody from releasing work whose run went silent', lostAndHeld, 'ready', 'release'],
  ['the viewer takes their own work back from review', inReview, 'working', 'to-work'],
  ['work that waits for a person goes on when its hold is lifted', stuck, 'working', 'lift'],
  ['the viewer lifts the hold a person set on the work of their run', stuckRun, 'working', 'lift'],
  ['any member hands the work of another to QA', theirs, 'qa', 'to-qa'],
  ['the work of a run in review is handed to QA', reviewedRun, 'qa', 'to-qa'],
  ['the pull request a run left to people is handed to QA', published, 'qa', 'to-qa'],
  ['work whose run is over is released like any other', failed, 'ready', 'release'],
  ['any member takes work back from QA', inQa, 'working', 'from-qa'],
];

for (const [name, from, to, request] of MADE) {
  test(name, () => {
    const plan = planMove(from, to);
    assert.equal(plan.ok && plan.request, request);
  });
}

/** @type {[string, import('../src/kanban-cards.js').Card, import('../src/kanban-cards.js').ColumnId, RegExp, string | null][]} */
const REFUSED = [
  ['only Ready has an order to change', mine, 'working', /^Only Ready has an order/, null],
  ['a held card is not claimed before its hold is lifted', onHold, 'working', /waits for a decision: which rate counts/, 'lift'],
  ['a card held for another item names what it waits for', behind, 'working', /waits until another item is merged \(#9\): which rate counts/, 'lift'],
  ['a card that needs a held area names who holds it', blocked, 'ready', /needs billing, which bob holds/, '/ui/kanban/items/5'],
  ['an unclaimed card has nothing to review', ready, 'review', /no pull request to review/, 'claim'],
  ['an unclaimed card has nothing to check', ready, 'qa', /nobody has claimed this item/, 'claim'],
  ['nobody puts a card into Needs you by hand', ready, 'needs_you', /yw puts a card here/, null],
  ['an item nobody claimed ends only when it is dropped', ready, 'history', /Only a merge, a completion or a drop ends work/, 'drop'],
  ['work the viewer holds is released before it is held back', mine, 'waiting', /Release it first/, 'release'],
  ['review begins when a pull request is recorded', mine, 'review', /yw claim review <item> --pr <owner>\/<repo>#<number>/, null],
  ['the viewer does not say that their own work waits', mine, 'needs_you', /yw puts a card here/, null],
  ['yw never merges work the viewer holds', mine, 'history', /yw never merges for you/, null],
  ['the work of another is theirs to release', theirs, 'ready', /Ask bob to release it/, '/ui/claims/7'],
  ['silent work leads to the claim, where it is taken over', silent, 'ready', /went silent/, '/ui/claims/7'],
  ['nobody puts a card into Checks by hand', ready, 'checks', /Checks are results/, null],
  ['a run at work moves its card by itself', byRun, 'ready', /yw run stop/, null],
  ['a run is stopped by its own name, whoever made the claim', atWork, 'ready', /yw run stop r-0123456789ab/, null],
  ['a run the machine held up goes on from there', heldUp, 'working', /yw run resume r-0123456789ab/, null],
  ['a run that waits for a person goes on from there however long it was silent', heldUpLong, 'working', /yw run resume r-0123456789ab/, null],
  ['work whose run went silent at its checks is still in work', lostAtChecks, 'working', /went silent.* yw run resume r-0123456789ab/, 'release'],
  ['a run whose work an agent reviews has nothing for QA yet', agentReview, 'qa', /a run is still at work/, null],
  ['a run at work has nothing to check yet', byRun, 'qa', /a run is still at work/, null],
  ['a run that asks is answered first', asking, 'working', /waits for your answer/, '/ui/questions'],
  ['a run that has its answer goes on by itself', answered, 'working', /moves it by itself/, null],
  ['a run that waited long for its answer is still at work', answeredLong, 'ready', /yw run stop r-0123456789ab/, null],
  ['work in QA only goes back to work', inQa, 'ready', /goes back to Working/, 'from-qa'],
  ['completed work does not come back', done, 'ready', /does not come back/, null],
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

test('the next steps of a card are its likely moves, or the way on where one is refused', () => {
  const steps = (/** @type {import('../src/kanban-cards.js').Card} */ one) =>
    nextSteps(one).map((step) => ('request' in step ? step.request : step.link.href));

  assert.deepEqual(steps(ready), ['claim']);
  assert.deepEqual(steps(blocked), ['/ui/kanban/items/5']);
  assert.deepEqual(steps(cleaned), ['claim']);
  assert.deepEqual(steps(mine), ['to-qa', 'release']);
  assert.deepEqual(steps(theirs), ['/ui/claims/7'], 'the work of another is only looked at');
  assert.deepEqual(steps(published), ['to-qa']);
  assert.deepEqual(steps({ ...published, reasons: [held(true)] }), ['lift', 'to-qa']);
  assert.deepEqual(steps(inQa), ['from-qa']);
  assert.deepEqual(steps({ ...published, column: 'qa' }), ['from-qa'], 'work a run did comes back from QA as any other');
  assert.deepEqual(steps(done), []);
});

test('a card needs the viewer when their run or their own work waits for a person', () => {
  assert.equal(needsViewer(asking), true);
  assert.equal(needsViewer(stuck), true);
  assert.equal(needsViewer(published), true);
  assert.equal(needsViewer(heldUp), true);
  assert.equal(needsViewer({ ...heldUp, claim: claim({ holder: bob, mine: false }) }), false);
  assert.equal(needsViewer(card({ column: 'needs_you', claim: claim({ holder: bob, mine: false }), reasons: [held(true)] })), false);
  assert.equal(needsViewer(mine), false);
  assert.equal(needsViewer(answered), false, 'they answered; the run has only not read it yet');
});

test('lifting means the hold that keeps the card where it is, and never the question of a run', () => {
  const merged = held(false, { id: 1 });
  const decision = held(true, { id: 2 });
  const lifted = (/** @type {Partial<import('../src/kanban-cards.js').Card>} */ over) => holdToLift(card(over))?.id ?? null;

  assert.equal(lifted({ column: 'needs_you', claim: claim(), reasons: [merged, decision] }), 2);
  assert.equal(lifted({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks, decision] }), 2);
  assert.equal(lifted({ column: 'waiting', reasons: [areaTaken, merged, decision] }), 1, 'the first of those that keep it from starting');
  assert.equal(lifted({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks] }), null);
});

test('a card dropped below the last one shown goes right after it, whatever the column leaves out', () => {
  const cards = [1, 2, 3, 4].map((id) => card({ id })).concat(card({ id: 9, column: 'working', claim: claim() }));
  const place = (/** @type {number} */ dragged, /** @type {number | null} */ above, /** @type {number[]} */ shown) =>
    queuePlace(cards, dragged, { above, shown });

  assert.equal(place(4, 2, [1, 2, 3, 4]), 'before:2');
  assert.equal(place(1, null, [1, 2]), 'before:3', 'the queue goes on below the last card shown');
  assert.equal(place(3, null, [1, 2, 3]), 'before:4', 'the dragged card is no card to stand before');
  assert.equal(place(1, null, [1, 2, 3, 4]), 'end');
  assert.equal(place(2, null, [2]), 'before:3', 'alone in a narrowed column it stays where it is');
  assert.equal(queuePlace([card({ id: 1 })], 1, { above: null, shown: [1] }), 'top', 'the only ready card is the first one');
});
