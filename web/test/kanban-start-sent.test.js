import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { AT_BASE, markOf } from '../src/kanban-start-point.js';
import { pointEntries, startSent } from '../src/kanban-start-sent.js';
import { RUN } from './kanban-sample.js';
import { HEAD, offeredPull, offeredRun, toldOf } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-start-point.js').Point} Point */
/** @typedef {import('../src/kanban-starts.js').OfferedPull} OfferedPull */

const own = offeredPull({ isOwn: true });
const bobs = offeredPull({ author: 'bob' });
const fork = offeredPull({ author: 'bob', isFork: true });

/** A pull request that is picked in the list, and what the person agreed to for it. @param {OfferedPull} pull @param {boolean} [agrees] @returns {Point} */
const at = (pull, agrees = false) => ({ ...AT_BASE, kind: 'pull', pull, agreed: agrees ? markOf(pull) : null });

/** What the form of a start sends of where it begins. @param {Point} point @param {import('../src/kanban-starts.js').StartsKnown} [starts] */
const sent = (point, starts = toldOf({})) => startSent(filledWith(pointEntries(point, starts)));

/** @type {[string, Point, Record<string, unknown>][]} */
const SENT = [
  ['the base sends nothing of it', { ...at(bobs), kind: 'base' }, {}],
  ['their own pull request is gone on in, and nothing had to be agreed to', at(own), { way: 'go_on', agreed: { their_branch: false, fork_code: false } }],
  ['a pull request of another member is worked beside', at(bobs), { way: 'beside', agreed: { their_branch: false, fork_code: false } }],
  ['with their word the run pushes to the branch of another member', at(bobs, true), { way: 'go_on', agreed: { their_branch: true, fork_code: false } }],
  ['a fork is only worked beside, with their word that its code runs', at(fork, true), { way: 'beside', agreed: { their_branch: false, fork_code: true } }],
  ['a fork of their own is no less a fork', at({ ...fork, isOwn: true }, true), { way: 'beside', agreed: { their_branch: false, fork_code: true } }],
];

for (const [what, point, expected] of SENT) {
  test(`a start: ${what}`, () => {
    assert.deepEqual(sent(point), Object.keys(expected).length === 0 ? {} : { from: { pull: { pr: 'acme/widgets#12', head: HEAD, ...expected } } });
  });
}

test('a start from another run names it, and the name of the branch, how it opens and the base go only when they were chosen', () => {
  assert.deepEqual(sent({ ...AT_BASE, kind: 'run', run: RUN }, toldOf({ runs: [offeredRun()] })), { from: { run: RUN } });
  assert.deepEqual(startSent(filledWith([['base', 'release/2'], ['branch', 'alice/round'], ['opens', 'draft']])), { base: 'release/2', branch: 'alice/round', opens: 'draft' });
  assert.deepEqual(startSent(filledWith([['base', ''], ['branch', ' '], ['opens', '']])), {});
});
