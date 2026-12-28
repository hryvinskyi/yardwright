// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { crewOf, labelOf, nameOn, namesOf, talliesOf, whyOf } from '../src/agents-crew.js';
import { MAC, bob, card, checked, claim, held, run, ticket } from './kanban-sample.js';

/** @typedef {import('../src/kanban-cards.js').Card} Card */

/** What holds a card that a run asked a question on. */
const ASKED = held(true, { question: true });

/** The only agent of a card. @param {Partial<Card>} over */
function agentOf(over) {
  const [agent, ...others] = crewOf([card({ claim: claim(), ...over })], []);
  assert.ok(agent !== undefined && others.length === 0);
  return agent;
}

test('an agent is where its card is while the run goes on', () => {
  /** @type {readonly (readonly [Partial<Card> & { column: string }, string])[]} */
  const places = [
    [{ column: 'ready', claim: null, run: run({ state: 'preparing' }) }, 'working'],
    [{ column: 'waiting', claim: null, run: run({ state: 'preparing' }) }, 'working'],
    [{ column: 'working', run: run() }, 'working'],
    [{ column: 'checks', run: run({ state: 'checking' }) }, 'checks'],
    [{ column: 'review', run: run({ state: 'publishing' }) }, 'review'],
    [{ column: 'needs_you', run: run({ state: 'waiting_for_person' }) }, 'needs_you'],
    [{ column: 'qa', run: run({ state: 'waiting_for_person' }, { tended: 'resting' }) }, 'resting'],
  ];
  for (const [over, place] of places) {
    assert.equal(agentOf(over).place, place, over.column);
  }
});

test('one whose run ended rests, unless its person has to decide what comes next', () => {
  assert.deepEqual(
    /** @type {const} */ (['merged', 'stopped', 'failed', 'rejected']).map((state) => agentOf({ column: 'working', run: run({ state }) }).place),
    ['resting', 'resting', 'needs_you', 'needs_you'],
  );
});

test('one whose run answered rests though its card waits for a person: the run is over', () => {
  const answered = run({ state: 'answered' }, { runner: { holder: bob, mine: true } });
  const agent = agentOf({ column: 'needs_you', claim: null, reasons: [held(true)], run: answered });
  assert.deepEqual([agent.place, agent.wants, labelOf(agent).words], ['resting', null, 'Answered']);
});

test('one that no process carries any more waits for help, wherever its card is', () => {
  const { place, wants } = agentOf({ column: 'working', run: run({}, { tended: 'resting' }) });
  assert.deepEqual([place, wants], ['needs_you', 'help']);
});

test('one that waits says for what', () => {
  /** @param {Parameters<typeof run>[0]} over */
  const wants = (over) => agentOf({ column: 'needs_you', question: true, run: run(over) }).wants;
  assert.equal(wants({ state: 'waiting_for_answer' }), 'answer');
  assert.equal(wants({ state: 'waiting_for_person' }), 'look');
  assert.equal(wants({ state: 'waiting_for_person', heldUp: true }), 'help');
  assert.equal(wants({ state: 'implementing' }), 'help');
  assert.equal(agentOf({ column: 'needs_you', run: run({ state: 'waiting_for_answer' }, { tended: 'resting' }) }).wants, 'help');
  assert.equal(agentOf({ column: 'working', run: run() }).wants, null);
});

test('another agent stands beside one only while it reviews the work', () => {
  assert.equal(agentOf({ column: 'review', run: run({ state: 'reviewing' }) }).reviewed, true);
  assert.equal(agentOf({ column: 'review', run: run({ state: 'publishing' }) }).reviewed, false);
  assert.equal(agentOf({ column: 'review', run: run({ state: 'reviewing' }, { tended: 'resting' }) }).reviewed, false);
});

