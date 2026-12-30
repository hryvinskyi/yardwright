import assert from 'node:assert/strict';
import { test } from 'node:test';

import { createStartsDesk } from '../src/kanban-starts-desk.js';
import { settle } from './kanban-harness.js';
import { machine } from './kanban-sample.js';
import { answered, listed, offeredPull } from './kanban-starts-sample.js';

/** @typedef {import('../src/kanban-starts.js').Starts} Starts */

const mac = machine();
const studio = machine({ listener: 'a11ce001a11ce001a11ce001a11ce001', host: 'alice-studio' });

/** A desk over machines that a test answers for. */
function desk() {
  /** @type {{ path: string, body: unknown }[]} */
  const sent = [];
  /** By the number of the question. @type {Map<number, (answer: import('../src/kanban-gateway.js').ReadOutcome<Starts | null>) => void>} */
  const waiting = new Map();
  const seen = { signedOut: 0 };
  const starts = createStartsDesk({
    send: async ({ path, body }) => {
      sent.push({ path, body });
      return { kind: 'ok', body: { ask: sent.length } };
    },
    read: (_, ask) => new Promise((resolve) => { waiting.set(ask, resolve); }),
    timer: { set: (run) => setImmediate(run), clear: (handle) => clearImmediate(handle) },
    onChange: () => {},
    onSignedOut: () => { seen.signedOut += 1; },
  });
  const rest = async () => {
    for (let turn = 0; turn < 4; turn += 1) {
      await settle();
    }
  };
  return {
    starts,
    seen,
    rest,
    sought: () => sent.map(({ body }) => body),
    paths: () => sent.map(({ path }) => path),
    /** @param {number} ask @param {Partial<Starts>} over */
    async answers(ask, over) {
      waiting.get(ask)?.({ kind: 'ok', value: answered(over).answer });
      await rest();
    },
    /** @param {number} ask @param {'missing' | 'signed-out'} kind */
    async fails(ask, kind) {
      waiting.get(ask)?.({ kind });
      await rest();
    },
    names: () => starts.known().list.pulls.map(({ pr }) => pr),
  };
}

test('a search asks again, once for the letters typed together, and what comes late for another search is not listed', async () => {
  const { starts, rest, sought, answers, names } = desk();
  starts.look(mac, '');
  await rest();
  starts.look(mac, 'r');
  starts.look(mac, 'ro');
  await rest();
  assert.deepEqual(sought(), [{ want: 'starts' }, { want: 'starts', search: 'ro' }]);
  await answers(2, { pulls: listed([offeredPull({ pr: 'acme/widgets#13' })]) });
  await answers(1, { pulls: listed([offeredPull({ pr: 'acme/widgets#1' })]) });
  assert.deepEqual(names(), ['acme/widgets#13']);
  starts.look(mac, 'ro');
  await rest();
  assert.equal(sought().length, 2, 'what is known is not asked again');
});

test('what one machine says late is nothing of another, nor of a form that was closed', async () => {
  const { starts, rest, answers, paths, names } = desk();
  starts.look(mac, '');
  await rest();
  starts.look(studio, '');
  await rest();
  assert.deepEqual(paths(), [mac, studio].map(({ listener }) => `/run-listeners/${listener}/asks`));
  await answers(1, { pulls: listed([offeredPull({ pr: 'acme/widgets#1' })]), branches: ['main'] });
  assert.deepEqual([names(), starts.known().told], [[], null]);
  starts.leave();
  await answers(2, { pulls: listed([offeredPull({ pr: 'acme/widgets#2' })]) });
  assert.deepEqual([names(), starts.known().listener], [[], null]);
});

test('one pull request is looked for beside the list, and again when it was not found', async () => {
  const { starts, rest, sought, answers, fails, names } = desk();
  starts.look(mac, '');
  await rest();
  await answers(1, { pulls: listed([offeredPull({ pr: 'acme/widgets#1' })]) });
  starts.find(mac, '#12');
  await rest();
  await fails(2, 'missing');
  assert.deepEqual([starts.known().one.standing, starts.known().one.why], ['failed', 'alice-mac did not answer.']);
  starts.again('one');
  await rest();
  assert.deepEqual(sought().slice(1), [{ want: 'starts', search: '#12' }, { want: 'starts', search: '#12' }]);
  await answers(3, { pulls: listed([offeredPull()]) });
  assert.deepEqual([starts.known().one.standing, names()], ['told', ['acme/widgets#1']]);
  starts.find(mac, '');
  assert.equal(starts.known().one.standing, 'unasked');
});

test('the page is told of a session that ended', async () => {
  const { starts, rest, fails, seen } = desk();
  starts.look(mac, '');
  await rest();
  await fails(1, 'signed-out');
  assert.equal(seen.signedOut, 1);
});
