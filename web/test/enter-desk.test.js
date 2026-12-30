// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { enterDesk } from '../src/enter-desk.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */

const LOOKED = {
  member: 9, handle: 'alice', name: 'Alice Example',
  project: { slug: 'widgets', name: 'Widgets shop', colour: 'green' },
  signed_in: null,
};

/** Who is signed in in the browser, as the server names them. */
const ERIN = { member: 5, handle: 'erin', project: 'globex' };

/** @param {unknown} body @returns {ChangeOutcome} */
const ok = (body) => ({ kind: 'ok', body });

/** @param {string} code @param {Record<string, unknown>} [details] @returns {ChangeOutcome} */
const refused = (code, details = {}) => ({ kind: 'refused', code, message: `The server says ${code}.`, details });

const ENTERED = ok({ member: 9 });

/** @type {ChangeOutcome} */
const LOST = { kind: 'unknown' };

/**
 * A desk whose server gives these answers in turn, with what it was asked and what it did in the browser.
 * @param {readonly ChangeOutcome[]} answers
 * @param {string | null} [ticket]
 * @param {boolean} [isPlain]
 */
function deskWith(answers, ticket = 'yw_ticket', isPlain = false) {
  const left = [...answers];
  /** @type {{ path: string, body: Readonly<Record<string, unknown>> | undefined }[]} */
  const asked = [];
  /** @type {string[]} */
  const did = [];
  const desk = enterDesk({
    ticket,
    isPlain,
    send: async ({ path, body }) => {
      asked.push({ path, body });
      return left.shift() ?? assert.fail('the server was asked once more');
    },
    note: (member) => did.push(`notes ${member}`),
    forget: (member) => did.push(`forgets ${member}`),
    leave: () => did.push('leaves'),
    onChange: () => {},
  });
  return { desk, asked, did };
}

/** Why nobody signs in from the page any more. @param {ReturnType<typeof enterDesk>} desk */
const endOf = (desk) => {
  const state = desk.state();
  return state.at === 'over' ? state : assert.fail(`the page stands at ${state.at}`);
};

test('a link shows whom it signs in, waits for the person, and leads on once it did', async () => {
  const { desk, asked, did } = deskWith([ok(LOOKED), ENTERED]);
  await desk.look();
  const shown = desk.state();
  assert.ok(shown.at === 'form');
  assert.deepEqual(shown.entry.who, { handle: 'alice', name: 'Alice Example' });
  assert.equal(shown.entry.slug, 'widgets');
  assert.deepEqual(did, []);
  const entering = desk.enter(false);
  await desk.enter(false);
  await entering;
  assert.deepEqual(asked, [
    { path: '/enter/look', body: { ticket: 'yw_ticket' } },
    { path: '/enter', body: { ticket: 'yw_ticket', signs_out: null } },
  ]);
  assert.deepEqual(did, ['leaves']);
});

test('whoever is signed in as the same member goes on without a question, and the ticket is not used', async () => {
  const same = { member: 9, handle: 'alice', project: 'widgets' };
  const { desk, asked, did } = deskWith([ok({ ...LOOKED, signed_in: same })]);
  await desk.look();
  assert.deepEqual([asked.length, did], [1, ['leaves']]);

  // Another project may have a member of the same id.
  const other = deskWith([ok({ ...LOOKED, signed_in: { ...same, project: 'globex' } })]);
  await other.desk.look();
  assert.deepEqual([other.desk.state().at, other.did], ['form', []]);
});

test('another member is signed out only by name and once the person agreed, and what they typed goes with them', async () => {
  const { desk, asked, did } = deskWith([ok(LOOKED), refused('signed_in_already', { signed_in: ERIN }), ENTERED]);
  await desk.look();
  await desk.enter(false);
  const asks = desk.state();
  assert.ok(asks.at === 'form');
  assert.deepEqual(asks.entry.signedIn, { ...ERIN, member: '5' });
  assert.match(String(asks.refused), /signed in/);
  await desk.enter(true);
  assert.deepEqual(asked.at(-1)?.body, { ticket: 'yw_ticket', signs_out: { handle: 'erin', project: 'globex' } });
  assert.deepEqual(did, ['notes 5', 'forgets 5', 'leaves']);
});

test('a dead ticket says so, and what to do where somebody else may have used it', async () => {
  const { desk } = deskWith([refused('ticket_gone')]);
  await desk.look();
  assert.match(endOf(desk).why, /signs nobody in/);
  assert.match(String(endOf(desk).warning), /new token/);
  assert.equal(endOf(desk).mayBeIn, false);
});

test('a page without a ticket, or too old to use one, asks for another link', async () => {
  const without = deskWith([], null);
  await without.desk.look();
  const old = deskWith([ok(LOOKED), refused('form_expired')]);
  await old.desk.look();
  await old.desk.enter(false);
  for (const { desk } of [without, old]) {
    assert.match(endOf(desk).why, /This page alone/);
    assert.equal(endOf(desk).warning, null);
  }
});

test('a page over plain http that the server does not know at once names the browser as the reason', async () => {
  const { desk } = deskWith([refused('form_expired')], 'yw_ticket', true);
  await desk.look();
  assert.match(endOf(desk).why, /kept no cookie/);
  assert.match(String(endOf(desk).warning), /another browser/);
});

test('whoever got no answer signs in again, and a ticket that is gone then is no alarm', async () => {
  const { desk, did } = deskWith([LOST, ok(LOOKED), LOST, refused('too_many_attempts'), refused('ticket_gone')]);
  await desk.look();
  assert.equal(desk.state().at, 'unread');
  await desk.look();
  await desk.enter(false);
  const unsure = desk.state();
  assert.ok(unsure.at === 'form');
  assert.match(String(unsure.refused), /No answer came/);
  await desk.enter(false);
  assert.equal(desk.state().at, 'form');
  await desk.enter(false);
  assert.deepEqual([endOf(desk).mayBeIn, endOf(desk).warning], [true, null]);
  assert.deepEqual(did, []);
});

test('a sign-in that signs somebody out and gets no answer leaves a note of them for the page that follows', async () => {
  const { desk, did } = deskWith([ok({ ...LOOKED, signed_in: ERIN }), LOST, refused('ticket_gone')]);
  await desk.look();
  await desk.enter(true);
  await desk.enter(true);
  assert.equal(endOf(desk).mayBeIn, true);
  assert.deepEqual(did, ['notes 5', 'notes 5']);
});