test('one whose machine went silent waits for help, unless a process carries it or it waits for a person anyway', () => {
  const silent = claim({ silent: true });
  /** @type {readonly (readonly [Partial<Card>, readonly unknown[]])[]} */
  const stands = [
    [{ column: 'working', claim: silent, run: run() }, ['needs_you', 'help', true]],
    [{ column: 'working', claim: silent, run: run({}, { tended: 'carried' }) }, ['working', null, false]],
    [{ column: 'needs_you', claim: silent, run: run({ state: 'waiting_for_person' }) }, ['needs_you', 'look', false]],
    [{ column: 'working', claim: claim({ byRun: true, silent: true }) }, ['needs_you', 'help', true]],
    [{ column: 'needs_you', claim: claim({ byRun: true, silent: true }), question: true, reasons: [ASKED] }, ['needs_you', 'answer', false]],
  ];
  for (const [over, stand] of stands) {
    const { place, wants, silent: isSilent } = agentOf(over);
    assert.deepEqual([place, wants, isSilent], stand, JSON.stringify(over.run?.standing ?? null));
  }
});

test('an item no run worked on has no agent, and one whose run told nothing of itself has', () => {
  assert.deepEqual(crewOf([card({ column: 'working', claim: claim() })], []), []);
  const { place, run: tag, mine } = agentOf({ column: 'working', claim: claim({ byRun: true }) });
  assert.deepEqual([place, tag, mine], ['working', null, true]);
  const asking = agentOf({ column: 'needs_you', claim: claim(), question: true, reasons: [ASKED] });
  assert.deepEqual([asking.place, asking.wants, asking.mine], ['needs_you', 'answer', true]);
});

test('one whose run told nothing of itself is at work only until the card says that people come next, and its words say the same', () => {
  const byRun = claim({ byRun: true });
  /** @type {readonly (readonly [Partial<Card>, readonly unknown[]])[]} */
  const stands = [
    [{ column: 'working', claim: byRun }, ['working', null, 'Agents at work']],
    [{ column: 'needs_you', claim: byRun, question: true, reasons: [ASKED] }, ['needs_you', 'answer', 'Waits for an answer']],
    [{ column: 'needs_you', claim: byRun, reasons: [held(true)] }, ['needs_you', 'help', 'Waits for a decision']],
    [{ column: 'review', claim: byRun }, ['needs_you', 'look', 'Pull request to review']],
    [{ column: 'qa', claim: byRun }, ['resting', null, 'Waits for QA']],
    [{ column: 'qa', claim: byRun, question: true, reasons: [ASKED] }, ['resting', null, 'Waits for QA']],
    [{ column: 'working', claim: claim({ byRun: true, silent: true }) }, ['needs_you', 'help', 'Silent']],
  ];
  for (const [over, stand] of stands) {
    const agent = agentOf(over);
    assert.deepEqual([agent.place, agent.wants, labelOf(agent).words], stand);
  }
});

test('where the card went further than its run told, the words of the agent follow the card', () => {
  /** @type {Partial<Card>} */
  const asks = { column: 'needs_you', reasons: [ASKED, held(true)], run: run({ state: 'waiting_for_answer' }) };
  /** @type {readonly (readonly [Partial<Card>, readonly unknown[]])[]} */
  const stands = [
    [{ column: 'needs_you', reasons: [held(true)], run: run() }, ['needs_you', 'help', 'Waits for a decision']],
    [{ column: 'needs_you', reasons: [held(true)], run: run({ heldUp: true }) }, ['needs_you', 'help', 'Held up by the machine']],
    [{ column: 'needs_you', reasons: [held(true)], run: run({ state: 'failed' }) }, ['needs_you', 'help', 'Run failed']],
    [{ column: 'needs_you', question: true, reasons: [ASKED], run: run() }, ['needs_you', 'answer', 'Waits for an answer']],
    [{ column: 'needs_you', reasons: [held(true)], run: run({ state: 'waiting_for_person' }) }, ['needs_you', 'help', 'Waits for a decision']],
    [{ ...asks, question: true }, ['needs_you', 'answer', 'Waits for an answer']],
    [{ ...asks, claim: claim({ byRun: true }) }, ['needs_you', 'help', 'Waits for a decision']],
    [{ ...asks, claim: claim({ byRun: true, holder: bob, mine: false }) }, ['needs_you', 'answer', 'Waits for an answer']],
    [{ column: 'qa', run: run({ state: 'waiting_for_person' }) }, ['resting', null, 'Waits for QA']],
    [{ column: 'qa', run: run({ state: 'merged' }) }, ['resting', null, 'Merged']],
  ];
  for (const [over, stand] of stands) {
    const agent = agentOf(over);
    assert.deepEqual([agent.place, agent.wants, labelOf(agent).words], stand, JSON.stringify(over));
  }
});

