// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { branchWays, hasSomethingAtRun } from '../src/kanban-branch-ways.js';
import { drift } from '../src/kanban-drift.js';
import { RUN, bob, card, claim, item, itemRun, known, machine, named, order, run } from './kanban-sample.js';

/** @typedef {import('../src/kanban-drift.js').Drift} Drift */

const NEW = machine({ beginsFrom: true });
const HEAD = 'b'.repeat(40);

const waiting = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
const atWork = card({ ...waiting, run: run() });
const over = card({ ...waiting, claim: null, run: run({ state: 'stopped' }) });

/**
 * How a run stands at its branch, whose base got nothing new, unless told otherwise.
 * @param {{
 *   on?: import('../src/kanban-cards.js').Card,
 *   behind?: number | null,
 *   conflicts?: boolean,
 *   hasPull?: boolean,
 *   drift?: Partial<Drift>,
 *   control?: import('../src/kanban-control.js').Known,
 * }} [given]
 */
function standing({ on = waiting, behind = 0, conflicts = false, hasPull = true, drift: apart, control = known([NEW]) } = {}) {
  const told = item({
    branches: [{ branch: named('yw/round-7', 'yw/round-7'), paths: 1, truncated: false, base: 'main', ofRun: true, apart: behind === null ? null : { ahead: 1, behind } }],
    pullRequests: hasPull ? [{ pr: named('#12', 'acme/widgets#12'), state: 'open', deployedTo: [], conflicts }] : [],
    runs: [itemRun({ drift: apart === undefined ? null : { target: null, head: null, unpublished: false, goesBack: false, withoutFiles: false, ...apart } })],
  });
  return /** @type {const} */ ([told, on, control]);
}

/** What is offered at that branch. @param {Parameters<typeof standing>[0]} given */
const offered = (given) => branchWays(...standing(given)).map(({ label }) => label);

const BRING = 'Bring the base in…';
const CONFLICTS = 'Which files conflict…';
const PUBLISH = 'Publish the work it left…';
const GO_THERE = 'Go on with that target…';
const GO_ON = 'Go on from your commits…';
const RETARGET = 'Change its target…';
const GO_BACK = 'Have it go on…';

/** @type {[string, Parameters<typeof standing>[0], string[]][]} */
const STATES = [
  ['works and has no pull request yet', { on: atWork, hasPull: false, behind: 3 }, []],
  ['works again at a pull request that conflicts', { on: atWork, conflicts: true }, [CONFLICTS]],
  ['waits with a pull request its base has nothing new for', {}, [RETARGET]],
  ['waits while its base went on', { behind: 2 }, [BRING, CONFLICTS, RETARGET]],
  ['waits, and nobody measured its base', { behind: null }, [BRING, CONFLICTS, RETARGET]],
  ['waits with a pull request that conflicts', { conflicts: true }, [CONFLICTS, RETARGET]],
  ['waits with work it did not publish', { drift: { unpublished: true } }, [PUBLISH, RETARGET]],
  ['waits while its pull request goes elsewhere on GitHub', { drift: { target: 'release/2' } }, [GO_THERE]],
  ['waits while others pushed to its branch', { drift: { head: HEAD } }, [GO_ON, RETARGET]],
  ['waits with all of that at once', { behind: 2, drift: { target: 'release/2', head: HEAD, unpublished: true } }, [GO_THERE, GO_ON, PUBLISH, BRING, CONFLICTS]],
  ['waits and is still to go back', { behind: 2, drift: { unpublished: true, goesBack: true } }, [GO_BACK, CONFLICTS]],
  ['is still to go back while its pull request goes elsewhere on GitHub', { drift: { target: 'release/2', goesBack: true } }, []],
  ['is still to go back while others pushed to its branch', { drift: { head: HEAD, goesBack: true } }, []],
  ['can go back only without the files', { drift: { goesBack: true, withoutFiles: true } }, []],
  ['was asked for something already', { behind: 2, drift: { unpublished: true }, control: known([NEW], [order({ kind: 'retarget', run: RUN })]) }, [CONFLICTS]],
  ['is over', { on: over, behind: 2, conflicts: true, drift: { unpublished: true } }, []],
  ['works for somebody else', { on: card({ ...waiting, claim: claim({ byRun: true, mine: false, holder: bob }) }), behind: 2, conflicts: true }, []],
  ['waits on a machine whose yw is too old', { behind: 2, drift: { unpublished: true }, control: known([machine()]) }, [BRING]],
  ['waits on a machine that does not listen', { behind: 2 , control: known([]) }, [BRING, CONFLICTS, RETARGET]],
];

for (const [what, given, ways] of STATES) {
  test(`a run that ${what} is offered ${ways.length === 0 ? 'nothing' : ways.join(', ')}`, () => {
    assert.deepEqual(offered(given), ways);
  });
}

/** @type {[string, Parameters<typeof standing>[0], boolean][]} */
const TOLD = [
  ['can be asked for something', {}, true],
  ['works while its pull request goes elsewhere on GitHub', { on: atWork, drift: { target: 'release/2' } }, true],
  ['works while others pushed to its branch', { on: atWork, drift: { head: HEAD } }, true],
  ['works and keeps work it did not publish', { on: atWork, drift: { unpublished: true } }, true],
  ['cannot go back as it is still to', { drift: { head: HEAD, goesBack: true } }, true],
  ['works, and its pull request shows all it did', { on: atWork, drift: {} }, false],
  ['works, and nobody compared the two', { on: atWork }, false],
];

for (const [what, given, isTold] of TOLD) {
  test(`there is ${isTold ? 'something' : 'nothing'} at the branch of a run that ${what}`, () => {
    assert.equal(hasSomethingAtRun(...standing(given)), isTold);
  });
}

test('how a pull request and its run went apart is read, whatever of it there is', () => {
  assert.deepEqual(drift({ target: 'release/2' }, '$'), { target: 'release/2', head: null, unpublished: false, goesBack: false, withoutFiles: false });
  const back = drift({ head: HEAD, unpublished: true, goes_back: true, without_files: true }, '$');
  assert.deepEqual(back, { target: null, head: HEAD, unpublished: true, goesBack: true, withoutFiles: true });
});
