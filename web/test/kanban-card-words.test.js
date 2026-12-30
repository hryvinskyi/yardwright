import assert from 'node:assert/strict';
import { test } from 'node:test';

import { Meta } from '../src/kanban-card-parts.js';
import { RunWhy } from '../src/kanban-run-view.js';
import { MAC, bob, card, checked, claim, held, itemRun, known, machine, named, run, standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-cards.js').Card} Card */
/** @typedef {import('../src/kanban-runs.js').RunState} RunState */

const NOW = new Date('2026-03-01T12:00:00Z');
const nobody = known([]);

/**
 * The texts that a view shows, each element that holds one apart.
 * @param {unknown} view
 * @returns {string[]}
 */
function textsOf(view) {
  if (view === null || view === undefined || typeof view === 'boolean') {
    return [];
  }
  if (typeof view !== 'object') {
    return [String(view)];
  }
  if (Array.isArray(view)) {
    return view.flatMap(textsOf);
  }
  const { type, props } = /** @type {{ type: unknown, props: { children?: unknown } }} */ (view);
  return textsOf(typeof type === 'function' ? type(props) : props.children);
}

const byRun = claim({ byRun: true });
const theirs = claim({ byRun: true, holder: bob, mine: false });
const ASKED = held(true, { id: 4, question: true });
const DECISION = 'It waits for a decision: which rate counts';
const WAITS = /^(Silent|Waits|It waits|Pull request|Agents|Implementing|Merged|QA|Earlier QA)/;
const PASSED = checked('QA passed');
const OTHER = checked('QA passed another commit', { standing: 'other_commit' });
const AT_PEOPLE = run({ state: 'waiting_for_person' });

/** @type {readonly (readonly [string, Partial<Card>, readonly string[]])[]} */
const CARDS = [
  ['a decision, by its text alone', { column: 'needs_you', claim: byRun, run: run(), reasons: [held(true)] }, [DECISION]],
  ['the decision, once the question before it is answered', { column: 'needs_you', claim: byRun, run: run({ state: 'waiting_for_answer' }), reasons: [ASKED, held(true)] }, [DECISION]],
  ['once that a run which told nothing is silent', { column: 'working', claim: claim({ byRun: true, silent: true }) }, ['Silent']],
  ['what a silent run was at when it was last heard of', { column: 'working', claim: claim({ byRun: true, silent: true }), run: run() }, ['Silent', 'Implementing']],
  ['once that the viewer has to answer', { column: 'needs_you', claim: byRun, run: run({ state: 'waiting_for_answer' }), question: true, reasons: [ASKED] }, ['Waits for your answer']],
  ['once that another member has to answer', { column: 'needs_you', claim: theirs, run: run({ state: 'waiting_for_answer' }), reasons: [ASKED] }, ['Waits for an answer']],
  ['that nobody checked it yet', { column: 'qa', claim: byRun, run: AT_PEOPLE }, ['Waits for QA']],
  ['what its check came to in place of that', { column: 'qa', claim: byRun, run: AT_PEOPLE, qa: PASSED }, ['QA passed']],
  ['what its check came to when a person did the work', { column: 'qa', claim: claim(), qa: PASSED }, ['QA passed']],
  ['that it waits for QA again beside a check of another commit', { column: 'qa', claim: byRun, run: AT_PEOPLE, qa: OTHER }, ['Waits for QA', 'QA passed another commit']],
  ['what its check came to beside how its run ended', { column: 'qa', claim: byRun, run: run({ state: 'merged' }), qa: PASSED }, ['Merged', 'QA passed']],
  [
    'what its check left for a person, not what held it before',
    { column: 'qa', claim: claim(), qa: checked('QA blocked', { hold: 3 }), reasons: [held(false, { id: 1 }), held(true)] },
    ['QA blocked', DECISION],
  ],
  ['what a check left on work that is done', { column: 'history', qa: checked('QA failed', { hold: 3 }), reasons: [held(true)] }, ['QA failed', DECISION]],
];

for (const [what, over, said] of CARDS) {
  test(`a card says ${what}`, () => {
    const texts = textsOf(Meta({ card: card(over), control: nobody, runDetails: true, now: NOW }));
    assert.deepEqual(texts.filter((text) => WAITS.test(text)), said);
  });
}

test('a card says how much its run changed while anything is left of that', () => {
  /** @param {number} files @param {boolean} [runDetails] */
  const texts = (files, runDetails = true) => textsOf(Meta({
    card: card({ column: 'working', claim: byRun, run: run({}, { changed: { files, added: files, removed: 0 } }) }), control: nobody, runDetails, now: NOW,
  }));
  assert.ok(texts(2).includes('2 files'));
  assert.ok(!texts(0).includes('0 files'));
  const without = texts(2, false);
  assert.ok(without.includes('Implementing') && !without.includes('2 files'), 'the person does without the details of runs');
});

test('a card says how many more pull requests there are, and marks a link that leaves yw', () => {
  /** @param {import('../src/kanban-pulls.js').Pull[]} pulls */
  const texts = (...pulls) => textsOf(Meta({ card: card({ column: 'review', claim: claim(), pulls }), control: nobody, runDetails: true, now: NOW }));
  /** @param {string} number @param {boolean} outside @returns {import('../src/kanban-pulls.js').Pull} */
  const pull = (number, outside) => {
    const pr = named(`widgets${number}`, `acme/widgets${number}`);
    return { pr: { ...pr, main: { ...pr.main, outside } }, state: 'open', repositoryId: null };
  };
  const known = texts(pull('#57', true));
  assert.ok(known.includes(' ↗') && !known.some((text) => text.startsWith('+')), 'one of a forge yw knows');
  const several = texts(pull('#57', false), pull('#58', true));
  assert.ok(several.includes('+1') && several.includes(' and acme/widgets#58, open'), 'two of them');
  assert.ok(!several.includes(' ↗'), 'the first leads to the search of yw');
});

test('only a run that has work left is said to have stopped with its machine', () => {
  const resting = known([machine({ resting: [run().run] })]);
  /** @param {RunState} state */
  const why = (state) => textsOf(RunWhy({
    control: resting,
    run: itemRun({ standing: standing({ state }) }),
  }));
  assert.match(why('implementing').join(''), /^Its work stopped on alice-mac/);
  assert.deepEqual(why('waiting_for_person'), []);
});
