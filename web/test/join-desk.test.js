// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { joinDesk } from '../src/join-desk.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */

const LOOKED = {
  project: { slug: 'widgets', name: 'Widgets shop', colour: 'green' },
  by: { handle: 'alice', name: 'Alice Example' },
  role: 'member',
  expires_at: '2026-03-09T09:00:00Z',
  signed_in: null,
};
const JOINED = { member: { handle: 'carol' }, token: 'yw_of-carol', is_signed_in: true };
const FIELDS = { handle: 'carol', name: 'Carol', agrees: false };

/** Who is signed in in the browser, as the server names them. */
const ERIN = { member: 5, handle: 'erin', project: 'globex' };

/** @param {unknown} body @returns {ChangeOutcome} */
const ok = (body) => ({ kind: 'ok', body });

/** @param {string} code @param {Record<string, unknown>} [details] @returns {ChangeOutcome} */
const refused = (code, details = {}) => ({ kind: 'refused', code, message: `The server says ${code}.`, details });

/** @type {ChangeOutcome} */
const LOST = { kind: 'unknown' };

/**
 * A desk whose server gives these answers in turn, with what it was asked and where the page stood.
 * @param {readonly ChangeOutcome[]} answers
 * @param {string | null} [secret]
 */
function deskWith(answers, secret = 'yw_secret') {
  const left = [...answers];
  /** @type {{ path: string, body: Readonly<Record<string, unknown>> | undefined }[]} */
  const asked = [];
  /** @type {string[]} */
  const stood = [];
  /** @type {string[]} */
  const forgotten = [];
  /** Whose words are noted to be forgotten, each with what the server had been asked by then. @type {[string, string[]][]} */
  const noted = [];
  const desk = joinDesk({
    secret,
    key: 'yw_key',
    send: async ({ path, body }) => {
      asked.push({ path, body });
      return left.shift() ?? assert.fail('the server was asked once more');
    },
    note: (member) => noted.push([member, asked.map(({ path }) => path)]),
    forget: (member) => forgotten.push(member),
    onChange: () => stood.push(desk.state().at),
  });
  return { desk, asked, stood, forgotten, noted };
}

test('a link shows what it leads into, and whoever joins gets their token', async () => {
  const { desk, asked, stood } = deskWith([ok(LOOKED), ok(JOINED)]);
  await desk.look();
  const shown = desk.state();
  assert.ok(shown.at === 'form');
  assert.deepEqual(shown.invitation, {
    slug: 'widgets',
    look: { name: 'Widgets shop', colour: 'green' },
    by: { handle: 'alice', name: 'Alice Example' },
    role: 'member',
    until: new Date('2026-03-09T09:00:00Z'),
    signedIn: null,
  });

  await desk.join({ ...FIELDS, name: ' Carol ' });
  assert.deepEqual(desk.state(), {
    at: 'joined', invitation: shown.invitation, handle: 'carol', token: 'yw_of-carol', isSignedIn: true,
  });
  assert.deepEqual(asked, [
    { path: '/join/look', body: { secret: 'yw_secret' } },
    { path: '/join', body: { secret: 'yw_secret', key: 'yw_key', handle: 'carol', display_name: 'Carol', signs_out: null } },
  ]);
  assert.deepEqual(stood, ['form', 'joining', 'joined']);
});

test('a page without the secret asks nothing and says that the link is opened again', async () => {
  const { desk, asked } = deskWith([], null);
  await desk.look();
  const { at, ...rest } = desk.state();
  assert.equal(at, 'over');
  assert.match('why' in rest ? rest.why : '', /Open the link of your invitation again/);
  assert.deepEqual(asked, []);
});

for (const [code, says] of /** @type {const} */ ([
  ['invitation_gone', /lets nobody join/],
  ['project_moved', /moved to another server/],
  ['project_ends', /is to be deleted/],
  ['form_expired', /Open the link of your invitation again/],
])) {
  test(`nobody joins after ${code}, before the form is shown or once it is sent`, async () => {
    const before = deskWith([refused(code)]);
    await before.desk.look();
    const after = deskWith([ok(LOOKED), refused(code)]);
    await after.desk.look();
    await after.desk.join(FIELDS);
    for (const { desk } of [before, after]) {
      const state = desk.state();
      assert.ok(state.at === 'over', state.at);
      assert.match(state.why, says);
    }
  });
}

