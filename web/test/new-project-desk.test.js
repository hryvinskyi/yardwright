import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newProjectDesk } from '../src/new-project-desk.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */

/** A desk over a server that answers every change as told, and what the server was sent. @param {ChangeOutcome} answer */
function desk(answer) {
  /** @type {import('../src/server-door.js').Change[]} */
  const sent = [];
  const projects = newProjectDesk({
    send: async (change) => {
      sent.push(change);
      return answer;
    },
    onSignedOut: () => {},
  });
  return { projects, sent };
}

/** @param {string} code @param {Record<string, unknown>} [details] @returns {ChangeOutcome} */
const refused = (code, details = {}) => ({ kind: 'refused', code, message: 'Refused.', details });

const GADGETS = { name: 'Gadgets shop', slug: 'gadgets', colour: /** @type {const} */ ('teal'), key: 'yw_page' };

test('a project that is made answers its token, and one whose name was left blank has none', async () => {
  const { projects, sent } = desk({ kind: 'ok', body: { slug: 'gadgets', token: 'yw_token' } });
  assert.deepEqual(await projects.make(GADGETS, false), { kind: 'made', value: 'yw_token' });
  await projects.make({ ...GADGETS, name: ' ' }, false);
  assert.deepEqual(sent.map(({ body }) => body), [
    { name: 'Gadgets shop', slug: 'gadgets', colour: 'teal', key: 'yw_page' },
    { name: null, slug: 'gadgets', colour: 'teal', key: 'yw_page' },
  ]);
});

for (const [code, details, field] of /** @type {const} */ ([
  ['project_exists', {}, 'slug'],
  ['invalid_request', { field: 'slug' }, 'slug'],
  ['invalid_request', { field: 'name' }, 'name'],
  ['forbidden', {}, null],
])) {
  test(`a project that is not made says so where it can be put right: ${code} at ${field ?? 'no field'}`, async () => {
    const answer = await desk(refused(code, details)).projects.make(GADGETS, false);
    assert.ok(answer.kind === 'refused', answer.kind);
    assert.equal(answer.field, field);
    assert.notEqual(answer.why, '');
  });
}

test('without an answer the project may be made, and stays so until the server says what became of it', async () => {
  assert.equal((await desk({ kind: 'unknown' }).projects.make(GADGETS, false)).kind, 'lost');
  const outOfTurn = await desk(refused('too_many_attempts')).projects.make(GADGETS, true);
  assert.deepEqual(outOfTurn, { kind: 'lost', why: 'Refused.' });
});

test('a slug found taken after a lost answer may be the person’s own project, and they are told who gives its token', async () => {
  const answer = await desk(refused('project_exists')).projects.make(GADGETS, true);
  assert.ok(answer.kind === 'refused', answer.kind);
  assert.equal(answer.field, 'slug');
  assert.match(answer.why, /operator/);
});
