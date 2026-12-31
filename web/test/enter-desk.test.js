// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { enterDesk } from '../src/enter-desk.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */

const ALICE = {
  member: 9, handle: 'alice', name: 'Alice Example',
  project: { slug: 'widgets', name: 'Widgets shop', colour: 'green' },
};

/** The same person in another project, whose member has the same id there. */
const ALICE_IN_GLOBEX = { ...ALICE, project: { slug: 'globex', name: null, colour: 'gray' } };

const LOOKED = { by: 'terminal', members: [ALICE], signed_in: null };

const MAILED = { ...LOOKED, by: 'mail' };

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
 * @param {{ ticket?: string | null, isPlain?: boolean, by?: import('../src/enter-words.js').Source }} [page]
 */
function deskWith(answers, { ticket = 'yw_ticket', isPlain = false, by = 'terminal' } = {}) {
  const left = [...answers];
  /** @type {{ path: string, body: Readonly<Record<string, unknown>> | undefined }[]} */
  const asked = [];
  /** @type {string[]} */
  const did = [];
  const desk = enterDesk({
    ticket,
    by,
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

/** The entry that the desk's form shows. @param {ReturnType<typeof enterDesk>} desk */
const formOf = (desk) => {
  const state = desk.state();
  return state.at === 'form' ? state : assert.fail(`the page stands at ${state.at}`);
};

/** Signs in as the first of the members shown. @param {ReturnType<typeof enterDesk>} desk @param {boolean} [agrees] */
const enters = (desk, agrees = false) => desk.enter(formOf(desk).entry.members[0] ?? assert.fail('nobody is shown'), agrees);

/** Why nobody signs in from the page any more. @param {ReturnType<typeof enterDesk>} desk */
const endOf = (desk) => {
  const state = desk.state();
  return state.at === 'over' ? state : assert.fail(`the page stands at ${state.at}`);
};

test('a link shows whom it signs in, waits for the person, and leads on once it did', async () => {
  const { desk, asked, did } = deskWith([ok(LOOKED), ENTERED]);
  await desk.look();
  const [one, ...others] = formOf(desk).entry.members;
  assert.ok(one !== undefined && others.length === 0);
  assert.deepEqual([one.who, one.slug], [{ handle: 'alice', name: 'Alice Example' }, 'widgets']);
  assert.deepEqual(did, []);
  const entering = desk.enter(one, false);
  await desk.enter(one, false);
  await entering;
  assert.deepEqual(asked, [
    { path: '/enter/look', body: { ticket: 'yw_ticket' } },
    { path: '/enter', body: { ticket: 'yw_ticket', member: 9, project: 'widgets', signs_out: null } },
  ]);
  assert.deepEqual(did, ['leaves']);
});

test('of the members of a link the person chooses one, and signs in as that one', async () => {
  const { desk, asked } = deskWith([ok({ ...MAILED, members: [ALICE, ALICE_IN_GLOBEX] }), ENTERED]);
  await desk.look();
  const { by, members } = formOf(desk).entry;
  assert.deepEqual([by, members.map(({ slug }) => slug)], ['mail', ['widgets', 'globex']]);
  await desk.enter(members[1] ?? assert.fail('one is shown'), false);
  assert.deepEqual(asked.at(-1)?.body, { ticket: 'yw_ticket', member: 9, project: 'globex', signs_out: null });
});

test('whoever is signed in as the member of a link uses it without a question, and goes on whatever comes of it', async () => {
  const same = { member: 9, handle: 'alice', project: 'widgets' };
  for (const answer of [ENTERED, refused('ticket_gone'), LOST]) {
    const { desk, asked, did } = deskWith([ok({ ...LOOKED, signed_in: same }), answer]);
    await desk.look();
    assert.deepEqual(asked.at(-1), { path: '/enter', body: { ticket: 'yw_ticket', member: 9, project: 'widgets', signs_out: null } });
    assert.deepEqual(did, ['leaves']);
  }

  // Another project may have a member of the same id, and of two members the person means one.
  for (const looked of [
    { ...LOOKED, signed_in: { ...same, project: 'globex' } },
    { ...MAILED, members: [ALICE, ALICE_IN_GLOBEX], signed_in: same },
  ]) {
    const { desk, did } = deskWith([ok(looked)]);
    await desk.look();
    assert.deepEqual([desk.state().at, did], ['form', []]);
  }
});

test('another member is signed out only by name and once the person agreed, and what they typed goes with them', async () => {
  const { desk, asked, did } = deskWith([ok(LOOKED), refused('signed_in_already', { signed_in: ERIN }), ENTERED]);
  await desk.look();
  await enters(desk);
  const asks = formOf(desk);
  assert.deepEqual(asks.entry.signedIn, { ...ERIN, member: '5' });
  assert.match(String(asks.refused), /signed in/);
  await enters(desk, true);
  assert.deepEqual(asked.at(-1)?.body, {
    ticket: 'yw_ticket', member: 9, project: 'widgets', signs_out: { handle: 'erin', project: 'globex' },
  });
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
  const without = deskWith([], { ticket: null });
  await without.desk.look();
  const old = deskWith([ok(LOOKED), refused('form_expired')]);
  await old.desk.look();
  await enters(old.desk);
  for (const { desk } of [without, old]) {
    assert.match(endOf(desk).why, /This page alone/);
    assert.equal(endOf(desk).warning, null);
  }
});

test('a page over plain http that the server does not know at once names the browser as the reason', async () => {
  const { desk } = deskWith([refused('form_expired')], { isPlain: true });
  await desk.look();
  assert.match(endOf(desk).why, /kept no cookie/);
  assert.match(String(endOf(desk).warning), /another browser/);
});

test('a link from a mail that is of no use leads back to the mail or to a new link, and tells who else may have used it', async () => {
  const reloaded = deskWith([], { ticket: null, by: 'mail' });
  await reloaded.desk.look();
  assert.match(endOf(reloaded.desk).why, /link in the mail once more/);
  const { desk } = deskWith([refused('ticket_gone')], { by: 'mail' });
  await desk.look();
  assert.match(endOf(desk).why, /15 minutes.*Ask for a new one/);
  assert.match(String(endOf(desk).warning), /reads your mail.*new token/);

  // What the ticket says of itself counts once it was read, and not what the address says.
  const read = deskWith([ok(MAILED), refused('ticket_gone')]);
  await read.desk.look();
  await enters(read.desk);
  assert.match(endOf(read.desk).why, /15 minutes/);
});

test('whoever got no answer signs in again, and a ticket that is gone then is no alarm', async () => {
  const { desk, did } = deskWith([LOST, ok(LOOKED), LOST, refused('too_many_attempts'), refused('ticket_gone')]);
  await desk.look();
  assert.equal(desk.state().at, 'unread');
  await desk.look();
  await enters(desk);
  assert.match(String(formOf(desk).refused), /No answer came/);
  await enters(desk);
  assert.equal(desk.state().at, 'form');
  await enters(desk);
  assert.deepEqual([endOf(desk).mayBeIn, endOf(desk).warning], [true, null]);
  assert.deepEqual(did, []);
});

test('a sign-in that signs somebody out and gets no answer leaves a note of them for the page that follows', async () => {
  const { desk, did } = deskWith([ok({ ...LOOKED, signed_in: ERIN }), LOST, refused('ticket_gone')]);
  await desk.look();
  await enters(desk, true);
  await enters(desk, true);
  assert.equal(endOf(desk).mayBeIn, true);
  assert.deepEqual(did, ['notes 5', 'notes 5']);
});
