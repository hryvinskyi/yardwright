import assert from 'node:assert/strict';
import { test } from 'node:test';

import { holdToLift } from '../src/kanban-card-work.js';
import { queuePlace } from '../src/kanban-columns.js';
import { planMove } from '../src/kanban-moves.js';
import { needsViewer, nextSteps } from '../src/kanban-next-steps.js';
import { areaTaken, bob, card, checked, claim, held, run } from './kanban-sample.js';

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
const agentReview = card({ column: 'review', claim: claim({ byRun: true }), run: run({ state: 'reviewing' }) });
const published = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
const heldUp = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ heldUp: true }) });
const lost = card({ column: 'working', claim: claim({ silent: true }), run: run() });
const lostAndHeld = card({ column: 'needs_you', claim: claim({ silent: true }), run: run(), reasons: [held(true)] });
const failed = card({ column: 'working', claim: claim({ byRun: true }), run: run({ state: 'failed' }) });
const reviewedRun = card({ column: 'review', claim: claim({ byRun: true }) });
const asks = held(true, { id: 8, question: true });
const asking = card({ column: 'needs_you', claim: claim({ byRun: true }), question: true, reasons: [asks] });
const answered = card({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks] });
const stuckRun = card({ column: 'needs_you', claim: claim({ byRun: true }), reasons: [asks, held(true)] });
const heldTwice = card({ column: 'waiting', qa: checked('QA blocked', { hold: 3 }), reasons: [held(false, { id: 1 }), held(true)] });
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
  ['the viewer’s own work goes to review with its pull request', mine, 'review', 'record-pr'],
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
  ['a card with two holds names the one that its button lifts', heldTwice, 'working', /waits for a decision: which rate counts/, 'lift'],
  ['a card that needs a held area names who holds it', blocked, 'ready', /needs billing, which bob holds/, '/ui/kanban/items/5'],
  ['an unclaimed card has nothing to review', ready, 'review', /no pull request to review/, 'claim'],
  ['an unclaimed card has nothing to check', ready, 'qa', /nobody has claimed this item/, 'claim'],
  ['nobody puts a card into Needs you by hand', ready, 'needs_you', /yw puts a card here/, null],
  ['an item nobody claimed ends only when it is dropped', ready, 'history', /Only a merge, a completion or a drop ends work/, 'drop'],
  ['work the viewer holds is released before it is held back', mine, 'waiting', /Release it first/, 'release'],
  ['the viewer does not say that their own work waits', mine, 'needs_you', /yw puts a card here/, null],
  ['yw never merges work the viewer holds', mine, 'history', /yw never merges for you/, null],
  ['the work of another is theirs to release', theirs, 'ready', /Ask bob to release it/, '/ui/claims/7'],
  ['silent work leads to the claim, where it is taken over', silent, 'ready', /went silent/, '/ui/claims/7'],
  ['nobody puts a card into Checks by hand', ready, 'checks', /Checks are results/, null],
  ['a run whose work an agent reviews has nothing for QA yet', agentReview, 'qa', /a run is still at work/, null],
  ['a run at work has nothing to check yet', byRun, 'qa', /a run is still at work/, null],
  ['a run that asks is answered first', asking, 'working', /waits for your answer/, '/ui/questions'],
  ['a run that has its answer goes on by itself', answered, 'working', /moves it by itself/, null],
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
  assert.deepEqual(steps(mine), ['record-pr', 'to-qa', 'release']);
  assert.deepEqual(steps(theirs), ['/ui/claims/7', 'write'], 'the work of another is looked at, and they are written to');
  assert.deepEqual(steps(published), ['to-qa']);
  assert.deepEqual(steps({ ...published, reasons: [held(true)] }), ['lift', 'to-qa']);
  assert.deepEqual(steps(inQa), ['from-qa', 'write'], 'QA has it, and its holder is still the one to ask');
  assert.deepEqual(steps({ ...published, column: 'qa' }), ['from-qa'], 'work a run did comes back from QA as any other');
  assert.deepEqual(steps(done), []);
});

test('what a check left for a person is lifted first, in QA and once the work is done, unless another member holds the item', () => {
  const left = { qa: checked('QA blocked', { hold: 3 }), reasons: [held(false, { id: 1 }), held(true)] };
  const steps = (/** @type {import('../src/kanban-cards.js').Card} */ one) =>
    nextSteps(one).map((step) => ('request' in step ? step.request : step.link.href));

  assert.deepEqual(steps({ ...inQa, claim: claim(), ...left }), ['lift', 'from-qa']);
  assert.deepEqual(steps({ ...inQa, ...left }), ['from-qa', 'write'], 'what holds up the work of another is theirs to decide');
  assert.deepEqual(steps({ ...done, ...left }), ['lift']);
  for (const column of /** @type {const} */ (['qa', 'history', 'waiting'])) {
    assert.equal(holdToLift(card({ column, ...left }))?.id, 3, column);
  }
  const twice = { ...left, reasons: [held(true, { id: 2 }), held(true)] };
  assert.equal(holdToLift(card({ column: 'needs_you', claim: claim(), ...twice }))?.id, 3, 'its card names this one');
  assert.equal(needsViewer({ ...inQa, claim: claim(), ...left }), true);
  assert.equal(needsViewer({ ...inQa, ...left }), false, 'it is the work of another member');
  assert.equal(needsViewer({ ...inQa, claim: claim(), ...left, reasons: [held(false, { id: 1 })] }), false, 'somebody decided');
  const madeReady = run({ state: 'preparing' }, { runner: { holder: bob, mine: true } });
  assert.equal(needsViewer(card({ column: 'waiting', run: madeReady, ...left })), false, 'their next run is on its way');
});

test('a message goes to whoever holds the item', () => {
  assert.deepEqual(nextSteps(theirs).at(-1), { label: 'Write to bob…', request: 'write', pick: 'bob' });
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
