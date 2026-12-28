import assert from 'node:assert/strict';
import { test } from 'node:test';

import { claimOfRun } from '../src/kanban-whose.js';
import { bob, card, claim, run } from './kanban-sample.js';

const RUN = 'r-0123456789ab';
const waiting = run({ state: 'waiting_for_person' }, { run: RUN });
const done = { by: bob, at: new Date('2026-03-01T12:00:00Z') };

/** @type {[string, import('../src/kanban-cards.js').Card | null, import('../src/kanban-whose.js').RunClaim][]} */
const CLAIMS = [
  ['stands while the item names the run beside the claim', card({ claim: claim(), run: waiting }), 'stands'],
  ['is lost once the item is released', card({ run: { ...waiting, runner: { holder: bob, mine: true } } }), 'lost'],
  ['is lost once the same person claimed the item by hand', card({ claim: claim() }), 'lost'],
  ['is lost once another run claimed the item', card({ claim: claim(), run: run({}, { run: 'r-ba9876543210' }) }), 'lost'],
  ['is lost once another member took it over', card({ claim: claim({ holder: bob, mine: false }), run: waiting }), 'lost'],
  ['is closed once the item is completed, though its card names the run', card({ done, run: waiting }), 'closed'],
  ['is closed once the item is on the board no more', null, 'closed'],
];

for (const [what, on, expected] of CLAIMS) {
  test(`the claim of a run ${what}`, () => assert.equal(claimOfRun(on, RUN), expected));
}