for (const [answer, says] of /** @type {const} */ ([
  [LOST, /No answer came/],
  [refused('too_many_attempts'), /The server says too_many_attempts/],
])) {
  test(`a link that could not be read (${says.source}) is read again when the person asks`, async () => {
    const { desk } = deskWith([answer, ok(LOOKED)]);
    await desk.look();
    const state = desk.state();
    assert.ok(state.at === 'unread', state.at);
    assert.match(state.why, says);
    await desk.look();
    assert.equal(desk.state().at, 'form');
  });
}

for (const [refusal, field, says] of /** @type {const} */ ([
  [refused('handle_taken'), 'handle', /taken/],
  [refused('invalid_request', { field: 'handle' }), 'handle', /Small letters/],
  [refused('invalid_request', { field: 'display_name' }), 'name', /100/],
  [refused('too_many_attempts'), null, /The server says too_many_attempts/],
])) {
  test(`a refusal is said at the field it is about: ${refusal.kind === 'refused' ? JSON.stringify([refusal.code, refusal.details]) : ''}`, async () => {
    const { desk } = deskWith([ok(LOOKED), refusal]);
    await desk.look();
    await desk.join(FIELDS);
    const state = desk.state();
    assert.ok(state.at === 'form', state.at);
    assert.equal(state.refused?.field, field);
    assert.match(state.refused?.why ?? '', says);
  });
}

test('whoever signed in meanwhile is given up only by name, without reading the link again', async () => {
  const { desk, asked, forgotten } = deskWith([ok(LOOKED), refused('signed_in_already', { signed_in: ERIN }), ok(JOINED)]);
  await desk.look();
  await desk.join(FIELDS);
  const state = desk.state();
  assert.ok(state.at === 'form', state.at);
  assert.deepEqual(state.invitation.signedIn, { member: '5', handle: 'erin', project: 'globex' });
  assert.match(state.refused?.why ?? '', /signed in in this browser meanwhile/);
  assert.deepEqual(forgotten, []);
  await desk.join({ ...FIELDS, agrees: true });
  assert.deepEqual(asked.at(-1)?.body?.signs_out, { handle: 'erin', project: 'globex' });
  assert.equal(desk.state().at, 'joined');
  assert.deepEqual(forgotten, ['5']);
});

test('what somebody typed here stays while they may be signed in still', async () => {
  const { desk, forgotten } = deskWith([ok({ ...LOOKED, signed_in: ERIN }), ok({ ...JOINED, is_signed_in: false })]);
  await desk.look();
  await desk.join({ ...FIELDS, agrees: true });
  assert.equal(desk.state().at, 'joined');
  assert.deepEqual(forgotten, []);
});

test('whoever is signed out by a joining is noted before the server is asked, for when its answer is lost', async () => {
  const { desk, asked, forgotten, noted } = deskWith([ok({ ...LOOKED, signed_in: ERIN }), LOST, LOST]);
  await desk.look();
  const before = asked.map(({ path }) => path);
  await desk.join({ ...FIELDS, agrees: true });
  assert.equal(desk.state().at, 'lost');
  assert.deepEqual(noted, [['5', before]]);
  assert.deepEqual(forgotten, []);
});

test('when the answer is lost the same request goes once more by itself, and agrees to nothing the person did not', async () => {
  const { desk, asked, stood } = deskWith([ok(LOOKED), LOST, ok(JOINED)]);
  await desk.look();
  await desk.join(FIELDS);
  assert.equal(desk.state().at, 'joined');
  assert.deepEqual(stood, ['form', 'joining', 'checking', 'joined']);
  const [, first, second] = asked;
  assert.deepEqual(second?.body, first?.body);
});

test('a link that is used up is not said to be somebody else’s once an answer was lost, whatever came between', async () => {
  const { desk } = deskWith([ok(LOOKED), LOST, refused('too_many_attempts'), refused('invitation_gone')]);
  await desk.look();
  await desk.join(FIELDS);
  assert.equal(desk.state().at, 'form');
  await desk.join(FIELDS);
  const state = desk.state();
  assert.ok(state.at === 'over', state.at);
  assert.match(state.why, /If you joined with it, ask an admin for a new token/);
});

test('while no answer comes at all the person only asks again, with the words they sent', async () => {
  const { desk, asked } = deskWith([ok(LOOKED), LOST, LOST, refused('invitation_gone')]);
  await desk.look();
  await desk.join(FIELDS);
  assert.equal(desk.state().at, 'lost');
  await desk.checkAgain();
  assert.deepEqual(asked.at(-1)?.body, asked.at(-2)?.body);
  const state = desk.state();
  assert.ok(state.at === 'over', state.at);
  assert.match(state.why, /If you joined with it, ask an admin for a new token/);
});