test('one whose check left something for a person is with them until they decided, wherever its card is', () => {
  const left = { qa: checked('QA blocked', { hold: 3 }), reasons: [held(true)] };
  const open = run({ state: 'waiting_for_person' });
  const merged = run({ state: 'merged' }, { runner: { holder: bob, mine: true } });
  const next = run({ state: 'preparing' }, { runner: { holder: bob, mine: true } });
  const unfinished = run({}, { runner: { holder: bob, mine: true } });
  const published = run({ state: 'waiting_for_person' }, { runner: { holder: bob, mine: true } });
  const done = { by: bob, at: new Date('2026-03-01T12:00:00Z') };
  const why = 'It waits for a decision: which rate counts';
  /** @type {readonly (readonly [Partial<Card>, readonly unknown[]])[]} */
  const stands = [
    [{ column: 'qa', run: open, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'qa', run: run(), claim: claim({ silent: true }), ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'qa', run: open, ...left, reasons: [held(true, { id: 2 })] }, ['resting', null, false, 'QA blocked', null]],
    [{ column: 'qa', run: run({ state: 'merged' }), qa: checked('QA passed') }, ['resting', null, false, 'QA passed', null]],
    [{ column: 'qa', run: open, qa: checked('QA passed another commit', { standing: 'other_commit' }) }, ['resting', null, false, 'Waits for QA', null]],
    [{ column: 'qa', run: open, ...left, qa: checked('Earlier QA: blocked', { standing: 'went_back', hold: 3 }) }, ['needs_you', 'help', false, 'Earlier QA: blocked', why]],
    [{ column: 'history', claim: null, run: merged, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'history', claim: null, done, run: published, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'history', claim: null, done, run: next, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'waiting', claim: null, run: unfinished, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'waiting', claim: null, run: published, ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'needs_you', run: run({ state: 'stopped' }), ...left }, ['needs_you', 'help', false, 'QA blocked', why]],
    [{ column: 'needs_you', run: run(), ...left }, ['needs_you', 'help', false, 'Waits for a decision', why]],
    [{ column: 'waiting', claim: null, run: next, ...left }, ['working', null, false, 'Preparing', null]],
  ];
  for (const [over, stand] of stands) {
    const agent = agentOf(over);
    assert.deepEqual([agent.place, agent.wants, agent.silent, labelOf(agent).words, whyOf(agent)], stand, JSON.stringify([over.column, over.run?.standing.state]));
  }
  const theirs = agentOf({ column: 'qa', run: open, claim: claim({ holder: bob, mine: false }), ...left });
  assert.deepEqual([theirs.place, theirs.calls, whyOf(theirs)], ['needs_you', false, why]);
  assert.equal(agentOf({ column: 'history', claim: null, run: merged, ...left }).calls, true);
});

test('a run that is made ready for an item which waits for a decision is at work, as nothing keeps it from that', () => {
  const agent = agentOf({ column: 'waiting', claim: null, reasons: [held(true)], run: run({ state: 'preparing' }, { runner: { holder: bob, mine: true } }) });
  assert.deepEqual([agent.place, agent.wants, agent.calls, labelOf(agent).words], ['working', null, false, 'Preparing']);
});

test('the oldest of the tasks that give one name keeps it, and the others carry their numbers', () => {
  const title = 'Filters in the order list';
  const names = namesOf([card({ id: 9, title }), card({ id: 4, title }), card({ id: 5, title: 'Rename settings' })]);
  assert.deepEqual([...names], [[4, 'Order Filters'], [5, 'Rename Settings'], [9, 'Order Filters 9']]);
});

test('an agent keeps its colour when others come and go, and a new one takes the rarest', () => {
  const at = (/** @type {number} */ id) => card({ id, column: 'working', claim: claim(), run: run() });
  const [first, second] = crewOf([at(6), at(12)], []);
  assert.ok(first !== undefined && second !== undefined);
  assert.notEqual(first.colour, second.colour);
  const later = crewOf([at(12), at(18)], [first, second]);
  assert.equal(later.find(({ item }) => item === 12)?.colour, second.colour);
  assert.notEqual(later.find(({ item }) => item === 18)?.colour, second.colour);
});

