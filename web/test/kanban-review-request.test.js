import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { firstReviewer, reviewerChoices, reviewerStops } from '../src/kanban-pairs.js';
import { putOffWords } from '../src/kanban-put-off.js';
import { outlookOf } from '../src/kanban-remark-sending.js';
import { changeOf } from '../src/kanban-requests.js';
import { reviewAskOf } from '../src/kanban-review-request.js';
import { leftWords } from '../src/kanban-spending.js';
import { NO_WISH, reviewerWords, runWishes } from '../src/kanban-wishes.js';
import { oldYwText } from '../src/kanban-words.js';
import { RUN, machine, pair, standing } from './kanban-sample.js';

/** @typedef {import('../src/kanban-runs.js').RunState} RunState */
/** @typedef {import('../src/kanban-control.js').Pair} Pair */

/** What a machine tells of what its run can be asked for. @param {object} [over] */
const told = (over = {}) => runWishes({ list: [{ number: 1 }], takes: ['new_session', 'agents', 'review'], ...over }, '$');

/** Words that wait for the agent, and a request for a review. */
const WORDS = { taken: false, forReviewer: null };
const REQUEST = { taken: false, forReviewer: { agents: { profile: 'careful' } } };

const LATER = /^You can ask for a review once the pull request waits for you\.$/;

/** @type {[string, RunState, Parameters<typeof reviewAskOf>[1], { heldUp?: boolean, takes?: string[], ended?: boolean, claim?: import('../src/kanban-whose.js').RunClaim }, 'can' | RegExp | null][]} */
const ASKED = [
  ['the pull request waits', 'waiting_for_person', null, {}, 'can'],
  ['the agent works', 'implementing', null, {}, LATER],
  ['the agent works, and words wait for it', 'implementing', WORDS, {}, LATER],
  ['the machine held the run up', 'waiting_for_person', null, { heldUp: true }, LATER],
  ['the run is given what was said', 'waiting_for_person', { ...WORDS, taken: true }, {}, LATER],
  ['words wait beside the pull request', 'waiting_for_person', WORDS, {}, /^Only one thing can wait/],
  ['a request for a review waits already', 'waiting_for_person', REQUEST, {}, null],
  ['the agent waits for an answer', 'waiting_for_answer', null, {}, null],
  ['the run has no claim any more', 'waiting_for_person', null, { claim: 'lost' }, null],
  ['the run is over', 'merged', null, { ended: true }, null],
  ['the yw of the run cannot do it', 'waiting_for_person', null, { takes: ['new_session', 'agents'] }, null],
];

for (const [when, state, words, { heldUp = false, takes, ended = false, claim = 'stands' }, says] of ASKED) {
  test(`a review ${says === 'can' ? 'can be asked for' : says === null ? 'is not spoken of' : 'cannot be asked for, and it is said why,'} when ${when}`, () => {
    const run = { standing: standing({ state, heldUp }), ended: ended ? new Date(0) : null, wishes: told(takes === undefined ? {} : { takes }) };
    const ask = reviewAskOf(run, words, claim);
    if (says instanceof RegExp) {
      assert.match(ask?.kind === 'later' ? ask.why : '', says);
    } else {
      assert.equal(ask?.kind ?? null, says);
    }
  });
}

/** @param {string | null} profile @param {Partial<Extract<Pair, { why: null }>>} over @returns {Pair} */
const unreviewed = (profile, over = {}) => ({ profile, does: { program: 'Some Agent', model: null, effort: null }, reviews: null, unreviewed: null, why: null, ...over });

/** @type {Pair} */
const ABSENT = { profile: 'odd', does: null, reviews: null, unreviewed: null, why: 'None is installed.' };

test('of each pair of agents the reviewer is offered, and one without a reviewer is out of reach and says why', () => {
  const pairs = [pair(null), unreviewed('fast'), unreviewed('slow', { unreviewed: 'Other Agent is not signed in.' }), ABSENT];
  assert.deepEqual(reviewerChoices(pairs), [
    { profile: null, says: ['Other Agent · high'], out: false },
    { profile: 'fast', says: ['Nobody reviews the work of these agents.'], out: true },
    { profile: 'slow', says: ['Other Agent is not signed in.'], out: true },
    { profile: 'odd', says: ['None is installed.'], out: true },
  ]);
});

test('the usual reviewer is chosen at first, and another one where the usual agents have none', () => {
  assert.equal(firstReviewer([pair('careful'), pair(null)]), null);
  assert.equal(firstReviewer([unreviewed(null), ABSENT, pair('careful')]), 'careful');
  assert.equal(firstReviewer([unreviewed(null), ABSENT]), undefined);
});

test('a review is not asked for while nobody can do it, and it is said why', () => {
  /** @param {string | null | undefined} profile @param {readonly Pair[]} agents */
  const stops = (profile, ...agents) => reviewerStops(machine({ agents }), profile);
  assert.equal(stops('careful', pair(null), pair('careful')), null);
  assert.equal(stops(undefined), null, 'where nobody can be chosen, the reviewer of the run looks, or the usual one');
  assert.equal(stops(undefined, unreviewed(null)), 'No agents on alice-mac have a reviewer.');
  assert.equal(stops('odd', pair(null), ABSENT), 'None is installed. Choose another reviewer.');
  assert.equal(stops('gone', pair(null)), 'alice-mac names no profile gone any more. Choose another reviewer.');
});

