import assert from 'node:assert/strict';
import { test } from 'node:test';

import { projectDesk } from '../src/project-desk.js';
import { settle } from './kanban-harness.js';

/** @typedef {import('../src/server-door.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('../src/project-gateway.js').Project} Project */

/** @type {import('../src/project-gateway.js').Person} */
const BOB = { handle: 'bob', name: 'Bob', login: null, role: 'member', since: new Date('2026-03-02T09:00:00Z') };

/** @type {Project} */
const WIDGETS = {
  slug: 'widgets',
  look: { name: null, colour: 'gray' },
  administers: true,
  makesProjects: true,
  isClosed: false,
  people: [BOB],
  integrations: [],
  sendsMail: false,
  invitations: [],
};

/**
 * The project over a server that answers every change as told, and what the server was sent.
 * @param {ChangeOutcome} answer
 */
async function desk(answer) {
  /** @type {import('../src/server-door.js').Change[]} */
  const sent = [];
  const server = { reads: 0 };
  let ended = 0;
  const project = projectDesk({
    gateway: {
      project: async () => {
        server.reads += 1;
        return { kind: 'ok', value: WIDGETS };
      },
      holdings: async () => ({ kind: 'failed' }),
      stake: async () => ({ kind: 'failed' }),
      send: async (change) => {
        sent.push(change);
        return answer;
      },
    },
    onChange: () => {},
    onSignedOut: () => {
      ended += 1;
    },
  });
  await project.read();
  return { project, sent, server, ended: () => ended };
}

/** @param {string} code @param {Record<string, unknown>} [details] @returns {ChangeOutcome} */
const refused = (code, details = {}) => ({ kind: 'refused', code, message: 'Refused.', details });

const SHOP = /** @type {const} */ ({ name: 'Widgets shop', colour: 'green' });

test('a look is saved with the one the person saw, and is the project’s at once', async () => {
  const { project, sent } = await desk({ kind: 'ok', body: SHOP });
  assert.deepEqual(await project.saveLook(SHOP, WIDGETS.look), { kind: 'made', value: SHOP });
  assert.deepEqual(sent, [{ method: 'PATCH', path: '/project', body: { ...SHOP, was: WIDGETS.look } }]);
  assert.deepEqual(project.state().project?.look, SHOP);
});

test('a look somebody else changed meanwhile is shown as it is now, and nothing is said against the form', async () => {
  const now = { name: 'Globex', colour: 'red' };
  const { project } = await desk(refused('project_changed_meanwhile', { now }));
  assert.deepEqual(await project.saveLook(SHOP, WIDGETS.look), { kind: 'refused', why: '' });
  assert.deepEqual(project.state().project?.look, now);
});

test('a role is changed from the one the person saw, and the list is read again before it is said to be done', async () => {
  const { project, sent, server } = await desk({ kind: 'ok', body: {} });
  assert.equal(await project.changeRole(BOB, 'admin'), '');
  assert.deepEqual(sent, [{ method: 'PATCH', path: '/project/members/bob', body: { role: 'admin', was: 'member' } }]);
  assert.equal(server.reads, 2);
});

test('a new token is given to whoever asked for it and is not in what the page knows', async () => {
  const { project } = await desk({ kind: 'ok', body: { member: { handle: 'bob' }, token: 'yw_made-up' } });
  assert.deepEqual(await project.newToken('bob'), { kind: 'made', value: 'yw_made-up' });
  await settle();
  assert.equal(JSON.stringify(project.state()).includes('yw_made-up'), false);
});

test('a change without an answer says what is not known, and the project is read again', async () => {
  const { project, server } = await desk({ kind: 'unknown' });
  const answer = await project.newToken('bob');
  assert.equal(answer.kind, 'refused');
  assert.match(answer.kind === 'refused' ? answer.why : '', /^No answer came/);
  await settle();
  assert.equal(server.reads, 2);
});

test('a session that ended is told to the page', async () => {
  const { project, ended } = await desk({ kind: 'signed-out' });
  assert.equal(await project.changeRole(BOB, 'admin'), 'Your session ended.');
  assert.equal(ended(), 1);
});

/** An invitation as the server answers it. @param {Record<string, unknown>} [more] */
const invitation = (more = {}) => ({
  id: 4, role: 'member', by: 'alice', state: 'open', expires_at: '2026-03-09T09:00:00Z', mailed_to: null, used_by: null, ...more,
});

test('an invitation goes to an address only where one was written, and answers its secret with what became of the mail', async () => {
  const mail = { not_sent: 'refused' };
  const { project, sent } = await desk({ kind: 'ok', body: { invitation: invitation(), secret: 'yw_link', mail } });
  const made = await project.invite({ role: 'member', email: 'dave@example.com' });
  assert.ok(made.kind === 'made');
  assert.equal(made.value.secret, 'yw_link');
  assert.equal(made.value.mail, 'refused');
  await project.invite({ role: 'admin', email: '' });
  assert.deepEqual(sent.map(({ body }) => body), [{ role: 'member', email: 'dave@example.com' }, { role: 'admin' }]);
});

test('an invitation that somebody used before it was withdrawn says who did', async () => {
  const used = await desk({ kind: 'ok', body: { invitation: invitation({ state: 'used', used_by: 'dave' }) } });
  assert.deepEqual(await used.project.withdraw(4), { kind: 'made', value: 'dave' });
  const open = await desk({ kind: 'ok', body: { invitation: invitation({ state: 'withdrawn' }) } });
  assert.deepEqual(await open.project.withdraw(4), { kind: 'made', value: null });
});

const GADGETS = { name: 'Gadgets shop', slug: 'gadgets', colour: /** @type {const} */ ('teal'), key: 'yw_page' };

for (const [code, details, field] of /** @type {const} */ ([
  ['project_exists', {}, 'slug'],
  ['invalid_request', { field: 'slug' }, 'slug'],
  ['invalid_request', { field: 'name' }, 'name'],
  ['forbidden', {}, null],
])) {
  test(`a project that is not made says so where it can be put right: ${code} at ${field ?? 'no field'}`, async () => {
    const { project } = await desk(refused(code, details));
    const answer = await project.makeProject(GADGETS);
    assert.ok(answer.kind === 'refused');
    assert.equal(answer.field, field);
    assert.notEqual(answer.why, '');
  });
}

test('a project that is made answers its token, and one whose name was left blank has none', async () => {
  const { project, sent } = await desk({ kind: 'ok', body: { slug: 'gadgets', token: 'yw_token' } });
  assert.deepEqual(await project.makeProject(GADGETS), { kind: 'made', value: 'yw_token' });
  await project.makeProject({ ...GADGETS, name: ' ' });
  assert.deepEqual(sent.map(({ body }) => body), [
    { name: 'Gadgets shop', slug: 'gadgets', colour: 'teal', key: 'yw_page' },
    { name: null, slug: 'gadgets', colour: 'teal', key: 'yw_page' },
  ]);
});
