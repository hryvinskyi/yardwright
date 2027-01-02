// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { publishingOf } from '../src/candidate-publishing.js';
import { C, candidateOf, here, kept, process, scenario } from './candidate-sample.js';
import { machine } from './kanban-sample.js';

/** @typedef {import('../src/candidate-desk.js').DeskState} DeskState */
/** @typedef {DeskState['places'][number]} PlaceState */
/** @typedef {import('../src/candidate-answers.js').Here} Here */
/** @typedef {import('../src/candidate-answers.js').ProcessState} ProcessState */
/** @typedef {import('../src/candidate-scenarios.js').Scenario} Scenario */

const ON_PAGE = { candidate: C, proposal: 7, goesOn: false, name: 'release', recipient: 'production', changes: ['totals'], commit: 'c'.repeat(40) };

/** A place that keeps the candidate. @param {Partial<Here>} [has] @param {Partial<PlaceState>} [over] @returns {PlaceState} */
const place = (has = {}, over = {}) => ({
  id: 'mac', host: 'bob-mac', label: 'bob-mac · widgets', checkouts: [machine({})], standing: 'told', here: here({ kept: [kept()], ...has }), why: null, listens: true, ...over,
});

const TWIN = { id: 'mini', host: 'bob-mini', label: 'bob-mini · widgets' };

/** A publication that was begun there. @param {ProcessState} state @param {number} [proposal] */
const begun = (state, proposal = 7) => ({ processes: [process({ key: 'key-1', kind: 'publish', proposal, state })] });

/** @param {Partial<Scenario>} over @returns {Partial<Here>} */
const byScenario = (over) => ({ scenarios: { is: 'told', first: [scenario(over)], more: 0 } });

/** What this page asked for. @param {Partial<DeskState['asks'][number]>} [over] @returns {DeskState['asks'][number]} */
const ask = (over = {}) => ({
  id: 'publish key-2', place: 'mac', want: { do: 'publish', key: 'key-2', candidate: C, proposal: 7 }, of: C, scenario: 'release', standing: 'sending', why: null,
  isOfNames: false, isSettled: false, ...over,
});

/** What is said, each with its tone, and what the button asks. @param {readonly PlaceState[]} places @param {DeskState['asks']} [asks] */
function seen(places, asks = []) {
  const { says, offers, goesOn } = publishingOf({ places, asks }, ON_PAGE);
  return { says: says.map(({ tone, lead, words }) => [tone, lead, ...(words === null ? [] : [words])]), from: offers.map(({ id }) => id), goesOn };
}

const NOTHING = { says: [], from: [], goesOn: false };
const READY = { says: [], from: ['mac'], goesOn: false };
/** @param {string} tone @param {...string} words */
const stopped = (tone, ...words) => ({ says: [[tone, ...words]], from: [], goesOn: false });
const TWO_LINES = 'Something else ended at production since.\nPropose it anew.';

for (const [what, has, expected] of /** @type {const} */ ([
  ['it keeps another candidate', { kept: [kept({ candidate: candidateOf('d') })] }, NOTHING],
  ['it can publish it', {}, READY],
  ['it lacks variables', byScenario({ lacks: { ...scenario().lacks, publication: { first: ['SHOP_TOKEN', 'SHOP_KEY'], more: 0 } } }), stopped(
    'warn',
    'The publication takes SHOP_TOKEN and SHOP_KEY, and yw on bob-mac does not have them. To change that, end the listening there and start it again in a terminal where this is set.',
  )],
  ['its file allows a terminal only', byScenario({ publication: 'terminal' }), stopped('plain', 'The file on bob-mac lets it be published from a terminal only.')],
  ['its file names no way to publish', byScenario({ publication: 'none' }), stopped('plain', 'The file on bob-mac names no way to publish it.')],
  ['its file names the scenario no more', byScenario({ name: 'nightly' }), stopped('plain', 'The file on bob-mac does not name the scenario release any more.')],
  ['its file names more scenarios than were told', { scenarios: { is: 'told', first: [], more: 2 } }, READY],
  ['it has no file', { scenarios: { is: 'no_file' } }, stopped('plain', 'The checkout on bob-mac has no file any more that says how to publish it.')],
  ['its file cannot be used', { scenarios: { is: 'unusable', why: 'line 3' } }, stopped('warn', 'The file of candidates on bob-mac cannot be used:', 'line 3')],
  ['its record cannot be read', { kept: [{ kind: 'unreadable', candidate: C, why: 'a newer yw wrote it' }] }, stopped('warn', 'bob-mac cannot read it: a newer yw wrote it')],
  ['it is at it', begun({ kind: 'runs' }), stopped('busy', 'Beginning on bob-mac…')],
  ['it came to its end', begun({ kind: 'done' }), READY],
  ['it refused', begun({ kind: 'refused', said: { code: 'recipient_moved', words: TWO_LINES } }), { ...READY, says: [['bad', 'bob-mac did not publish it:', TWO_LINES]] }],
  ['it refused another proposal', begun({ kind: 'refused', said: { code: 'not_approved', words: TWO_LINES } }, 6), READY],
  ['nobody knows what came of it', begun({ kind: 'unsure', said: { code: 'unheard', words: 'No answer.' } }), { says: [['warn', 'It is not known what came of it on bob-mac.', 'No answer.']], from: ['mac'], goesOn: true }],
])) {
  test(`a proposal says and offers what the only machine allows: ${what}`, () => {
    assert.deepEqual(seen([place(has)]), expected);
  });
}

test('a refusal stands until the next press, and what came of that stands in its place', () => {
  const before = place(begun({ kind: 'refused', said: { code: 'recipient_moved', words: TWO_LINES } }));
  const other = place(before.here ?? {}, TWIN);
  assert.deepEqual(seen([before, other], [ask()]), stopped('busy', 'Beginning on bob-mac…'));
  assert.deepEqual(seen([before], [ask({ standing: 'began' })]), stopped('busy', 'Beginning on bob-mac…'));
  const both = { from: ['mac', 'mini'], goesOn: false };
  assert.deepEqual(seen([before, other], [ask({ standing: 'silent' })]), { ...both, says: [['warn', 'It is not known whether bob-mac began it.']] });
  assert.deepEqual(seen([before, other], [ask({ standing: 'refused', why: 'Something is at work there.' })]), { ...both, says: [['bad', 'Something is at work there.']] });
});

test('a machine that left is offered only while it is not known whether it heard of the press', () => {
  const left = place({}, { listens: false, standing: 'silent' });
  assert.deepEqual(seen([left]), NOTHING);
  assert.deepEqual(seen([left], [ask({ standing: 'silent' })]).from, ['mac']);
});

test('what was begun on a machine that answers no more is not known', () => {
  const silent = { standing: /** @type {const} */ ('silent') };
  const unknown = { says: [['warn', 'It is not known what came of it on bob-mac.']], from: ['mac'], goesOn: true };
  assert.deepEqual(seen([place(begun({ kind: 'runs' }), silent)]), unknown);
  assert.deepEqual(seen([place({}, silent)], [ask({ standing: 'began' })]), unknown);
});
