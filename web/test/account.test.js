// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { accountOf, accountRows, newToken } from '../src/account.js';
import { ContractError } from '../src/shape.js';

/** What the page says of bob. @param {Record<string, string>} [over] */
const said = (over = {}) => ({ name: 'Bob Example', handle: 'bob', role: 'member', project: 'widgets', since: '2026-03-02T12:00:00Z', ...over });

test('a person reads who they are for the project, their GitHub login where one is known', () => {
  assert.deepEqual(accountRows(accountOf(said({ github: 'bob-gh' }))), [
    { label: 'Name', value: 'Bob Example' },
    { label: 'Handle', value: 'bob' },
    { label: 'Role', value: 'Member' },
    { label: 'Project', value: 'widgets' },
    { label: 'GitHub login', value: 'bob-gh' },
    { label: 'Member since', value: '2026-03-02' },
  ]);
  assert.ok(!accountRows(accountOf(said())).some(({ label }) => label === 'GitHub login'));
});

test('the day a person joined is the one their own clock showed then', (t) => {
  const { TZ } = process.env;
  t.after(() => {
    if (TZ === undefined) {
      delete process.env.TZ;
    } else {
      process.env.TZ = TZ;
    }
  });
  const joined = () => accountRows(accountOf(said({ since: '2026-07-01T21:30:00Z' }))).at(-1)?.value;
  process.env.TZ = 'Europe/Kyiv';
  assert.equal(joined(), '2026-07-02');
  process.env.TZ = 'America/New_York';
  assert.equal(joined(), '2026-07-01');
});

test('a member asks an admin for a new token, and an admin makes their own', () => {
  assert.equal(newToken(accountOf(said())).command, 'yw admin token rotate bob');
  assert.equal(newToken(accountOf(said())).words, 'To get a new token, ask an admin to run in a checkout of this project:');
  const admin = accountOf(said({ handle: 'alice', role: 'admin' }));
  assert.ok(accountRows(admin).some(({ value }) => value === 'Admin'));
  assert.equal(newToken(admin).command, 'yw admin token rotate alice | yw login');
  assert.equal(newToken(admin).words, 'To get a new token, run in a checkout of this project:');
});

test('a role the page does not know is not made up', () => {
  assert.throws(() => accountOf(said({ role: 'owner' })), ContractError);
});
