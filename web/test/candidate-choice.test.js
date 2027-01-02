// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bodyOf, choiceAt, lackingOf, pick, pickPull, scenarioOf, stopsOf } from '../src/candidate-choice.js';
import { takesNames, whyTyped } from '../src/candidate-check-changes.js';
import { here, process, scenario } from './candidate-sample.js';
import { offeredPull, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/candidate-choice.js').Choice} Choice */
/** @typedef {import('../src/candidate-scenarios.js').Scenario} Scenario */

/** What a place has with these scenarios. @param {readonly Scenario[]} first @param {Partial<import('../src/candidate-answers.js').Here>} [over] */
const having = (first, over = {}) => here({ scenarios: { is: 'told', first, more: 0 }, ...over });

/** As many branches as are checked together at most. */
const BRANCHES = Array.from({ length: 500 }, (_, at) => `totals-${at}`);

const LISTING = scenario({ listsChanges: true });

/** What the form holds as it opens at a place. @param {import('../src/candidate-answers.js').Here} there @param {Partial<Choice>} [over] @returns {Choice} */
const opened = (there, over = {}) => ({ ...choiceAt({ id: 'mac', here: there }), ...over });

test('a check is asked for with the scenario and the changes in the order in which they were picked, or with those that the project lists', () => {
  const byHand = pick(pick(opened(having([LISTING])), 'taxes'), 'totals');
  assert.deepEqual([bodyOf(byHand, LISTING), bodyOf({ ...byHand, isByHand: true }, LISTING), bodyOf(byHand, scenario())], [
    { scenario: 'release', changes: 'listed' },
    { scenario: 'release', changes: { branches: ['taxes', 'totals'] } },
    { scenario: 'release', changes: { branches: ['taxes', 'totals'] } },
  ]);
});

test('the field for the name of a branch stays once something was typed in it, also when every branch is named by then', () => {
  const known = toldOf({ allBranches: true });
  const shown = (/** @type {Partial<import('../src/candidate-choice.js').Choice>} */ over) => takesNames(known, opened(here(), over));
  assert.deepEqual([shown({}), shown({ typed: '', hasTyped: true })], [false, true]);
  const named = (/** @type {boolean} */ allBranches) => whyTyped(toldOf({ allBranches }).told);
  assert.deepEqual([named(true), named(false), whyTyped(null)], ['The name of a branch', 'Not every branch is here. Type the name of another one.', 'The branches are not read, so type the name.']);
});

test('a pull request and its branch are one change, and one from a fork cannot be picked', () => {
  const both = pick(pickPull(opened(here()), offeredPull({ branch: 'totals' })), 'totals');
  assert.deepEqual(pickPull(both, offeredPull({ branch: 'footer', isFork: true })).picked, ['totals']);
});

test('the form says why it cannot be sent', () => {
  const picked = { picked: ['totals'] };
  for (const [there, over, why] of /** @type {const} */ ([
    [here(), {}, 'Pick at least one change.'],
    [here(), { ...picked, typed: 'taxes' }, 'Add the branch that you typed, or clear its field.'],
    [here({ processes: [process()] }), picked, 'Something is at work on the candidates there. Wait for its end.'],
    [here({ processes: [process({ kind: 'publish' })] }), picked, null],
    [here({ isBusyInTerminal: true }), picked, 'Something is at work on the candidates there. Wait for its end.'],
    [here(), { picked: BRANCHES }, null],
    [here(), { picked: [...BRANCHES, 'footer'] }, 'Pick 500 changes at most.'],
    [here(), { ...picked, scenario: 'gone' }, 'Choose a scenario.'],
    [here({ processes: [process({ state: { kind: 'done' } })] }), picked, null],
    [having([LISTING]), {}, null],
  ])) {
    assert.equal(stopsOf(opened(there, over), there), why);
  }
});

test('the variables that lack are those of the checks, and those of the command that lists the changes only while it is to list them', () => {
  const lacks = { changes: { first: ['FORGE_TOKEN'], more: 0 }, checks: { first: ['REGISTRY_TOKEN'], more: 1 } };
  const lacking = scenario({ listsChanges: true, lacks: { ...lacks, publication: { first: ['SHOP_TOKEN'], more: 0 } } });
  const choice = opened(having([lacking]));
  assert.deepEqual([lackingOf(choice, lacking), lackingOf({ ...choice, isByHand: true }, lacking)], [lacks, { ...lacks, changes: { first: [], more: 0 } }]);
});

test('another place begins with its own first scenario and without the changes of the one before', () => {
  const before = pick(opened(here(), { isByHand: true, typed: 'rates' }), 'totals');
  const there = having([scenario({ name: 'nightly' }), scenario()]);
  const after = choiceAt({ id: 'studio', here: there });
  assert.deepEqual([before.scenario, after, scenarioOf(after, there)?.name], ['release', { place: 'studio', scenario: 'nightly', isByHand: false, picked: [], typed: '', hasTyped: false }, 'nightly']);
});
