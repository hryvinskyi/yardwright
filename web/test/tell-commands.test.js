import assert from 'node:assert/strict';
import { test } from 'node:test';

import { clockText } from '../src/clock-text.js';
import { backAskOf } from '../src/kanban-back.js';
import { currentSession } from '../src/kanban-context.js';
import { choiceOf } from '../src/kanban-tell-wish.js';
import { NO_WISH, runWishes } from '../src/kanban-wishes.js';
import { tellOffer } from '../src/tell-commands.js';
import { goneBack, itemRun, known, machine, pair, stepsOf, text, turn } from './kanban-sample.js';

/** @typedef {import('../src/tell-commands.js').TellNow} TellNow */

const NOW = new Date('2026-03-01T12:00:00Z');

/** What a machine tells of a run in the last of `count` sessions. @param {number} count */
const told = (count) => ({
  current: count,
  list: Array.from({ length: count }, (_, at) => ({ number: at + 1, program: 'Some Agent', model: 'large', began_at: '2026-03-01T09:05:00Z' })),
  takes: ['new_session', 'agents', 'back'],
});

/** What can be chosen for a run in the last of `count` sessions, on a machine with these agents. @param {number} count @param {import('../src/kanban-control.js').Pair[]} agents */
const choice = (count, agents) => choiceOf(NO_WISH, {
  run: { ...itemRun(), agentSession: currentSession(told(count), '$'), wishes: runWishes(told(count), '$') },
  control: known([machine({ agents })]),
  areas: [],
});

const AGENTS = [pair(null, 'large'), pair('fast', 'small')];

/** The run after these turns and returns, and from where it can go back. @param {Partial<import('../src/kanban-item.js').Run>} over */
function after(over) {
  const run = itemRun({ wishes: runWishes(told(1), '$'), ...over });
  return { run, back: backAskOf(run, null, 'stands') };
}

/** What was done, by the command that did it. */
const done = () => {
  /** @type {unknown[]} */
  const all = [];
  return { all, choose: (/** @type {string} */ part) => all.push(part), askReview: () => all.push('review'), goBack: (/** @type {unknown} */ place) => all.push(place) };
};

/** A run of which everything can be asked, unless told otherwise. @param {Partial<TellNow>} [over] @returns {TellNow} */
function state(over = {}) {
  const { choose, askReview, goBack } = done();
  return { choice: choice(1, AGENTS), ...after({ turns: [turn(1), turn(2)] }), steps: [], now: NOW, choose, askReview, goBack, ...over };
}

/** @type {[string, string, Partial<TellNow>, string[]][]} */
const OFFERED = [
  ['nothing after the sign: all that can be done', '', {}, ['/new', '/agent', '/back', '/review']],
  ['the first letter of one, whatever its capitals', 'A', {}, ['/agent']],
  ['the whole name of one', 'review', {}, ['/review']],
  ['what begins no name', 'usr', {}, []],
  ['a name and more words', 'new tests', {}, []],
  ['words that take no such wish', '', { choice: null }, ['/back', '/review']],
  ['a run that can have no more sessions', '', { choice: choice(100, AGENTS) }, ['/agent', '/back', '/review']],
  ['a machine with no other agents', '', { choice: choice(1, [pair(null, 'large')]) }, ['/new', '/back', '/review']],
  ['a run that can go back only later', '', { back: { kind: 'later', why: 'Something waits.' } }, ['/new', '/agent', '/review']],
  ['a run of which no review can be asked for', '', { askReview: null }, ['/new', '/agent', '/back']],
  ['a run of which nothing can be asked', '', { choice: null, back: null, askReview: null }, []],
  ['places of a run that cannot go back', 'back ', { back: null }, []],
];

for (const [what, typed, over, names] of OFFERED) {
  test(`the actions offered for ${what}`, () => {
    assert.deepEqual(tellOffer(typed, state(over)).rows.map(({ name }) => name), names);
  });
}

test('an action goes from the field and opens what its button opens, and the one with more to choose from stays', () => {
  const { all, ...ways } = done();
  const { rows } = tellOffer('', state(ways));
  rows.forEach(({ act }) => act?.());
  assert.deepEqual(all, ['session', 'agents', 'review']);
  assert.deepEqual(rows.map(({ words, goesOn }) => [words, goesOn]), [['', false], ['', false], ['/back ', true], ['', false]]);
});

test('an action is heard by its name and what it does', () => {
  assert.equal(tellOffer('new', state()).rows[0]?.label, '/new. Choose whether the agent goes on in a new session.');
});

/** The moment of a sample, as a row says it. @param {Date} at */
const moment = (at) => clockText(at, NOW);

test('the places to go back to are told from each other by their moment and how the answer begins, the last first', () => {
  const [first, second, third] = [turn(1), turn(2, { leftTalk: true, leftWork: true }), turn(3)];
  const back = goneBack(1, { kind: 'turn', number: 1 }, 2);
  const steps = stepsOf({ kind: 'said', text: text('Both are rounded once.\nAnd tested.') }).map((step) => ({ ...step, turn: 1 }));
  const { all, ...ways } = done();
  const { rows } = tellOffer('back ', state({ ...after({ turns: [first, second, third], returns: [back] }), steps, ...ways }));
  assert.deepEqual(rows.map(({ name, under, words }) => [name, under, words]), [
    [moment(back.at), 'Where it was before you went back', ''],
    [moment(second.at), '', ''],
    [moment(first.at), 'Both are rounded once.', ''],
  ]);
  rows.at(-1)?.act?.();
  assert.deepEqual(all, [{ kind: 'turn', number: 1 }]);
});

test('of many places only the last are offered, as many as the list shows at once', () => {
  const { rows } = tellOffer('back ', state(after({ turns: Array.from({ length: 12 }, (_, at) => turn(at + 1)) })));
  assert.deepEqual([rows.length, rows[0]?.name], [8, moment(turn(11).at)]);
});
