import assert from 'node:assert/strict';
import { test } from 'node:test';

import { entriesOf } from '../src/kanban-entries.js';
import { seenOf } from '../src/kanban-entry-filter.js';
import { noReviewWords, reviewTitle } from '../src/kanban-entry-words.js';
import { parseSteps } from '../src/kanban-steps.js';
import { NO_WISH } from '../src/kanban-wishes.js';

/** The steps an answer holds, numbered from 1. @param {...object} bodies */
const read = (...bodies) => parseSteps({
  steps: bodies.map((body, at) => ({ seq: at + 1, at: '2026-03-01T10:00:00Z', agent: null, ...body })),
  more: false,
  helpers: [],
  ended: false,
  full: false,
  removed: false,
  words: { key: 'w-1', text: 'Look at it', said_at: '2026-03-01T10:00:00Z', taken: false, wish: { to: 'reviewer', agents: { profile: 'careful' } } },
  changed: null,
});

/** @param {object} [over] */
const reviewed = (over = {}) => ({ kind: 'said', text: { start: 'All of it' }, review: { decision: 'approve', findings: [], ...over } });
/** @param {object} [wish] */
const told = (wish) => ({ kind: 'told', text: { start: 'Look at it' }, wish });
const CAREFUL = { agents: { profile: 'careful' } };

test('a request for a review is told apart from what goes to the agent, and never read as a choice of agents', () => {
  const { words, steps } = read(told({ to: 'reviewer' }), told({ agents: { profile: 'careful' } }));
  assert.deepEqual([words?.wish, words?.forReviewer], [NO_WISH, CAREFUL]);
  assert.deepEqual(
    steps.map(({ body }) => body.kind === 'told' && [body.wish, body.forReviewer]),
    [[NO_WISH, { agents: null }], [{ newSession: false, ...CAREFUL }, null]],
  );
});

test('a review tells whether it was asked for, and whether the reviewer saw more than the pull request shows', () => {
  const { steps } = read(reviewed(), reviewed({ on_request: { unshown: false } }), reviewed({ on_request: { unshown: true } }));
  const asked = steps.map(({ body }) => (body.kind === 'said' ? body.review?.onRequest : undefined));
  assert.deepEqual(asked, [null, { unshown: false }, { unshown: true }]);
  assert.deepEqual(asked.map((onRequest) => reviewTitle(onRequest ?? null)), [
    { name: 'Review', more: null },
    { name: 'Review you asked for', more: null },
    { name: 'Review you asked for', more: 'It covers work that the pull request does not show yet.' },
  ]);
});

/** @type {[string, RegExp][]} */
const UNDECIDED = [
  ['stopped', /stopped before/],
  ['limit', /reached a limit/],
  ['work_changed', /The reviewer changed the work/],
  ['failed', /could not be done/],
  ['the_moon_is_full', /could not be done/],
];

for (const [why, says] of UNDECIDED) {
  test(`a review that decided nothing says why: ${why}`, () => {
    const [step] = read({ kind: 'not_reviewed', why }).steps;
    assert.match(step?.body.kind === 'not_reviewed' ? noReviewWords(step.body.why) : '', says);
  });
}

test('a review that was asked for names whom the person asked, whether it decided anything or not, and one of the pipeline nobody', () => {
  const { steps } = read(
    reviewed(), told({ to: 'reviewer', ...CAREFUL }), reviewed({ on_request: { unshown: false } }), told({ to: 'reviewer' }), told(), { kind: 'not_reviewed', why: 'failed' }, reviewed(),
  );
  const entries = entriesOf(steps, null);
  assert.deepEqual(
    entries.flatMap(({ what }) => (what.kind === 'review' || what.kind === 'not_reviewed' ? [[what.kind, what.asked]] : [])),
    [['review', null], ['review', CAREFUL], ['not_reviewed', { agents: null }], ['review', null]],
  );
  assert.equal(seenOf(entries, { group: 'messages', find: '' }).length, 7, 'all of it is among the messages');
});
