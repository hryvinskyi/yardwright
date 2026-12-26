// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createAgents } from '../src/agents-store.js';
import { MAC, RUN, bob, card, claim, machine, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-cards.js').Card} Card */
/** @typedef {import('../src/kanban-gateway.js').KanbanGateway} Gateway */

const NOW = new Date('2026-03-01T12:00:00Z');

/** Lets every answer that is due arrive. */
const settle = () => new Promise((resolve) => {
  setImmediate(resolve);
});

/** @param {readonly Card[]} cards @returns {import('../src/kanban-cards.js').Board} */
const boardOf = (cards) => ({
  me: 'alice',
  writable: true,
  historyDays: 14,
  historyCut: false,
  choices: { modules: [], environments: [], workTypes: [], severities: [], repositories: [], areas: [], tracker: null },
  taken: [],
  cards,
});

/** The page over a server that answers these cards, and the runs whose steps it was asked for. @param {readonly Card[]} first */
function page(first) {
  let cards = first;
  /** @type {import('../src/kanban-control.js').Machine[]} */
  let machines = [];
  /** @type {Awaited<ReturnType<Gateway['board']>>['kind']} */
  let answers = 'ok';
  /** @type {string[]} */
  const asked = [];
  let signedOut = 0;
  const agents = createAgents({
    gateway: {
      board: async () => (answers === 'ok' ? { kind: 'ok', value: boardOf(cards) } : { kind: answers }),
      item: async () => ({ kind: 'missing' }),
      steps: async ({ run: key }) => {
        asked.push(key);
        return { kind: 'ok', value: { steps: [], more: false, helpers: [{ helper: 'h-1', role: 'tester', title: 'Write the tests', end: null }], ended: false, full: false, removed: false, words: null, changed: null } };
      },
      changes: async () => ({ kind: 'missing' }),
      reviewers: async () => ({ kind: 'missing' }),
      control: async () => (answers === 'signed-out' ? { kind: answers } : { kind: 'ok', value: { machines, orders: [] } }),
    },
    timer: { set: () => 0, clear: () => {} },
    hidden: () => false,
    now: () => NOW,
    onSignedOut: () => {
      signedOut += 1;
    },
  });
  return {
    agents,
    asked,
    signedOut: () => signedOut,
    /** @param {{ cards?: readonly Card[], machines?: import('../src/kanban-control.js').Machine[], answers?: typeof answers }} now */
    async becomes(now) {
      cards = now.cards ?? cards;
      machines = now.machines ?? machines;
      answers = now.answers ?? answers;
      await agents.refresh();
      await settle();
    },
  };
}

const mine = card({ id: 7, column: 'working', claim: claim(), run: run() });
const theirs = card({ id: 8, column: 'working', claim: claim({ holder: bob, mine: false }), run: run({}, { run: 'r-bbbbbbbbbbbb' }) });

test('only the steps of the viewer\'s own runs with an agent at work are read', async () => {
  const { agents, asked, becomes } = page([
    mine,
    theirs,
    card({ id: 9, column: 'checks', claim: claim(), run: run({ state: 'checking' }, { run: 'r-cccccccccccc' }) }),
    card({ id: 10, column: 'working', claim: claim({ silent: true }), run: run({}, { run: 'r-dddddddddddd' }) }),
  ]);
  await becomes({});
  assert.deepEqual([...new Set(asked)], [RUN]);
  assert.deepEqual([...agents.state().feeds.keys()], [RUN]);
  assert.equal(agents.state().crew.length, 4);
  agents.stop();
});

test('the steps of a run are left once its agent stops', async () => {
  const { agents, becomes } = page([mine]);
  await becomes({});
  await becomes({ cards: [{ ...mine, column: 'checks', run: run({ state: 'checking' }) }] });
  assert.equal(agents.state().feeds.size, 0);
  agents.stop();
});

test('an agent whose machine says that nothing carries its run waits for help', async () => {
  const { agents, becomes } = page([mine]);
  await becomes({ machines: [machine({ id: MAC.id, resting: [RUN] })] });
  assert.deepEqual(agents.state().crew.map(({ place, wants }) => [place, wants]), [['needs_you', 'help']]);
  agents.stop();
});

test('an agent keeps its colour from one read to the next, whoever leaves', async () => {
  const { agents, becomes } = page([mine, { ...theirs, id: 13 }]);
  const colours = () => new Map(agents.state().crew.map(({ item, colour }) => [item, colour]));
  await becomes({});
  const before = colours().get(13);
  assert.notEqual(before, colours().get(7));
  await becomes({ cards: [{ ...theirs, id: 13 }] });
  assert.deepEqual([...colours()], [[13, before]]);
  agents.stop();
});

test('a read that fails leaves the agents as they were and says from when they are', async () => {
  const { agents, becomes } = page([mine]);
  await becomes({});
  await becomes({ answers: 'failed' });
  const { failed, readAt, crew } = agents.state();
  assert.deepEqual([failed, readAt, crew.length], [true, NOW, 1]);
  await becomes({ answers: 'ok' });
  assert.equal(agents.state().failed, false);
  agents.stop();
});

test('a session that the event stream finds ended leaves no steps on the page, and nothing follows it', async () => {
  const { agents, asked, becomes, signedOut } = page([mine]);
  await becomes({});
  const before = asked.length;
  agents.follow('ended');
  agents.follow('live');
  agents.seenAgain();
  await settle();
  assert.deepEqual([signedOut(), agents.state().stream, agents.state().feeds.size, asked.length], [1, 'ended', 0, before]);
});

test('an ended session is told once and nothing is read any more', async () => {
  const { agents, asked, becomes, signedOut } = page([mine]);
  await becomes({});
  await becomes({ answers: 'signed-out' });
  const before = asked.length;
  agents.seenAgain();
  await settle();
  assert.deepEqual([signedOut(), agents.state().stream, agents.state().feeds.size, asked.length], [1, 'ended', 0, before]);
});