test('agents wear the same colours whichever of their cards the board lists first', () => {
  const at = (/** @type {number} */ id) => card({ id, column: 'working', claim: claim(), run: run() });
  /** @param {readonly number[]} ids */
  const worn = (ids) => new Map(crewOf(ids.map(at), []).map(({ item, colour }) => [item, colour]));
  const colours = worn([6, 12, 18]);
  assert.equal(colours.size, 3);
  for (const [item, colour] of worn([18, 6, 12])) {
    assert.equal(colour, colours.get(item), String(item));
  }
});

test('a run that claimed nothing yet is of the member whose machine carries it', () => {
  const runner = { holder: bob, mine: true };
  const { owner, mine } = agentOf({ claim: null, run: run({ state: 'preparing' }, { machine: MAC, runner }) });
  assert.deepEqual([owner, mine], [bob, true]);
});

test('those that wait for a person come first, then the others by how far their work got', () => {
  const at = (/** @type {number} */ id, /** @type {import('../src/kanban-cards.js').ColumnId} */ column) => card({ id, column, claim: claim(), run: run() });
  const crew = crewOf([at(1, 'review'), at(2, 'qa'), at(3, 'checks'), at(4, 'needs_you'), at(5, 'working')], []);
  assert.deepEqual(crew.map(({ item }) => item), [4, 5, 3, 1, 2]);
});

test('an agent has one name wherever it is spoken of, and keeps it when others of that name start or are done', () => {
  const title = 'Filters in the order list';
  const [third, fourth, ninth] = [card({ id: 3, title }), card({ id: 4, title, run: run() }), card({ id: 9, title, run: run() })];
  const cards = [third, fourth, ninth];
  assert.deepEqual(crewOf(cards, []).map(({ item, name }) => [item, name]), [[4, 'Order Filters 4'], [9, 'Order Filters 9']]);
  assert.deepEqual([fourth, ninth].map((one) => nameOn(cards, one)), ['Order Filters 4', 'Order Filters 9']);
  const later = [{ ...third, run: run() }, card({ id: 4, title, column: 'history' }), ninth];
  assert.deepEqual(crewOf(later, []).map(({ item, name }) => [item, name]), [[3, 'Order Filters'], [9, 'Order Filters 9']]);
});

test('no two agents have one name, also when the numbers of their tasks in two repositories are the same', () => {
  const title = 'Filters in the order list';
  /** @param {number} id @param {string} label */
  const at = (id, label) => card({ id, title, ticket: { ...ticket(id), label } });
  const names = namesOf([at(1, 'api#4'), at(2, 'web#7'), at(3, 'api#7')]);
  assert.deepEqual([...names.values()], ['Order Filters', 'Order Filters 7', 'Order Filters api#7']);
});

test('only an agent of the viewer waits for them, and no longer than until they answered', () => {
  const waiting = { column: /** @type {const} */ ('needs_you'), run: run({ state: 'waiting_for_answer' }) };
  const crew = crewOf([
    card({ id: 1, ...waiting, claim: claim(), question: true }),
    card({ id: 2, ...waiting, claim: claim({ holder: bob, mine: false }) }),
    card({ id: 3, column: 'checks', claim: claim(), run: run({ state: 'checking' }) }),
    card({ id: 4, column: 'qa', claim: claim(), run: run({ state: 'merged' }) }),
    card({ id: 5, ...waiting, claim: claim() }),
    card({ id: 6, column: 'needs_you', claim: claim({ byRun: true }), reasons: [ASKED] }),
  ], []);
  assert.deepEqual(talliesOf(crew), { busy: 1, waiting: 1 });
  assert.deepEqual(crew.filter(({ place }) => place === 'needs_you').map(({ item, wants, calls }) => [item, wants, calls]), [
    [1, 'answer', true], [2, 'answer', false], [5, null, false], [6, null, false],
  ]);
});
