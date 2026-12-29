import assert from 'node:assert/strict';
import { test } from 'node:test';

import { runSessions, sessionNames } from '../src/kanban-context.js';
import { chosenOf, isWhereItWorks, sessionRows, whoseSteps } from '../src/kanban-run-sessions.js';
import { itemRun } from './kanban-sample.js';

/** What the machine told of each session: the first has the usual agent, the second one of a profile. */
const TOLD = [
  { number: 1, program: 'Some Agent', model: 'large', began_at: '2026-03-02T09:05:00Z' },
  { number: 2, program: 'Some Agent', agents: 'fast', began_at: '2026-03-02T10:05:00Z' },
  { number: 3, program: 'Other Agent', agents: 'careful', began_at: '2026-03-02T11:05:00Z' },
];

/** A run of so many sessions, with these names of them. @param {number} count @param {Record<string, string>} [names] @param {number} [current] */
function runOf(count, names = {}, current = count) {
  const sessions = runSessions({ current, list: TOLD.slice(0, count) }, '$');
  return itemRun({ sessions, agentSession: sessions[current - 1] ?? null, sessionNames: sessionNames(names, '$') });
}

/** What the address of the run shows. @param {import('../src/kanban-run-sessions.js').Run} run @param {number} [session] @param {string | null} [helper] */
const partOf = ({ run }, session, helper = null) => ({ run, helper, ...(session === undefined ? {} : { session }) });

/** The rows as a person reads them. @param {readonly import('../src/kanban-run-sessions.js').SessionRow[]} rows */
const read = (rows) => rows.map(({ title, says, state, began, on }) => [title, says, state?.words ?? began?.toISOString() ?? '', on]);

test('all steps come first and then every session by its number, called by its name or its number, with its agent and how it stands', () => {
  const run = runOf(3, { 2: 'Another try' });
  assert.deepEqual(read(sessionRows(run, partOf(run, 2), true)), [
    ['All', '3 sessions', '', false],
    ['Session 1', 'Some Agent', '2026-03-02T09:05:00.000Z', false],
    ['Another try', 'fast', '2026-03-02T10:05:00.000Z', true],
    ['Session 3', 'careful', 'At work', false],
  ]);
  assert.deepEqual(read(sessionRows(runOf(3), partOf(run), false)).map(([, , stands, on]) => [stands, on]), [
    ['', true], ['2026-03-02T09:05:00.000Z', false], ['2026-03-02T10:05:00.000Z', false], ['Not at work', false],
  ]);
});

test('the steps of a helper are no row of the sessions', () => {
  const run = runOf(2);
  assert.deepEqual(read(sessionRows(run, partOf(run, 2, 'h-1'), true)).filter(([, , , on]) => on), []);
});

/** @type {[string, ReturnType<typeof runOf>, number][]} */
const NO_CHOICE = [
  ['one session', runOf(1, { 1: 'First try' }), 1],
  ['none that its machine told of', itemRun(), 0],
];

for (const [what, run, session] of NO_CHOICE) {
  test(`a run with ${what} has no rows, and shows all of its steps`, () => {
    const part = session === 0 ? partOf(run) : partOf(run, session);
    assert.deepEqual(sessionRows(run, part, true), []);
    assert.equal(chosenOf(run, part).kind, 'all');
    assert.deepEqual(whoseSteps(run, part), partOf(run));
  });
}

test('the steps of the chosen session are asked for, and those of a session that the run does not name never', () => {
  const run = runOf(2);
  assert.deepEqual(whoseSteps(run, partOf(run, 1, 'h-1')), partOf(run, 1, 'h-1'));
  assert.deepEqual(whoseSteps(run, partOf(run, undefined, 'h-1')), partOf(run, undefined, 'h-1'));
  assert.deepEqual(chosenOf(run, partOf(run, 7)), { kind: 'unknown', number: 7 });
  assert.deepEqual(whoseSteps(run, partOf(run, 7, 'h-1')), partOf(run));
});

test('the agent works where all steps are shown and in the session it is in now, which is not always the last', () => {
  const run = runOf(3, {}, 2);
  const works = [undefined, 1, 2, 3, 7].map((session) => isWhereItWorks(run, chosenOf(run, partOf(run, session))));
  assert.deepEqual(works, [true, false, true, false, false]);
});
