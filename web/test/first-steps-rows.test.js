import assert from 'node:assert/strict';
import { test } from 'node:test';

import { browserRows, goesOn, parseWay, serverRows } from '../src/first-steps-rows.js';

const INSTALL = 'https://example.com/install';

/** What the card says of the agents on a machine that is held up so. @param {unknown} because */
const readyRow = (because) => {
  const way = parseWay({ taken: ['signed_in', 'listens'], unready: { host: 'bob-mac', because } });
  return serverRows(way, INSTALL).find(({ id }) => id === 'agent_ready')?.how;
};

test('a step that was taken says nothing more, and each of the others says what to run or where to go', () => {
  const rows = serverRows(parseWay({ taken: ['signed_in'], unready: null }), INSTALL);
  assert.deepEqual(rows.map(({ id, how }) => [id, how === null ? 'done' : how.command ?? how.link?.to ?? 'waits']), [
    ['signed_in', 'done'],
    ['listens', 'yw run listen'],
    ['agent_ready', 'waits'],
    ['pull_request', '/ui/kanban'],
  ]);
});

test('where no agent is ready the step names the machine, what stands in the way and what changes it', () => {
  const cases = /** @type {const} */ ([
    [{ lacks: 'forge_tool' }, /^bob-mac listens, but gh is not installed\./, 'gh auth login'],
    [{ lacks: 'forge_sign_in' }, /^bob-mac listens, but gh is not signed in\./, 'gh auth login'],
    [{ no_agent: 'No program is installed.' }, /^bob-mac listens\. No program is installed\./, 'yw run preflight'],
    ['untold', /^bob-mac listens, but its yw does not say/, 'yw self-update'],
  ]);
  for (const [because, says, command] of cases) {
    const how = readyRow(because);
    assert.match(how?.says ?? '', says);
    assert.equal(how?.command, command);
  }
});

test('the way goes on until each step the server tells of was taken, whatever the browser holds', () => {
  const taken = ['signed_in', 'listens', 'agent_ready', 'pull_request'];
  for (const left of taken) {
    assert.equal(goesOn(parseWay({ taken: taken.filter((step) => step !== left), unready: null })), true, left);
  }
  assert.equal(goesOn(parseWay({ taken, unready: null })), false);
  const chosen = (/** @type {Parameters<typeof browserRows>[0]} */ of) => browserRows(of).filter(({ how }) => how === null).map(({ id }) => id);
  assert.deepEqual(chosen({ hasEditor: true, isCalled: false }), ['editor']);
  assert.deepEqual(chosen({ hasEditor: false, isCalled: true }), ['alerts']);
});
