import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createSeen } from '../src/run-seen.js';
import { settle } from './kanban-harness.js';
import { RUN, board, item, itemRun } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

const EARLIER = 'r-eeeeeeeeeeee';

/** A run of the viewer's that turned to them since they looked. @param {number} turned @param {string} [run] */
const turned = (turned, run = RUN) => itemRun({ run, marks: { turned, isNew: true, pinned: false, archived: false } });

/**
 * A window over an item with these runs, the last one first.
 * @param {readonly import('../src/kanban-item.js').Run[]} runs
 * @param {{ run?: string | null, writable?: boolean }} [at] the run whose steps are open, and whether the project is changed here
 */
const window = (runs, { run = null, writable = true } = {}) => ({
  board: { ...board([]), writable },
  opened: { id: 1, part: run === null ? null : { run, helper: null }, status: /** @type {const} */ ('shown'), item: item({ runs }) },
});

/** What tells the server, over one that answers so. @param {{ answer?: () => ChangeOutcome, hidden?: () => boolean }} [given] */
function telling({ answer = () => ({ kind: 'ok', body: {} }), hidden = () => false } = {}) {
  /** @type {[string, unknown][]} */
  const told = [];
  let signedOut = 0;
  const seen = createSeen({
    send: async ({ path, body }) => {
      told.push([path, body]);
      return answer();
    },
    hidden,
    onSignedOut: () => {
      signedOut += 1;
    },
  });
  return { seen, told, signedOut: () => signedOut };
}

test('the window of an item shows how its last run stands, and an earlier one only where that one is open', () => {
  const { seen, told } = telling();
  const runs = [turned(5), turned(3, EARLIER)];
  seen.look(window(runs));
  assert.deepEqual(told, [[`/runs/${RUN}/seen`, { turned: 5 }]]);
  seen.look(window(runs, { run: EARLIER }));
  assert.deepEqual(told.slice(1), [[`/runs/${EARLIER}/seen`, { turned: 3 }]]);
});

test('how a run stands is told once, and again when it turned once more', async () => {
  const { seen, told } = telling();
  seen.look(window([turned(5)]));
  seen.look(window([turned(5)]));
  await settle();
  seen.look(window([turned(5)]));
  assert.equal(told.length, 1);
  seen.look(window([turned(6)]));
  assert.deepEqual(told[1], [`/runs/${RUN}/seen`, { turned: 6 }]);
});

test('nothing is told where nobody sees it, where it is nothing new, and where it could not be kept', () => {
  let isHidden = true;
  const { seen, told } = telling({ hidden: () => isHidden });
  seen.look(window([turned(5)]));
  isHidden = false;
  seen.look({ ...window([turned(5)]), opened: null });
  seen.look(window([turned(5)], { run: EARLIER }));
  seen.look(window([turned(5)], { writable: false }));
  seen.look(window([itemRun()]));
  seen.look(window([itemRun({ mine: false, marks: null })]));
  assert.deepEqual(told, []);
  seen.look(window([turned(5)]));
  assert.equal(told.length, 1, 'the page is in sight again');
});

test('what got no answer, or was refused before anybody looked at it, is told again with the next read, and another refusal is not', async () => {
  /** @param {string} code @returns {ChangeOutcome} */
  const refused = (code) => ({ kind: 'refused', code, message: 'Not now.', details: {} });
  /** @type {ChangeOutcome[]} */
  const answers = [{ kind: 'unknown' }, refused('not_sent'), refused('store_busy'), refused('not_found')];
  const { seen, told } = telling({ answer: () => answers.shift() ?? { kind: 'ok', body: {} } });
  for (const count of [1, 2, 3, 4, 4]) {
    seen.look(window([turned(5)]));
    await settle();
    assert.equal(told.length, count);
  }
});

test('a session that ended says so', async () => {
  const { seen, signedOut } = telling({ answer: () => ({ kind: 'signed-out' }) });
  seen.look(window([turned(5)]));
  await settle();
  assert.equal(signedOut(), 1);
});