const PATH = { makes: true, method: 'PUT', path: `/runs/${RUN}/words` };

/** @type {[string, [string, string][], object][]} */
const SENT = [
  ['names the profile whose reviewer looks', [['text', 'Look at the totals.'], ['reviewer', 'careful']], { text: 'Look at the totals.', wish: { to: 'reviewer', agents: { profile: 'careful' } } }],
  ['names the usual reviewer by no name', [['text', 'Look at the totals.'], ['reviewer', '']], { text: 'Look at the totals.', wish: { to: 'reviewer', agents: { profile: null } } }],
  ['names nobody where nobody could be chosen, and all of the pull request where nothing was written', [['text', ' ']], { text: 'Look at the whole pull request.', wish: { to: 'reviewer' } }],
];

for (const [what, entries, body] of SENT) {
  test(`a request for a review ${what}`, () => {
    assert.deepEqual(changeOf('ask-review', { id: 7, label: '#7' }, filledWith([['run', RUN], ...entries]), []), { ...PATH, body });
  });
}

test('a request that waits names whose reviewer is asked', () => {
  assert.equal(reviewerWords({ agents: { profile: 'careful' } }), 'By the reviewer of the agents called careful.');
  assert.equal(reviewerWords({ agents: { profile: null } }), 'By the usual reviewer of its machine.');
  assert.equal(reviewerWords({ agents: null }), 'By the reviewer of the run, or by the usual one of its machine when the run has none.');
});

/** @type {[string, string | null, RegExp][]} */
const PUT_OFF = [
  ['no_agents', 'careful', /^This machine has no agents called “careful” any more\. Take this back, and ask another reviewer\.$/],
  ['not_ready', 'careful', /^The reviewer of the agents called “careful” cannot work on this machine now/],
  ['not_ready', null, /^The usual reviewer of this machine cannot work now/],
  ['branches_apart', 'careful', /beside what the pull request shows\. .*Take this back, and tell the agent what to work on\. Then ask again\.$/],
  ['the_moon_is_full', 'careful', /did not say why in words this page knows\. Take it back/],
];

for (const [why, profile, says] of PUT_OFF) {
  test(`a request that the machine put off says why and what to do: ${why}, ${profile ?? 'the usual reviewer'}`, () => {
    const { putOff } = told({ put_off: { key: 'w-1', why } });
    assert.match(putOffWords(putOff, { key: 'w-1', wish: NO_WISH, forReviewer: { agents: { profile } }, back: null }, 'rests', RUN) ?? '', says);
  });
}

test('a request that named nobody and was put off is told of the reviewer of the run', () => {
  const { putOff } = told({ put_off: { key: 'w-1', why: 'not_ready' } });
  const says = putOffWords(putOff, { key: 'w-1', wish: NO_WISH, forReviewer: { agents: null }, back: null }, 'rests', RUN);
  assert.match(says ?? '', /^The reviewer of the run cannot work on this machine now/);
});

test('a request that waits for a newer yw says so of the review, and not of the agent', () => {
  const says = oldYwText({ pictures: [], wish: NO_WISH, forReviewer: { agents: null }, back: null }, 'rests', { key: RUN, isDriven: false });
  assert.match(says, /too old to review what waits, so no reviewer has looked\..*without the review\.$/);
});

test('remarks are not added to a request for a review: they would go to the reviewer', () => {
  const { canGo, isOver, why } = outlookOf({
    run: { standing: standing({ state: 'waiting_for_person' }), ended: null },
    claim: 'stands',
    words: { key: 'w-1', text: 'Look at the totals.', ...REQUEST },
    remarks: [{ kind: 'line', path: 'src/fees.rs', side: 'now', line: 3, quote: 'total', text: 'Round it up.', commit: '4ead' }],
    paths: ['src/fees.rs'],
    going: null,
    refused: '',
  });
  assert.deepEqual([canGo, isOver], [false, false]);
  assert.match(why, /^Your request for a review waits/);
});

test('what a run has left is told of the time and the money that are limited, and of nothing else', () => {
  /** @param {number} taken @param {number | null} [limit] @param {boolean} [partial] */
  const measure = (taken, limit = null, partial = false) => ({ taken, partial, limit });
  /** @param {Partial<import('../src/kanban-spending.js').Spending>} over */
  const left = (over) => leftWords({ time: measure(60_000), cost: measure(1), tokens: measure(1, 5), fixes: measure(1, 3), ...over });
  assert.equal(left({}), null);
  assert.equal(left({ time: measure(2_460_000, 7_200_000), cost: measure(1_420_000, 10_000_000) }), 'The run has 1 h 19 min and $8.58 left.');
  assert.equal(left({ cost: measure(1_420_000, 10_000_000, true) }), 'The run has at most $8.58 left.', 'some of what was taken is not known');
  assert.equal(left({ time: measure(9_000_000, 7_200_000), cost: measure(10, 10) }), 'The run has no time and no money left.');
});
