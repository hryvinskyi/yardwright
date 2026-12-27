import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isChoice, pairChoices, pairStops, pairWords } from '../src/kanban-pairs.js';
import { machine, pair } from './kanban-sample.js';

/**
 * A pair no run can work with, under the name of a profile.
 * @param {string | null} profile
 * @returns {import('../src/kanban-control.js').Pair}
 */
const absent = (profile) => ({ profile, does: null, reviews: null, unreviewed: null, why: 'None is installed.' });

test('two agents are told by their programs, with the model and the effort they are given', () => {
  assert.deepEqual(pairWords(pair('quick', 'example-1')), ['Work: Some Agent · example-1', 'Review: Other Agent · high']);
});

test('where nobody reviews the work the second line says so, and why when a review was asked for', () => {
  const second = (/** @type {string | null} */ unreviewed) => pairWords({
    profile: null, does: { program: 'Some Agent', model: null, effort: null }, reviews: null, unreviewed, why: null,
  })[1];
  assert.equal(second(null), 'Review: nobody');
  assert.equal(second('None is installed.'), 'Review: nobody, so a run that has a review cannot start. None is installed.');
});

test('agents are a choice where a machine names more than one pair, or names the chosen one no more', () => {
  assert.equal(isChoice([pair(null), pair('quick')], null), true);
  assert.equal(isChoice([pair(null)], null), false);
  assert.equal(isChoice([pair(null)], 'quick'), true);
  assert.equal(isChoice([], 'quick'), true);
  assert.equal(isChoice([], null), false);
});

test('agents no run can work with are out of reach unless they are chosen, and those the machine is set to are always there', () => {
  const reach = (/** @type {string | null} */ chosen, /** @type {readonly import('../src/kanban-control.js').Pair[]} */ ...pairs) =>
    pairChoices(pairs, chosen).map(({ profile, out }) => [profile, out]);
  assert.deepEqual(reach(null, pair(null), absent('odd'), pair('quick')), [[null, false], ['odd', true], ['quick', false]]);
  assert.deepEqual(reach('odd', pair(null), absent('odd')), [[null, false], ['odd', false]]);
  assert.deepEqual(reach('quick'), [[null, false]]);
});

test('why no run can be started with the agents chosen says to choose others only where there are any', () => {
  const stops = (/** @type {string | null} */ profile, /** @type {readonly import('../src/kanban-control.js').Pair[]} */ ...agents) =>
    pairStops(machine({ agents }), profile);
  assert.equal(stops('quick', pair(null), pair('quick')), null);
  assert.equal(stops('quick', pair(null), absent('quick')), 'None is installed. Choose other agents.');
  assert.equal(stops(null, pair(null), absent('quick')), null, 'another profile stands in nobody’s way');
  assert.equal(stops(null, absent(null), absent('quick')), 'None is installed.');
  assert.equal(stops('quick', pair(null)), 'alice-mac names no profile quick any more. Choose other agents.');
  assert.equal(stops('quick', absent(null)), 'alice-mac names no profile quick any more.');
  assert.equal(stops('quick'), 'alice-mac does not tell its agents any more. Choose other agents.');
  assert.equal(stops(null), null, 'a machine that does not say gives a run its own');
});
